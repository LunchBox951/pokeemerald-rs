//! Draining a Liquid Ooze holder: the HP it actually loses damages the
//! seeder's slot instead of healing it
//! (`BattleScript_LeechSeedTurnDrain`, `data/battle_scripts_1.s:3265`-`:3284`).

use super::*;

/// The level-50, max-IV Ooze Tentacool: an eighth of it is 14.
const HOLDER_MAX_HP: u32 = 115;
/// The level-50, max-IV Wurmple: an eighth of it is 15.
const RECEIVER_MAX_HP: u32 = 120;

fn ooze() -> BattlePokemon {
    mon(TENTACOOL, &[SPLASH]).with_ability_slot(LIQUID_OOZE_SLOT)
}

fn side(is_player: bool) -> BattlerSide {
    if is_player {
        BattlerSide::Player
    } else {
        BattlerSide::Enemy
    }
}

/// One wild turn with the already-seeded Ooze `holder` on the chosen side,
/// spending the turn's overhead draws only.
fn ooze_turn(
    holder_is_player: bool,
    holder: BattlePokemon,
    receiver: BattlePokemon,
) -> (Battle, Vec<BattleEvent>) {
    let holder = seeded_by(holder, side(!holder_is_player));
    let (player, enemy) = if holder_is_player {
        (holder, receiver)
    } else {
        (receiver, holder)
    };
    let (battle, events, rng) = wild_turn(player, enemy, &TURN_OVERHEAD);
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 3, "the inverted drain draws nothing");
    (battle, events)
}

/// The events an end-of-turn drain, a status tick or a faint reports.
fn residual_events(events: &[BattleEvent]) -> Vec<BattleEvent> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::SappedByLeechSeed { .. }
                    | BattleEvent::LiquidOoze { .. }
                    | BattleEvent::LeechSeedHealed { .. }
                    | BattleEvent::HurtByPoison { .. }
                    | BattleEvent::HurtByBurn { .. }
                    | BattleEvent::Fainted { .. }
            )
        })
        .copied()
        .collect()
}

fn drained(holder_is_player: bool, holder_loss: u32, receiver_loss: u32) -> [BattleEvent; 2] {
    [
        BattleEvent::SappedByLeechSeed {
            by_player: holder_is_player,
            damage: holder_loss,
        },
        BattleEvent::LiquidOoze {
            by_player: !holder_is_player,
            move_id: LEECH_SEED,
            damage: receiver_loss,
        },
    ]
}

#[test]
fn the_drain_damages_the_seeder_by_the_hp_the_holder_actually_lost() {
    // (holder HP, receiver HP, holder loss, receiver loss): a full-health and
    // an injured seeder, then an overkilled holder, an overkilled seeder and
    // both overkilled.
    let cases = [
        (HOLDER_MAX_HP, RECEIVER_MAX_HP, 14, 14),
        (HOLDER_MAX_HP, 90, 14, 14),
        (10, 30, 10, 10),
        (HOLDER_MAX_HP, 5, 14, 5),
        (5, 5, 5, 5),
    ];
    for holder_is_player in [false, true] {
        for (holder_hp, receiver_hp, holder_loss, receiver_loss) in cases {
            let case = format!("player holds {holder_is_player}, {holder_hp} vs {receiver_hp}");
            let holder = ooze();
            let receiver = mon(WURMPLE, &[SPLASH]);
            assert_eq!(holder.stats().max_hp, HOLDER_MAX_HP);
            assert_eq!(receiver.stats().max_hp, RECEIVER_MAX_HP);

            let (battle, events) = ooze_turn(
                holder_is_player,
                with_hp(holder, holder_hp),
                with_hp(receiver, receiver_hp),
            );

            let holder_fainted = holder_hp == holder_loss;
            let receiver_fainted = receiver_hp == receiver_loss;
            let mut expected = drained(holder_is_player, holder_loss, receiver_loss).to_vec();
            if holder_fainted {
                expected.push(BattleEvent::Fainted {
                    by_player: holder_is_player,
                });
            }
            if receiver_fainted {
                expected.push(BattleEvent::Fainted {
                    by_player: !holder_is_player,
                });
            }
            assert_eq!(residual_events(&events), expected, "{case}");

            let (holder_after, receiver_after) = if holder_is_player {
                (battle.player(), battle.enemy())
            } else {
                (battle.enemy(), battle.player())
            };
            assert_eq!(holder_after.current_hp(), holder_hp - holder_loss, "{case}");
            assert_eq!(
                receiver_after.current_hp(),
                receiver_hp - receiver_loss,
                "{case}"
            );

            let player_fainted = if holder_is_player {
                holder_fainted
            } else {
                receiver_fainted
            };
            let expected_outcome = if player_fainted {
                Some(BattleOutcome::PlayerLost)
            } else if holder_fainted || receiver_fainted {
                Some(BattleOutcome::PlayerWon)
            } else {
                None
            };
            assert_eq!(battle.outcome(), expected_outcome, "{case}");
        }
    }
}

#[test]
fn a_surviving_player_is_rewarded_after_the_residual_faint_and_a_fainted_one_is_not() {
    let player = mon(WURMPLE, &[SPLASH]);
    let experience = player.experience();
    let (battle, events) = ooze_turn(false, with_hp(ooze(), 5), player);
    let award = BattleEvent::ExpGained {
        amount: 750,
        boosted: false,
    };
    assert!(
        position(&events, &BattleEvent::Fainted { by_player: false }) < position(&events, &award),
        "{events:?}"
    );
    assert_eq!(battle.player().experience(), experience + 750);

    let player = with_hp(mon(WURMPLE, &[SPLASH]), 5);
    let (battle, events) = ooze_turn(false, with_hp(ooze(), 5), player);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::ExpGained { .. })),
        "{events:?}"
    );
    assert_eq!(battle.player().experience(), experience);
}

#[test]
fn a_one_point_tick_damages_the_seeder_by_one() {
    let holder =
        max_iv_mon(&Dex::new(), TENTACOOL, 1, vec![SPLASH]).with_ability_slot(LIQUID_OOZE_SLOT);
    assert_eq!(holder.stats().max_hp, 12);

    let (battle, events) = ooze_turn(false, holder, mon(WURMPLE, &[SPLASH]));

    assert_eq!(residual_events(&events), drained(false, 1, 1));
    assert_eq!(battle.player().current_hp(), RECEIVER_MAX_HP - 1);
}

#[test]
fn only_the_seeded_holders_ability_inverts_the_drain() {
    let enemy = seeded_by(mon(WURMPLE, &[SPLASH]), BattlerSide::Player);

    let (battle, events, rng) = wild_turn(wounded(ooze(), 30), enemy, &TURN_OVERHEAD);

    rng.assert_exhausted();
    assert_eq!(
        residual_events(&events),
        [
            BattleEvent::SappedByLeechSeed {
                by_player: false,
                damage: 15,
            },
            BattleEvent::LeechSeedHealed {
                by_player: true,
                healed: 15,
            },
        ]
    );
    assert_eq!(battle.player().current_hp(), HOLDER_MAX_HP - 15);
}

/// The script reports both faints and returns without `checkteamslost`, so the
/// faster holder's burn still ticks after its drain felled the last seeder.
#[test]
fn a_living_holder_keeps_its_own_residuals_after_the_drain_fells_the_seeder() {
    let mut holder = ooze();
    holder.set_status1(Status1::Burned);
    let tick = burn_residual_damage(HOLDER_MAX_HP);

    let (battle, events) = ooze_turn(false, holder, with_hp(mon(WURMPLE, &[SPLASH]), 5));

    let mut expected = drained(false, 14, 5).to_vec();
    expected.push(BattleEvent::Fainted { by_player: true });
    expected.push(BattleEvent::HurtByBurn {
        by_player: false,
        damage: tick,
    });
    assert_eq!(residual_events(&events), expected);
    assert_eq!(battle.enemy().current_hp(), HOLDER_MAX_HP - 14 - tick);
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerLost));
}

/// The other order: a lethal drain on the faster holder still leaves the
/// damaged seeder its own pass, and the fainted holder gets no burn tick.
#[test]
fn a_lethal_drain_still_runs_the_damaged_seeders_residuals() {
    let mut holder = with_hp(ooze(), 5);
    holder.set_status1(Status1::Burned);
    let mut receiver = mon(WURMPLE, &[SPLASH]);
    receiver.set_status1(Status1::Poisoned);
    let tick = poison_residual_damage(RECEIVER_MAX_HP);

    let (battle, events) = ooze_turn(false, holder, receiver);

    let mut expected = drained(false, 5, 5).to_vec();
    expected.push(BattleEvent::Fainted { by_player: false });
    expected.push(BattleEvent::HurtByPoison {
        by_player: true,
        damage: tick,
    });
    assert_eq!(residual_events(&events), expected);
    assert_eq!(battle.player().current_hp(), RECEIVER_MAX_HP - 5 - tick);
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
}

/// Both active battlers faint while only the player holds a reserve: the
/// enemy's exhaustion decides the battle before any replacement is sent out.
#[test]
fn a_double_faint_with_only_a_player_reserve_is_won_without_a_send_out() {
    let player = with_hp(mon(WURMPLE, &[SPLASH]), 5);
    let reserve = mon(ZIGZAGOON, &[SPLASH]);
    let enemy = seeded_by(with_hp(ooze(), 5), BattlerSide::Player);

    let mut rng = SequenceRng::new(TURN_OVERHEAD);
    let mut battle = Battle::new_with_player_reserves(
        Dex::new(),
        player,
        vec![reserve],
        enemy,
        false,
        None,
        &mut rng,
    )
    .unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::PlayerSentOut { .. } | BattleEvent::ExpGained { .. }
        )),
        "{events:?}"
    );
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
}
