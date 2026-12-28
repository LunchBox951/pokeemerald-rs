//! The `WAIT_SE` hold of a narrated line, and the fanfare the level-up line
//! asks for.

use battle::BattleEvent;
use engine::text::render::TextSpeed;

use super::fixtures::{narrator, upstream_fixture, Fixture};
use super::presentation_support::{layer, submit, trace, A_HELD, A_PRESS, B_PRESS, NONE};
use crate::battle_narration::{AssetNames, BattleKind, GateStatus};
use crate::music::FanfareId;

const WAITS: u16 = 101;

fn waiting_fixture() -> Fixture {
    Fixture::new(&[(WAITS, "A{WAIT_SE}B")], &[])
}

/// `RenderText` arms the wait on the control's own frame without reading the
/// status (`src/text.c:1023`-`:1025`), then holds while `IsSEPlaying`
/// (`:1211`-`:1214`); the releasing frame reveals nothing.
#[test]
fn a_sound_effect_wait_holds_its_batch_while_an_effect_plays() {
    let mut layer = layer(TextSpeed::Instant);
    let gate = submit(&mut layer, &waiting_fixture(), &[WAITS]);

    let playing = [NONE, NONE, A_PRESS, B_PRESS, A_HELD]
        .map(|input| layer.tick_with_sound_effect(input, true));

    assert_eq!(trace(&playing), "G....");
    assert_eq!(layer.gate_status(&gate), GateStatus::Pending);

    let quiet = [NONE; 3].map(|input| layer.tick_with_sound_effect(input, false));

    assert_eq!(trace(&quiet), ".GF");
    assert!(layer.gate_status(&gate).is_complete());
}

#[test]
fn a_sound_effect_wait_with_no_effect_playing_does_not_stall() {
    let mut layer = layer(TextSpeed::Instant);
    let gate = submit(&mut layer, &waiting_fixture(), &[WAITS]);

    let ticks = [NONE; 5].map(|input| layer.tick_with_sound_effect(input, false));

    assert_eq!(trace(&ticks), "G..GF");
    assert!(layer.gate_status(&gate).is_complete());
}

/// `BattleScript_LevelUp` plays the fanfare just ahead of its print
/// (`data/battle_scripts_1.s:3156`-`:3157`), so a line queued behind other
/// text asks for it only on the frame it starts, once for each level.
#[test]
fn a_level_up_line_asks_for_its_fanfare_when_it_reaches_the_front() {
    let fixture = upstream_fixture();
    let mut narrator = narrator(BattleKind::Wild);
    let level = |new_level| BattleEvent::LevelGained {
        party_slot: 0,
        new_level,
    };
    let requests: Vec<_> = [
        BattleEvent::ExpGained {
            amount: 20,
            boosted: false,
        },
        level(6),
        level(7),
    ]
    .iter()
    .flat_map(|event| narrator.requests(&AssetNames, event).unwrap())
    .collect();
    let mut layer = layer(TextSpeed::Fast);
    let earlier = layer.reserve();
    let gate = layer
        .submit(&fixture.table(), &AssetNames, &requests)
        .unwrap();

    for _ in 0..3 {
        assert_eq!(layer.tick(NONE).fanfare, None, "nothing is at the front");
    }
    layer
        .resolve(&earlier, &fixture.table(), &AssetNames, &[])
        .unwrap();
    let mut ticks = Vec::new();
    while !layer.gate_status(&gate).is_complete() {
        let input = if ticks.len() % 2 == 0 { A_PRESS } else { NONE };
        ticks.push(layer.tick(input));
        assert!(ticks.len() < 500, "the batch never completed");
    }

    let finished: Vec<usize> = trace(&ticks)
        .match_indices('F')
        .map(|(index, _)| index)
        .collect();
    let asked: Vec<(usize, FanfareId)> = ticks
        .iter()
        .enumerate()
        .filter_map(|(index, tick)| Some((index, tick.fanfare?)))
        .collect();
    assert_eq!(finished.len(), 3, "the experience line and two levels");
    assert_eq!(
        asked,
        [
            (finished[0] + 1, FanfareId::LevelUp),
            (finished[1] + 1, FanfareId::LevelUp),
        ]
    );
}
