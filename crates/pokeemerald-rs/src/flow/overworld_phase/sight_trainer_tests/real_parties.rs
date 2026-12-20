//! The four Route 103 sight trainers whose real parties fight (Andrew,
//! Rhett, Marcos, Pete), each driven end to end through the production
//! path: the player steps into the trainer's real cone, the trigger admits the
//! trainer, the approach plays out, the handoff builds the real extracted party,
//! the headless battle runs to its conclusion, and the defeated flag and prize
//! money land.
//!
//! Nothing here borrows the stand-in party of [`super::support::seed_battle`].
//! The approach's message box either takes its documented fallback (a
//! pack-less phase cannot open one, `sight_trainer_approach::advance_intro_message`),
//! which starts the battle the frame the speech would have opened, or opens
//! against a pack on disk and is confirmed by the alternating A presses; the
//! speech's own handshake has its own tests in `approach_handoff`.
//!
//! # Where the goldens come from
//!
//! Every personality and original-trainer id below is computed from
//! `CreateNPCTrainerParty` (`battle_main.c:1960-2073`), not read back from
//! the code under test: a male personality base `0x88`, plus the wrapping
//! Gen III byte sum of the trainer's name and then each species' name,
//! carried across the party, shifted left by eight. The shared stream is
//! seeded to `1`, so `Random()` yields `0x41C6, 0xAC21, 0xD2EE, 0x1FB7,
//! 0x79E3, 0xB6A8, 0x4AFA` (`random.c:11-15`); each member consumes two for
//! its `Random32()` original-trainer id (low half first, none of these
//! rolls shiny), and `Battle::new_trainer` then spends one for the
//! turn-order seed (`battle_main.c:3852-3861`). A Torchic lead is used
//! because its Blaze ability and neutral typing keep every trainer's switch
//! evaluation out of play, which the battle crate does not model.
//!
//! # Where the stream starts
//!
//! The goldens above name the stream the instant construction begins, after every presented
//! field frame of the approach, and each such frame also spends the per-frame shared-stream
//! draw ([`FRAME_DRAWS`]) after its callbacks. The tests therefore model the approach frame by
//! frame (`shared_rng_test_support`): the approach lasts a number of frames fixed by
//! `trainer_see.c` and the intro speech, and the stream starts from the seed that those frames
//! carry to [`CONSTRUCTION_STREAM_STATE`]. The frame that builds the party and starts the battle
//! hands the field to the battle, so it takes no frame draw; its callbacks (construction) draw
//! first. Battle turns are battle-owned frames, which this model leaves without a frame draw: the
//! field's frame draw is the only one it covers.

use assets::trainers::TrainerId;
use assets::{AbilityId, MoveId, SpeciesId};
use engine::overworld::{Direction, PlayerState};
use platform::{ButtonState, Buttons};

use super::super::test_support::{
    advance_draws, pressed, quiet_field_frames, seed_before_frames, state_after_frames, FRAME_DRAWS,
};
use super::super::{ActiveBattle, OverworldPhase};
use super::support::*;
use crate::flow::shared_rng_test_support::FrameDraws;

const TORCHIC: u16 = 280;
const SLASH: u16 = 163;
/// The shared stream's state when the handoff frame begins to build the party: the state the
/// goldens below are computed from (module docs).
const CONSTRUCTION_STREAM_STATE: u32 = 1;

/// The frame, counted from the admitting frame as frame 0, on which the trainer starts its first
/// walked tile (or, with none to walk, its face-the-player action): the lock handoff, the icon's
/// sixty frames and its three dispatch frames (`trainer_see.c:150-154`, 490-505).
const FIRST_TILE_FRAME: usize = LOCK_HANDOFF_AT_REST + EXCLAMATION_ICON_FRAMES + 3;
/// Frames a trainer takes to cross one tile.
const FRAMES_PER_TILE: usize = engine::overworld::WALK_FRAMES_PER_TILE as usize;
/// Frames from the end of the trainer's walk ([`FIRST_TILE_FRAME`] plus sixteen per walked
/// tile) to the frame the intro speech opens: the frame that turns the player, the face wait,
/// the frame that enables the script, and the speech frame itself (`trainer_see.c:508-539`,
/// 655-664).
const FRAMES_FROM_WALK_END_TO_SPEECH: usize = 4;

/// One mon of a trainer's party as `CreateNPCTrainerParty` builds it.
struct Member {
    species: u16,
    level: u8,
    /// `fixed_ivs` of the party entry's raw IV byte: every stat gets this.
    iv: u8,
    personality: u32,
    ot_id: u32,
    ability: AbilityId,
    moves: &'static [MoveId],
}

struct Fighter {
    name: &'static str,
    id: u16,
    /// Where the player stands.
    tile: (i32, i32),
    /// Tiles the trainer walks before stopping beside the player: the distance from the
    /// trainer's authored tile less one (`trainer_see.c:289-292`).
    walk_tiles: usize,
    facing: Direction,
    elevation: u8,
    party: &'static [Member],
    /// `4 * lastMonLevel * classValue` (`Cmd_getmoneyreward`).
    prize: u32,
    /// The shared stream after construction and the battle's turn-order seed.
    rng_after_construction: u32,
    /// The battle's own turn-order seed: the last of those draws.
    random_turn_number: u16,
    /// The stream after the Torchic lead's one-hit wins: each attacking turn
    /// spends the turn-order seed, `AI_CheckBadMove`'s four simulated-damage
    /// rolls and its final tie choice, then Slash's accuracy, critical,
    /// damage and secondary-chance draws (ten), and a knocked-out target
    /// answers nothing. Andrew's three members are 7 + 3 * 10 draws in all,
    /// a single-member party 3 + 10.
    rng_after_battle: u32,
}

const FIGHTERS: [Fighter; 4] = [
    Fighter {
        name: "Andrew",
        walk_tiles: 1,
        id: 336,
        tile: (50, 10),
        facing: Direction::North,
        elevation: 3,
        party: &[
            Member {
                species: 129,
                level: 5,
                iv: 0,
                personality: 0x000A_B988,
                ot_id: 0xAC21_41C6,
                ability: AbilityId::SWIFT_SWIM,
                moves: &[MoveId::SPLASH],
            },
            Member {
                species: 72,
                level: 10,
                iv: 0,
                personality: 0x0016_4988,
                ot_id: 0x1FB7_D2EE,
                ability: AbilityId::CLEAR_BODY,
                moves: &[MoveId::POISON_STING, MoveId::SUPERSONIC],
            },
            Member {
                species: 129,
                level: 15,
                iv: 0,
                personality: 0x0021_0288,
                ot_id: 0xB6A8_79E3,
                ability: AbilityId::SWIFT_SWIM,
                moves: &[MoveId::SPLASH, MoveId::TACKLE],
            },
        ],
        prize: 600,
        rng_after_construction: 0x4AFA_DDCE,
        random_turn_number: 0x4AFA,
        rng_after_battle: 0x8C29_FAE4,
    },
    Fighter {
        name: "Rhett",
        walk_tiles: 0,
        id: 703,
        tile: (67, 6),
        facing: Direction::North,
        elevation: 3,
        party: &[Member {
            species: 335,
            level: 15,
            iv: 12,
            personality: 0x000A_0D88,
            ot_id: 0xAC21_41C6,
            ability: AbilityId::THICK_FAT,
            moves: &[
                MoveId::FOCUS_ENERGY,
                MoveId::SAND_ATTACK,
                MoveId::ARM_THRUST,
                MoveId::VITAL_THROW,
            ],
        }],
        prize: 480,
        rng_after_construction: 0xD2EE_F54A,
        random_turn_number: 0xD2EE,
        rng_after_battle: 0x7937_654C,
    },
    Fighter {
        name: "Marcos",
        walk_tiles: 0,
        id: 702,
        tile: (67, 8),
        facing: Direction::South,
        elevation: 3,
        party: &[Member {
            species: 100,
            level: 15,
            iv: 12,
            personality: 0x000A_1F88,
            ot_id: 0xAC21_41C6,
            ability: AbilityId::SOUNDPROOF,
            moves: &[
                MoveId::CHARGE,
                MoveId::TACKLE,
                MoveId::SCREECH,
                MoveId::SONIC_BOOM,
            ],
        }],
        prize: 480,
        rng_after_construction: 0xD2EE_F54A,
        random_turn_number: 0xD2EE,
        rng_after_battle: 0x7937_654C,
    },
    Fighter {
        name: "Pete",
        walk_tiles: 0,
        id: 735,
        tile: (36, 12),
        facing: Direction::South,
        elevation: 1,
        party: &[Member {
            species: 72,
            level: 15,
            iv: 0,
            personality: 0x000A_0988,
            ot_id: 0xAC21_41C6,
            ability: AbilityId::CLEAR_BODY,
            moves: &[MoveId::POISON_STING, MoveId::SUPERSONIC, MoveId::CONSTRICT],
        }],
        prize: 120,
        rng_after_construction: 0xD2EE_F54A,
        random_turn_number: 0xD2EE,
        rng_after_battle: 0x7937_654C,
    },
];

/// Route 103 with `fighter`'s cone reaching the player. Pete stands at
/// elevation 1, which the fixture's uniform elevation-3 ground would hide
/// from his cone, so that one cell is raised to match.
fn phase_in_cone_of(fighter: &Fighter) -> OverworldPhase {
    let player = PlayerState::new(fighter.tile, fighter.elevation, fighter.facing);
    let (x, y) = fighter.tile;
    let scene = if fighter.elevation == 3 {
        crate::overworld::test_support::synthetic_scene(80, 16)
    } else {
        // The trainer stands one tile from the player, and settles on its own
        // cell's elevation (`ObjectEventUpdateElevation`), so the player's
        // tile and its four neighbours carry the fighter's elevation.
        let (x, y) = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
        let cells = [(x, y), (x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
            .map(|at| (at, fighter.elevation));
        crate::overworld::test_support::synthetic_scene_with_cell_elevations(80, 16, &cells)
    };
    let mut phase = OverworldPhase::for_test(scene, ROUTE_103, player, None);
    phase.rng = engine::rng::Rng::new(CONSTRUCTION_STREAM_STATE);
    phase.set_fresh_lead_for_test(lead(TORCHIC, 50, SLASH));
    phase
}

fn assert_member_matches(name: &str, index: usize, member: &Member, mon: &battle::BattlePokemon) {
    let context = format!("{name} member {index}");
    assert_eq!(mon.species(), SpeciesId(member.species), "{context}");
    assert_eq!(mon.level(), member.level, "{context}");
    assert_eq!(mon.personality(), member.personality, "{context}");
    assert_eq!(mon.original_trainer_id(), member.ot_id, "{context}");
    assert_eq!(mon.ivs().as_array(), [member.iv; 6], "{context}");
    assert_eq!(mon.ability(), member.ability, "{context}");
    assert_eq!(mon.held_item(), assets::items::ItemId::NONE, "{context}");
    let moves: Vec<MoveId> = mon.moves().iter().map(|slot| slot.move_id).collect();
    assert_eq!(moves, member.moves, "{context}");
}

/// Trainer action selection never uses items, so a fighting trainer's bag
/// must be empty for the fight to be the one upstream plays.
#[test]
fn the_four_fighting_trainers_carry_no_bag_items() {
    for fighter in &FIGHTERS {
        let bag = battle::trainer_data(TrainerId(fighter.id)).unwrap().items;
        assert!(
            bag.iter().all(|item| *item == assets::items::ItemId::NONE),
            "{}: {bag:?}",
            fighter.name
        );
    }
}

/// Steps `phase` until its approach hands off to the battle, a confirm press on every other
/// frame (a pack on disk opens the real intro box, which waits for a fresh confirm edge;
/// without one the documented fallback starts the battle directly). `between` runs after each
/// frame that has not yet handed off, with the frame number. Returns how many frames it
/// presented, the handing-off one included.
fn step_to_handoff(
    phase: &mut OverworldPhase,
    mut between: impl FnMut(usize, &mut OverworldPhase),
) -> usize {
    for frame in 0..600 {
        phase.step(if frame % 2 == 1 {
            pressed(Buttons::A)
        } else {
            ButtonState::new()
        });
        if phase.is_sight_trainer_battle_active() {
            return frame + 1;
        }
        between(frame, phase);
    }
    panic!("the approach never handed off");
}

/// Whether this phase's pack source opens the real intro box: the same call production makes
/// to open it, so a pack the test host has but cannot open counts as absent, as it does there.
fn intro_box_opens() -> bool {
    crate::overworld::dialog::NpcDialog::open_at_speed(
        &crate::pack_source::PackSource::Runtime,
        vec![engine::text::Token::End],
        engine::text::render::TextSpeed::Mid,
    )
    .is_ok()
}

/// How many field frames `fighter`'s approach presents before the frame that hands off to the
/// battle, the admitting frame counted as the first.
///
/// Without an intro box (no pack) the documented fallback starts the battle the frame the speech
/// would have opened, so the count follows from the upstream timing alone: the trainer's first
/// tile starts on [`FIRST_TILE_FRAME`], each further walked tile takes sixteen frames, and the
/// speech opens [`FRAMES_FROM_WALK_END_TO_SPEECH`] frames after the last one starts (the
/// player-facing turn, `TRSEE_PLAYER_FACE_WAIT`, the script's enabling frame, the speech):
/// 68 for a trainer who walks no tile, 84 for one tile.
///
/// With a pack the real box opens on that frame and waits for the speech to print and a fresh
/// confirm, a duration the text printer owns. The count then comes from a probe run on the same
/// pack, which the caller still checks frame by frame against the stream model.
fn field_frames_before_handoff(fighter: &Fighter) -> usize {
    if !intro_box_opens() {
        return FIRST_TILE_FRAME
            + FRAMES_PER_TILE * fighter.walk_tiles
            + FRAMES_FROM_WALK_END_TO_SPEECH;
    }
    let mut probe = phase_in_cone_of(fighter);
    probe.step(ButtonState::new());
    step_to_handoff(&mut probe, |_, _| {})
}

/// The draws party construction makes: two for each member's original-trainer id and one for
/// the battle's turn-order seed.
fn construction_draws(fighter: &Fighter) -> usize {
    2 * fighter.party.len() + 1
}

/// The draws one attacking turn of the Torchic lead's win makes, one turn per party member
/// ([`Fighter::rng_after_battle`]).
const BATTLE_TURN_DRAWS: usize = 10;

/// The frames from admission through the handoff: the approach's field frames, then the frame
/// whose callbacks build the party and hand the field to the battle.
fn approach_to_construction(fighter: &Fighter) -> Vec<FrameDraws> {
    let mut frames = quiet_field_frames(field_frames_before_handoff(fighter));
    frames.push(FrameDraws::unowned(construction_draws(fighter)));
    frames
}

/// The seed from which `fighter`'s approach reaches [`CONSTRUCTION_STREAM_STATE`] on the frame
/// that builds the party.
fn seed_for_construction(fighter: &Fighter) -> u32 {
    seed_before_frames(
        CONSTRUCTION_STREAM_STATE,
        FRAME_DRAWS,
        &quiet_field_frames(field_frames_before_handoff(fighter)),
    )
}

/// The battle the phase handed off to, on the frame it started.
fn handed_off_battle(phase: &OverworldPhase) -> &battle::Battle {
    match phase.active_battle.as_ref() {
        Some(ActiveBattle::SightTrainer { battle, .. }) => battle,
        _ => panic!("no sight trainer battle is active"),
    }
}

/// The cone only admits the trainer: nothing is built, and until the approach completes the
/// shared stream moves only by the per-frame draw. The handoff then builds exactly the party
/// and stream state upstream's `CreateNPCTrainerParty` would (it runs after the intro).
#[test]
fn each_cone_builds_the_real_party_with_upstream_construction_draws() {
    for fighter in &FIGHTERS {
        let mut phase = phase_in_cone_of(fighter);
        let frames_before_handoff = field_frames_before_handoff(fighter);
        let start = seed_for_construction(fighter);
        phase.rng = engine::rng::Rng::new(start);

        phase.step(ButtonState::new());

        assert!(
            phase.sight_approach.is_some(),
            "{}: the cone must start the approach",
            fighter.name
        );
        assert!(!phase.is_sight_trainer_battle_active(), "{}", fighter.name);
        assert_eq!(
            phase.rng.state(),
            state_after_frames(start, FRAME_DRAWS, &quiet_field_frames(1)),
            "{}: admission must not construct the party",
            fighter.name
        );
        let presented = step_to_handoff(&mut phase, |frame, phase| {
            assert_eq!(
                phase.rng.state(),
                state_after_frames(start, FRAME_DRAWS, &quiet_field_frames(frame + 2)),
                "{}: the approach must draw nothing beyond each frame's own draw",
                fighter.name
            );
        });
        assert_eq!(
            presented, frames_before_handoff,
            "{}: the frame that hands off follows the field frames the approach lasts",
            fighter.name
        );

        let battle = handed_off_battle(&phase);
        let bench = battle.trainer().expect("a trainer battle").bench();
        assert_eq!(
            1 + bench.len(),
            fighter.party.len(),
            "{}: party size",
            fighter.name
        );
        for (index, (member, mon)) in fighter
            .party
            .iter()
            .zip(std::iter::once(battle.enemy()).chain(bench))
            .enumerate()
        {
            assert_member_matches(fighter.name, index, member, mon);
        }
        assert_eq!(
            battle.random_turn_number(),
            fighter.random_turn_number,
            "{}",
            fighter.name
        );
        assert_eq!(
            phase.rng.state(),
            fighter.rng_after_construction,
            "{}: draws spent by construction",
            fighter.name
        );
        assert_eq!(
            state_after_frames(start, FRAME_DRAWS, &approach_to_construction(fighter)),
            fighter.rng_after_construction,
            "{}: the frame-by-frame model of the approach reaches the same state",
            fighter.name
        );
    }
}

/// A draw that lands on the shared stream during the approach is part of the stream the
/// party is built from: `CreateNPCTrainerParty` runs once the intro is done, so Rhett's
/// original-trainer id and the battle's turn-order seed follow the stream as it stands at
/// the handoff. The draw is injected between frames, after the frame that has just been
/// presented took its own, so it shifts the party exactly one draw however many frame draws
/// the approach makes.
#[test]
fn a_draw_during_the_approach_shifts_the_party_built_at_its_end() {
    let rhett = &FIGHTERS[1];
    assert_eq!(rhett.name, "Rhett", "setup: the fixture row");
    let mut phase = phase_in_cone_of(rhett);
    let mut reference = engine::rng::Rng::new(CONSTRUCTION_STREAM_STATE);
    let draws: Vec<u16> = (0..4).map(|_| reference.next_u16()).collect();
    assert_eq!(draws, [0x41C6, 0xAC21, 0xD2EE, 0x1FB7], "setup: the stream");

    // The same start as the undisturbed approach: the injected draw is the only difference.
    let frames_before_handoff = field_frames_before_handoff(rhett);
    let start = seed_for_construction(rhett);
    phase.rng = engine::rng::Rng::new(start);
    // The admitting frame and the four stepped ones before `between(3)` run.
    let presented_at_injection = 5;
    let before_injection = state_after_frames(
        start,
        FRAME_DRAWS,
        &quiet_field_frames(presented_at_injection),
    );
    let after_injection = advance_draws(before_injection, 1);

    phase.step(ButtonState::new());
    assert!(phase.sight_approach.is_some(), "setup: the cone admits");
    let mut injected = None;
    let presented = step_to_handoff(&mut phase, |frame, phase| {
        if frame == 3 {
            assert_eq!(
                phase.rng.state(),
                before_injection,
                "setup: the stream stood where the frame draws alone leave it"
            );
            injected = Some(phase.rng.next_u16());
            assert_eq!(
                phase.rng.state(),
                after_injection,
                "setup: the injected draw is one draw on that stream"
            );
        }
    });
    assert_eq!(
        presented, frames_before_handoff,
        "setup: the approach length"
    );
    assert_eq!(
        injected,
        Some(u16::try_from(after_injection >> 16).unwrap()),
        "setup: the approach took one draw, the first of the stream as the frames left it"
    );

    // Frames, then the draw between two of them (a callback-less event ahead of the frame
    // that follows it), then the frame that builds the party.
    let mut schedule = quiet_field_frames(presented_at_injection);
    schedule.push(FrameDraws::unowned(1));
    schedule.extend(quiet_field_frames(
        frames_before_handoff - presented_at_injection,
    ));
    schedule.push(FrameDraws::unowned(construction_draws(rhett)));
    assert_eq!(
        state_after_frames(start, FRAME_DRAWS, &schedule),
        advance_draws(CONSTRUCTION_STREAM_STATE, 1 + construction_draws(rhett)),
        "setup: the model puts the injected draw ahead of the construction draws"
    );

    let battle = handed_off_battle(&phase);
    assert_eq!(
        battle.enemy().original_trainer_id(),
        u32::from(draws[2]) << 16 | u32::from(draws[1]),
        "the OT id is built from the stream after the intervening draw"
    );
    assert_eq!(battle.random_turn_number(), draws[3]);
    assert_eq!(
        phase.rng.state(),
        0x1FB7_5CF5,
        "four draws are spent in all beyond the frame draws: one intervening, two for the OT id, \
         one for the turn"
    );
    assert_eq!(
        phase.rng.state(),
        state_after_frames(start, FRAME_DRAWS, &schedule),
        "the frame-by-frame model reaches the same state"
    );
    assert_eq!(battle.enemy().personality(), rhett.party[0].personality);
    assert_eq!(battle.enemy().ivs().as_array(), [rhett.party[0].iv; 6]);
}

/// Cone, approach walk, battle and conclusion for each trainer, with the
/// defeated flag, the prize money and the lead's return checked at the end.
#[test]
fn each_cone_runs_start_to_conclusion_and_rewards_the_win() {
    for fighter in &FIGHTERS {
        let mut phase = phase_in_cone_of(fighter);
        let flag = TRAINER_FLAGS_START + fighter.id;
        let money_before = phase.save1().money;
        let start = seed_for_construction(fighter);
        phase.rng = engine::rng::Rng::new(start);

        phase.step(ButtonState::new());
        assert!(phase.sight_approach.is_some(), "{}", fighter.name);

        let mut handed_off = false;
        for frame in 0..600 {
            // A pack on disk opens the real intro box, which waits for a
            // fresh confirm edge; without one the documented fallback starts
            // the battle directly. Alternating frames serve both.
            phase.step(if frame % 2 == 1 {
                pressed(Buttons::A)
            } else {
                ButtonState::new()
            });
            if phase.is_sight_trainer_battle_active() {
                handed_off = true;
                break;
            }
            assert_eq!(
                phase.rng.state(),
                state_after_frames(start, FRAME_DRAWS, &quiet_field_frames(frame + 2)),
                "{}: the approach must draw nothing beyond each frame's own draw",
                fighter.name
            );
        }
        assert!(handed_off, "{}: the approach must hand off", fighter.name);
        assert_eq!(
            active_sight_trainer_id(&phase),
            Some(TrainerId(fighter.id)),
            "{}",
            fighter.name
        );
        assert!(
            phase.lead_for_test().is_none(),
            "{}: lead on loan",
            fighter.name
        );

        let outcome = play_out_sight_battle(&mut phase, 64);
        assert_eq!(
            outcome,
            Some(battle::BattleOutcome::PlayerWon),
            "{}",
            fighter.name
        );
        assert_eq!(
            phase.rng.state(),
            fighter.rng_after_battle,
            "{}: draws spent from construction to the win",
            fighter.name
        );
        // Every battle frame is battle-owned; this model gives those no field frame draw.
        let mut schedule = approach_to_construction(fighter);
        schedule.extend(vec![
            FrameDraws::unowned(BATTLE_TURN_DRAWS);
            fighter.party.len()
        ]);
        assert_eq!(
            state_after_frames(start, FRAME_DRAWS, &schedule),
            fighter.rng_after_battle,
            "{}: the frame-by-frame model of cone, battle and win reaches the same state",
            fighter.name
        );
        assert!(!phase.is_sight_trainer_battle_active(), "{}", fighter.name);
        assert!(
            phase.lead_for_test().is_some(),
            "{}: lead returned",
            fighter.name
        );
        assert_eq!(
            phase.save1().event_data.flag_get(flag),
            Ok(true),
            "{}: defeated flag",
            fighter.name
        );
        assert_eq!(
            phase.save1().money - money_before,
            fighter.prize,
            "{}: prize",
            fighter.name
        );

        for _ in 0..FRAMES_STANDING_STILL {
            phase.step(ButtonState::new());
            assert!(
                phase.sight_approach.is_none() && !phase.is_sight_trainer_battle_active(),
                "{}: a defeated trainer must not re-trigger",
                fighter.name
            );
        }
    }
}
