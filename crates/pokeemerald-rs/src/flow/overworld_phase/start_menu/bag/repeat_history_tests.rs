//! The BAG choice's repeat count opens behind the held set of the frame before
//! it (`src/main.c:251-288`), whichever driver ran that frame. Under L=A a held
//! `L` is remembered as `L|A`, so the choosing frame's raw input can equal that
//! set and step the counter: the held DOWN then repeats from frame 39, not 40,
//! counting the choosing frame as 0.

use engine::save::ButtonMode;
use platform::Buttons;

use super::test_support::{four_stacks, frames_the_list_moved, Session};
use super::BagTrip;
use crate::bag_menu::host_fixture;
use crate::start_menu::StartMenuItem;

/// The list's moves when the choosing frame restarted the count.
const RESTARTED: [usize; 3] = [50, 55, 60];
/// The list's moves when the choosing frame stepped the count.
const STEPPED: [usize; 3] = [49, 54, 59];

/// Held on the choosing frame and kept down afterwards.
fn choosing() -> Buttons {
    Buttons::L | Buttons::DOWN | Buttons::A
}

/// A session under L=A with `L` held on the field, where its A finds nothing
/// to talk to.
fn session_holding_l(label: &str) -> Session {
    let mut s = Session::new(label, &host_fixture::pack_bytes());
    s.phase_mut().save1.bag = four_stacks();
    s.phase_mut().save2.options_button_mode = ButtonMode::LEqualsA;
    s.frame(Buttons::L);
    s
}

/// Chooses BAG with `held`, keeps it down, and returns the frames on which the
/// bag's list moved.
fn choose_bag_holding(s: &mut Session, held: Buttons) -> Vec<usize> {
    s.mark();
    s.frame(held);
    assert!(
        matches!(s.phase().field_bag.trip, Some(BagTrip::FieldOut(_))),
        "A on BAG starts the trip"
    );
    frames_the_list_moved(s, held, |_| Buttons::NONE, 60)
}

/// Upstream compares the raw input with the whole remembered set
/// (`src/main.c:261`): a SELECT released as A goes down is a change of input.
#[test]
fn a_release_on_the_choosing_frame_restarts_the_count_under_l_equals_a() {
    let mut s = session_holding_l("bag-release-l-equals-a");
    s.frame(Buttons::L | Buttons::START);
    s.frame(Buttons::L);
    for _ in 0..3 {
        s.frame(Buttons::L | Buttons::DOWN);
        s.frame(Buttons::L);
    }
    s.frame(Buttons::L | Buttons::DOWN | Buttons::SELECT);
    assert_eq!(
        s.phase()
            .start_menu()
            .map(crate::start_menu::StartMenu::selected),
        Some(StartMenuItem::Bag)
    );
    assert!(!s.phase().bag_trip_active());
    assert_eq!(choose_bag_holding(&mut s, choosing()), RESTARTED);
}

/// The frame that opens the menu is the frame before the first it can take A.
#[test]
fn a_choice_right_after_the_menu_opens_counts_from_the_opening_frame() {
    for (label, kept, moved) in [
        ("bag-opening-released", Buttons::NONE, RESTARTED),
        ("bag-opening-kept", Buttons::START, STEPPED),
    ] {
        let mut s = session_holding_l(label);
        s.frame(Buttons::L | Buttons::START | Buttons::DOWN);
        assert!(s.phase().start_menu().is_some() && !s.phase().bag_trip_active());
        assert_eq!(
            choose_bag_holding(&mut s, choosing() | kept),
            moved,
            "{label}"
        );
    }
}

/// The frame before the returned menu's first is one the trip still owns: A is
/// pressed on frame 108 of the first trip (see `fade_tests`).
#[test]
fn a_choice_on_the_returned_menus_first_frame_counts_from_the_trips_last() {
    for (label, released, moved) in [
        ("bag-return-released", Buttons::SELECT, RESTARTED),
        ("bag-return-kept", Buttons::NONE, STEPPED),
    ] {
        let mut s = session_holding_l(label);
        s.frame(Buttons::L | Buttons::START);
        s.mark();
        s.frame(Buttons::L | Buttons::A);
        while s.clock < 48 {
            s.frame(Buttons::L);
        }
        assert!(s.browsing());
        s.frame(Buttons::L | Buttons::B);
        while s.clock < 107 {
            s.frame(Buttons::L);
        }
        s.frame(Buttons::L | Buttons::DOWN | released);
        assert!(s.phase().bag_trip_active());
        assert_eq!(choose_bag_holding(&mut s, choosing()), moved, "{label}");
    }
}
