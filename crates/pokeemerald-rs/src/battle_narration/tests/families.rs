//! One test per message family, driving [`Narrator`] with events and expanding
//! the requests against upstream template text.

use assets::items::ItemId;
use assets::{AbilityId, Effectiveness, MoveId};
use battle::{BattleEvent, BattleOutcome, ChangedStat, LoafMessage, StatStage, Status1};

use super::fixtures::{
    battler, narrator, render, request, scene, upstream_fixture, Fixture, RATTATA, SPECIALS,
    ZIGZAGOON,
};
use crate::battle_narration::{
    expand, string_ids as id, AssetNames, BattleKind, NarrationError, NarrationRequest, Narrator,
    Side, TemplateId,
};

fn lines(requests: &[NarrationRequest]) -> Vec<String> {
    let fixture = upstream_fixture();
    requests
        .iter()
        .map(|request| render(&expand(&fixture.table(), &AssetNames, request).unwrap()))
        // The game's apostrophe glyph decodes to a typographic quote.
        .map(|line| line.replace('’', "'"))
        .collect()
}

fn narrate(narrator: &mut Narrator, events: &[BattleEvent]) -> Vec<NarrationRequest> {
    events
        .iter()
        .flat_map(|event| narrator.requests(&AssetNames, event).unwrap())
        .collect()
}

#[test]
fn a_wild_battle_opens_by_naming_the_wild_pokemon() {
    let narrator = narrator(BattleKind::Wild);

    assert_eq!(
        lines(&[narrator.introduction()]),
        ["Wild RATTATA appeared!{CLEAR}"]
    );
    assert_eq!(narrator.initial_send_out(Side::Opponent), None);
    assert_eq!(
        lines(&[narrator.initial_send_out(Side::Player).unwrap()]),
        ["Go! TORCHIC!"]
    );
}

#[test]
fn a_trainer_battle_opens_with_the_challenge_and_the_trainers_send_out() {
    let narrator = narrator(BattleKind::Trainer);

    assert_eq!(
        lines(&[
            narrator.introduction(),
            narrator.initial_send_out(Side::Opponent).unwrap()
        ]),
        [
            "YOUNGSTER BEN\nwould like to battle!{CLEAR}",
            "YOUNGSTER BEN sent\nout RATTATA!"
        ]
    );
}

#[test]
fn a_used_move_is_announced_ahead_of_its_result_with_the_users_prefix() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::UsedMove {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::Missed {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Foe RATTATA used\nTACKLE!",
            "Foe RATTATA's\nattack missed!",
            "TORCHIC used\nEMBER!"
        ]
    );
}

#[test]
fn a_sleeping_user_prints_fast_asleep_in_place_of_its_move_and_wakes_ahead_of_it() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::FastAsleep {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::WokeUp { by_player: true },
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Foe RATTATA is fast\nasleep.",
            "TORCHIC woke up!",
            "TORCHIC used\nEMBER!"
        ]
    );
}

#[test]
fn a_frozen_user_prints_frozen_solid_and_a_thaw_names_the_move_that_caused_it() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::FrozenSolid {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::Thawed { by_player: true },
        BattleEvent::ThawedByMove {
            by_player: true,
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Foe RATTATA is\nfrozen solid!",
            "TORCHIC was\ndefrosted!",
            "TORCHIC was\ndefrosted by EMBER!"
        ]
    );
}

/// `STRINGID_PKMNWASBURNED` names the effect battler and
/// `STRINGID_PKMNWASDEFROSTED` the defender, which is the move's target in
/// both (`battle_message.c:94,101`).
#[test]
fn a_burn_and_a_fire_move_defrost_name_the_target_not_the_user() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::Burned {
            by_player: true,
            move_id: MoveId::EMBER,
        },
        BattleEvent::TargetDefrosted {
            by_player: true,
            move_id: MoveId::EMBER,
        },
        BattleEvent::Burned {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::TargetDefrosted {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Foe RATTATA was burned!",
            "Foe RATTATA was\ndefrosted!",
            "TORCHIC was burned!",
            "TORCHIC was\ndefrosted!"
        ]
    );
}

#[test]
fn a_paralysis_cure_names_the_target_not_the_user() {
    let fixture = Fixture::new(&[(59, "{B_DEF_NAME_WITH_PREFIX} cured marker")], SPECIALS);
    let mut narrator = narrator(BattleKind::Trainer);

    for (by_player, name) in [(true, "Foe RATTATA"), (false, "TORCHIC")] {
        let requests = narrator
            .requests(
                &AssetNames,
                &BattleEvent::TargetParalysisCured {
                    by_player,
                    move_id: MoveId::SMELLING_SALT,
                },
            )
            .unwrap();

        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].template, TemplateId::Table(59));
        assert_eq!(
            render(&expand(&fixture.table(), &AssetNames, &requests[0]).unwrap()),
            format!("{name} cured marker")
        );
    }
}

#[test]
fn a_loafing_user_prints_loafing_around_in_place_of_its_move() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::LoafingAround {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        ["Foe RATTATA is\nloafing around!", "TORCHIC used\nEMBER!"]
    );
}

#[test]
fn a_flinched_user_prints_flinched_in_place_of_its_move() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::Flinched {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
        BattleEvent::Flinched {
            by_player: true,
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        ["Foe RATTATA flinched!", "TORCHIC flinched!"]
    );
}

#[test]
fn a_disobedient_user_prints_its_refusal_in_place_of_its_move() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::Disobeyed {
            message: LoafMessage::Loafing,
        },
        BattleEvent::Disobeyed {
            message: LoafMessage::WontObey,
        },
        BattleEvent::Disobeyed {
            message: LoafMessage::TurnedAway,
        },
        BattleEvent::Disobeyed {
            message: LoafMessage::PretendedNotToNotice,
        },
        BattleEvent::DisobedientSelfHit {
            by_player: true,
            damage: 3,
        },
        BattleEvent::IgnoredOrders,
        BattleEvent::DisobedientNap,
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "TORCHIC is\nloafing around!",
            "TORCHIC won't\nobey!",
            "TORCHIC turned away!",
            "TORCHIC pretended\nnot to notice!",
            "TORCHIC won't\nobey!",
            "It hurt itself in its\nconfusion!",
            "TORCHIC ignored\norders!",
            "TORCHIC began to nap!",
            "TORCHIC\nfell asleep!",
        ]
    );
}

/// A sleeping Snore or Sleep Talk refused by the obedience gate prints its own
/// table string, not the alternate-move one (`BattleScript_IgnoresWhileAsleep`,
/// `data/battle_scripts_1.s:4221`-`:4225`), naming the player's battler.
#[test]
fn a_sleeping_user_s_ignored_order_prints_the_asleep_string_for_the_player() {
    let mut narrator = narrator(BattleKind::Trainer);
    let asleep = narrator
        .requests(&AssetNames, &BattleEvent::IgnoredOrdersWhileAsleep)
        .unwrap();
    let ordinary = narrator
        .requests(&AssetNames, &BattleEvent::IgnoredOrders)
        .unwrap();

    assert_eq!(asleep.len(), 1);
    assert_eq!(asleep[0].template, TemplateId::Table(275));
    assert_eq!(asleep[0].context, ordinary[0].context);
    assert_eq!(ordinary[0].template, TemplateId::Table(276));
}

#[test]
fn a_stat_change_expands_its_nested_stat_and_degree_buffers() {
    let mut narrator = narrator(BattleKind::Wild);
    let fell = BattleEvent::StatFell {
        by_player: true,
        move_id: MoveId::GROWL,
        stat: ChangedStat::Attack,
        new_stage: StatStage::new(-2).unwrap(),
        magnitude: 2,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[fell])),
        ["Wild RATTATA's ATTACK\nharshly fell!"]
    );
}

/// The user's own drop names the user, where a target's drop names the target
/// (`STRINGID_ATTACKERSSTATFELL` against `STRINGID_DEFENDERSSTATFELL`).
#[test]
fn a_users_own_stat_fall_names_the_user_not_the_target() {
    let fell = |by_player| BattleEvent::UserStatFell {
        by_player,
        move_id: MoveId::OVERHEAT,
        stat: ChangedStat::SpAttack,
        new_stage: StatStage::new(-2).unwrap(),
        magnitude: 2,
    };

    let mut narrator = narrator(BattleKind::Wild);
    assert_eq!(
        lines(&narrate(&mut narrator, &[fell(true)])),
        ["TORCHIC's SP. ATK\nharshly fell!"]
    );
    assert_eq!(
        lines(&narrate(&mut narrator, &[fell(false)])),
        ["Wild RATTATA's SP. ATK\nharshly fell!"]
    );
}

/// SUPERPOWER drops Attack then Defense (`BattleScript_AtkDefDown`).
#[test]
fn two_consecutive_user_stat_falls_narrate_two_lines_naming_the_user() {
    let fell = |by_player, stat| BattleEvent::UserStatFell {
        by_player,
        move_id: MoveId::SUPERPOWER,
        stat,
        new_stage: StatStage::new(-1).unwrap(),
        magnitude: 1,
    };

    for (by_player, user) in [(true, "TORCHIC"), (false, "Wild RATTATA")] {
        let mut narrator = narrator(BattleKind::Wild);

        assert_eq!(
            lines(&narrate(
                &mut narrator,
                &[
                    fell(by_player, ChangedStat::Attack),
                    fell(by_player, ChangedStat::Defense),
                ]
            )),
            [
                format!("{user}'s ATTACK\nfell!"),
                format!("{user}'s DEFENSE\nfell!"),
            ],
            "player={by_player}"
        );
    }
}

#[test]
fn tickles_failure_names_the_target_while_every_other_failure_stays_generic() {
    let failed = |by_player, move_id| BattleEvent::ButItFailed { by_player, move_id };

    for (by_player, target) in [(true, "Wild RATTATA"), (false, "TORCHIC")] {
        let mut narrator = narrator(BattleKind::Wild);

        assert_eq!(
            lines(&narrate(
                &mut narrator,
                &[failed(by_player, MoveId::TICKLE)]
            )),
            [format!("{target}'s stats won't\ngo any lower!")],
            "player={by_player}"
        );
        assert_eq!(
            lines(&narrate(
                &mut narrator,
                &[failed(by_player, MoveId::ATTRACT)]
            )),
            ["But it failed!"],
            "player={by_player}"
        );
    }
}

/// Mud Sport's success prints `STRINGID_ELECTRICITYWEAKENED` (315) through
/// `gSportsUsedStringIds[B_MSG_WEAKEN_ELECTRIC]`
/// (`src/battle_message.c:1126`-`:1128`) from either side, with no battler
/// named; a repeat is the generic failure line (229).
#[test]
fn mud_sport_prints_its_field_line_and_a_repeat_fails_generically() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let move_id = MoveId::MUD_SPORT;

        let set = narrate(
            &mut narrator,
            &[BattleEvent::ElectricityWeakened { by_player, move_id }],
        );
        assert_eq!(set.len(), 1, "player={by_player}");
        assert_eq!(set[0].template, TemplateId::Table(315));

        let repeat = narrate(
            &mut narrator,
            &[BattleEvent::ButItFailed { by_player, move_id }],
        );
        assert_eq!(repeat.len(), 1, "player={by_player}");
        assert_eq!(repeat[0].template, TemplateId::Table(229));
    }
}

#[test]
fn a_critical_hit_prints_but_a_plain_hit_prints_nothing() {
    let mut narrator = narrator(BattleKind::Wild);
    let hit = |is_critical| BattleEvent::Hit {
        by_player: true,
        move_id: MoveId::TACKLE,
        damage: 5,
        is_critical,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[hit(true)])),
        ["A critical hit!"]
    );
    assert!(narrate(&mut narrator, &[hit(false)]).is_empty());
}

#[test]
fn an_ability_blocking_a_move_names_the_holder_the_ability_and_the_move() {
    let mut narrator = narrator(BattleKind::Wild);
    let blocked = BattleEvent::SoundproofProtected {
        by_player: false,
        move_id: MoveId::HYPER_VOICE,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[blocked])),
        ["TORCHIC's SOUNDPROOF\nblocks HYPER VOICE!"]
    );
}

#[test]
fn a_status_passed_on_by_an_ability_names_its_holder_and_its_victim() {
    let mut narrator = narrator(BattleKind::Wild);
    let by_target = BattleEvent::ParalyzedByStatic {
        by_player: true,
        move_id: MoveId::TACKLE,
    };
    let by_attacker = BattleEvent::ParalyzedByAttackerSynchronize {
        by_player: true,
        move_id: MoveId::TACKLE,
    };
    let blocked = BattleEvent::SynchronizeLimberProtected {
        by_player: true,
        move_id: MoveId::TACKLE,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[by_target, by_attacker, blocked])),
        [
            "Wild RATTATA's STATIC\nparalyzed TORCHIC!",
            "TORCHIC's SYNCHRONIZE\nparalyzed Wild RATTATA!",
            "TORCHIC's LIMBER\nprevents Wild RATTATA's SYNCHRONIZE from working!"
        ]
    );
}

/// A direct poison move names its target in both guard exits
/// (`BattleScript_AlreadyPoisoned` / `_ImmunityProtected`,
/// `data/battle_scripts_1.s:707-718`), from either side: the message ids are
/// `STRINGID_PKMNALREADYPOISONED` (43) and
/// `STRINGID_PKMNPREVENTSPOISONINGWITH` (201).
#[test]
fn a_direct_poison_guard_names_the_target_and_its_immunity() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let target = Side::user(by_player).other();
        let move_id = MoveId::POISON_POWDER;

        let already = narrate(
            &mut narrator,
            &[BattleEvent::AlreadyPoisoned { by_player, move_id }],
        );
        assert_eq!(already.len(), 1, "player={by_player}");
        assert_eq!(already[0].template, TemplateId::Table(43));
        assert_eq!(already[0].context.attacker, Some(Side::user(by_player)));
        assert_eq!(already[0].context.defender, Some(target));
        assert_eq!(already[0].context.effect, Some(target));

        let immune = narrate(
            &mut narrator,
            &[BattleEvent::ImmunityProtected { by_player, move_id }],
        );
        assert_eq!(immune.len(), 1, "player={by_player}");
        assert_eq!(immune[0].template, TemplateId::Table(201));
        assert_eq!(immune[0].context.defender, Some(target));
        let holder = match target {
            Side::Player => &immune[0].context.player,
            Side::Opponent => &immune[0].context.opponent,
        };
        assert_eq!(
            holder.as_ref().and_then(|battler| battler.ability),
            Some(AbilityId::IMMUNITY),
            "player={by_player}"
        );
    }
}

/// A direct burn move names its target in both guard exits
/// (`BattleScript_AlreadyBurned` / `_WaterVeilPrevents`,
/// `data/battle_scripts_1.s:2191-2202`), from either side: the message ids are
/// `STRINGID_PKMNALREADYHASBURN` (348) and `STRINGID_PKMNSXPREVENTSBURNS`
/// (305).
#[test]
fn a_direct_burn_guard_names_the_target_and_its_water_veil() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let target = Side::user(by_player).other();
        let move_id = MoveId::WILL_O_WISP;

        let already = narrate(
            &mut narrator,
            &[BattleEvent::AlreadyBurned { by_player, move_id }],
        );
        assert_eq!(already.len(), 1, "player={by_player}");
        assert_eq!(already[0].template, TemplateId::Table(348));
        assert_eq!(already[0].context.attacker, Some(Side::user(by_player)));
        assert_eq!(already[0].context.defender, Some(target));
        assert_eq!(already[0].context.effect, Some(target));

        let veil = narrate(
            &mut narrator,
            &[BattleEvent::WaterVeilProtected { by_player, move_id }],
        );
        assert_eq!(veil.len(), 1, "player={by_player}");
        assert_eq!(veil[0].template, TemplateId::Table(305));
        assert_eq!(veil[0].context.effect, Some(target));
        let holder = match target {
            Side::Player => &veil[0].context.player,
            Side::Opponent => &veil[0].context.opponent,
        };
        assert_eq!(
            holder.as_ref().and_then(|battler| battler.ability),
            Some(AbilityId::WATER_VEIL),
            "player={by_player}"
        );
    }
}

/// A burn a direct move put on a Synchronize holder reflects onto the user
/// through the same strings as the poison reflection: burned by the holder's
/// ability (47), the user's Water Veil blocking it (355) and its Fire typing
/// (362).
#[test]
fn a_reflected_burn_names_the_synchronize_holder_and_each_block() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let user = Side::user(by_player);
        let move_id = MoveId::WILL_O_WISP;

        let burned = narrate(
            &mut narrator,
            &[BattleEvent::BurnedBySynchronize { by_player, move_id }],
        );
        assert_eq!(burned.len(), 1, "player={by_player}");
        assert_eq!(burned[0].template, TemplateId::Table(47));
        assert_eq!(burned[0].context.scripting, Some(user.other()));
        assert_eq!(burned[0].context.effect, Some(user));

        let fire = narrate(
            &mut narrator,
            &[BattleEvent::SynchronizeFireTypeProtected { by_player, move_id }],
        );
        assert_eq!(fire.len(), 1, "player={by_player}");
        assert_eq!(fire[0].template, TemplateId::Table(362));
        assert_eq!(fire[0].context.scripting, Some(user.other()));
        assert_eq!(fire[0].context.effect, Some(user));

        let veil = narrate(
            &mut narrator,
            &[BattleEvent::SynchronizeWaterVeilProtected { by_player, move_id }],
        );
        assert_eq!(veil.len(), 1, "player={by_player}");
        assert_eq!(veil[0].template, TemplateId::Table(355));
        let holder = match user {
            Side::Player => &veil[0].context.player,
            Side::Opponent => &veil[0].context.opponent,
        };
        assert_eq!(
            holder.as_ref().and_then(|battler| battler.ability),
            Some(AbilityId::WATER_VEIL),
            "player={by_player}"
        );
    }
}

/// A direct sleep move names its target in all three outcomes
/// (`BattleScript_EffectSleep`, `data/battle_scripts_1.s:284`-`:317`), from
/// either side: `STRINGID_PKMNFELLASLEEP` (35, the target as the effect
/// battler), `STRINGID_PKMNALREADYASLEEP` (37) and
/// `STRINGID_PKMNSTAYEDAWAKEUSING` (119, with the target's ability).
#[test]
fn a_direct_sleep_move_names_its_target_in_each_outcome() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let target = Side::user(by_player).other();
        let move_id = MoveId::HYPNOSIS;

        let slept = narrate(
            &mut narrator,
            &[BattleEvent::SleepInflicted { by_player, move_id }],
        );
        assert_eq!(slept.len(), 1, "player={by_player}");
        assert_eq!(slept[0].template, TemplateId::Table(35));
        assert_eq!(slept[0].context.attacker, Some(Side::user(by_player)));
        assert_eq!(slept[0].context.defender, Some(target));
        assert_eq!(slept[0].context.effect, Some(target));

        let already = narrate(
            &mut narrator,
            &[BattleEvent::AlreadyAsleep { by_player, move_id }],
        );
        assert_eq!(already.len(), 1, "player={by_player}");
        assert_eq!(already[0].template, TemplateId::Table(37));
        assert_eq!(already[0].context.defender, Some(target));

        let awake = narrate(
            &mut narrator,
            &[BattleEvent::SleepAbilityProtected {
                by_player,
                move_id,
                ability: AbilityId::VITAL_SPIRIT,
            }],
        );
        assert_eq!(awake.len(), 1, "player={by_player}");
        assert_eq!(awake[0].template, TemplateId::Table(119));
        assert_eq!(awake[0].context.defender, Some(target));
        let holder = match target {
            Side::Player => &awake[0].context.player,
            Side::Opponent => &awake[0].context.opponent,
        };
        assert_eq!(
            holder.as_ref().and_then(|battler| battler.ability),
            Some(AbilityId::VITAL_SPIRIT),
            "player={by_player}"
        );
    }
}

/// Foresight and Odor Sleuth print `STRINGID_PKMNIDENTIFIED` (150) naming the
/// user and the target (`BattleScript_EffectForesight`,
/// `data/battle_scripts_1.s:1555`-`:1565`), on every landed use from either
/// side. A miss takes the shared `STRINGID_ATTACKMISSED` (23).
#[test]
fn identifying_a_target_names_both_battlers_and_a_miss_stays_shared() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        for move_id in [MoveId::FORESIGHT, MoveId::ODOR_SLEUTH] {
            let identified = narrate(
                &mut narrator,
                &[BattleEvent::Identified { by_player, move_id }],
            );
            assert_eq!(identified.len(), 1, "player={by_player} {move_id:?}");
            assert_eq!(identified[0].template, TemplateId::Table(150));
            assert_eq!(identified[0].context.attacker, Some(Side::user(by_player)));
            assert_eq!(
                identified[0].context.defender,
                Some(Side::user(by_player).other())
            );

            let missed = narrate(&mut narrator, &[BattleEvent::Missed { by_player, move_id }]);
            assert_eq!(missed.len(), 1, "player={by_player} {move_id:?}");
            assert_eq!(missed[0].template, TemplateId::Table(23));
        }
    }
}

/// Fake Out's certain flinch refused by Inner Focus reports
/// `STRINGID_PKMNSXPREVENTSFLINCHING` (347, `BattleScript_FlinchPrevention`,
/// `data/battle_scripts_1.s:4146`-`:4150`), naming the target and its ability.
#[test]
fn inner_focus_naming_its_holder_when_it_refuses_a_flinch() {
    let mut narrator = narrator(BattleKind::Wild);
    for by_player in [true, false] {
        let target = Side::user(by_player).other();
        let requests = narrate(
            &mut narrator,
            &[BattleEvent::InnerFocusProtected {
                by_player,
                move_id: MoveId::FAKE_OUT,
            }],
        );
        assert_eq!(requests.len(), 1, "player={by_player}");
        assert_eq!(requests[0].template, TemplateId::Table(347));
        assert_eq!(requests[0].context.defender, Some(target));
        assert_eq!(
            requests[0].context.effect,
            Some(target),
            "the message reads the effect battler's name and ability"
        );
        let holder = match target {
            Side::Player => &requests[0].context.player,
            Side::Opponent => &requests[0].context.opponent,
        };
        assert_eq!(
            holder.as_ref().and_then(|battler| battler.ability),
            Some(AbilityId::INNER_FOCUS),
            "player={by_player}"
        );
    }
}

/// `ABILITY_EFFECT_SPORE` statuses the attacker through `SetMoveEffect`'s
/// by-ability strings (`src/battle_util.c:2782`-`:2804`,
/// `src/battle_script_commands.c:2491`-`:2499`), with the holder as the
/// scripting battler.
#[test]
fn effect_spore_names_its_holder_and_the_attacker_it_statused() {
    let mut scene = scene(BattleKind::Wild);
    scene.opponent = battler("PARAS", Some(AbilityId::EFFECT_SPORE));
    let mut narrator = Narrator::new(scene);
    let (by_player, move_id) = (true, MoveId::TACKLE);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::AsleepByEffectSpore { by_player, move_id },
                BattleEvent::PoisonedByEffectSpore { by_player, move_id },
                BattleEvent::ParalyzedByEffectSpore { by_player, move_id },
            ]
        )),
        [
            "Wild PARAS's EFFECT SPORE\nmade TORCHIC sleep!",
            "Wild PARAS's EFFECT SPORE\npoisoned TORCHIC!",
            "Wild PARAS's EFFECT SPORE\nparalyzed TORCHIC!",
        ]
    );
}

/// `BattleScript_EffectYawn` names the user and target in
/// `STRINGID_PKMNWASMADEDROWSY`; an Insomnia or Vital Spirit holder is the
/// scripting battler of `STRINGID_PKMNSXMADEITINEFFECTIVE`; the expiry's
/// `BattleScript_YawnMakesAsleep` names the drowsy battler as the effect
/// battler (`data/battle_scripts_1.s:2451`-`:2473`, `:3878`-`:3885`).
#[test]
fn yawn_names_the_user_the_target_and_the_battler_that_fell_asleep() {
    let mut narrator = narrator(BattleKind::Wild);
    let move_id = MoveId::YAWN;

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::MadeDrowsy {
                    by_player: true,
                    move_id
                },
                BattleEvent::MadeDrowsy {
                    by_player: false,
                    move_id
                },
                BattleEvent::YawnAbilityProtected {
                    by_player: true,
                    move_id,
                    ability: AbilityId::INSOMNIA
                },
                BattleEvent::YawnAbilityProtected {
                    by_player: false,
                    move_id,
                    ability: AbilityId::VITAL_SPIRIT
                },
                BattleEvent::FellAsleepFromYawn { by_player: true },
                BattleEvent::FellAsleepFromYawn { by_player: false },
            ]
        )),
        [
            "TORCHIC made\nWild RATTATA drowsy!",
            "Wild RATTATA made\nTORCHIC drowsy!",
            "Wild RATTATA's INSOMNIA\nmade it ineffective!",
            "TORCHIC's VITAL SPIRIT\nmade it ineffective!",
            "TORCHIC\nfell asleep!",
            "Wild RATTATA\nfell asleep!",
        ]
    );
}

/// `BattleScript_EffectPsychUp` prints `STRINGID_PKMNCOPIEDSTATCHANGES` once
/// (`data/battle_scripts_1.s:1797`), naming the user as attacker and the copied
/// target as defender, and never a per-stat line.
#[test]
fn psych_up_prints_one_copied_stat_changes_line_naming_user_then_target() {
    let copied = |by_player| BattleEvent::CopiedStatChanges {
        by_player,
        move_id: MoveId::PSYCH_UP,
    };

    for (by_player, expected) in [
        (true, "TORCHIC copied\nWild RATTATA's stat changes!"),
        (false, "Wild RATTATA copied\nTORCHIC's stat changes!"),
    ] {
        let mut narrator = narrator(BattleKind::Wild);
        let requests = narrate(&mut narrator, &[copied(by_player)]);

        assert_eq!(requests.len(), 1, "player={by_player}");
        assert_eq!(requests[0].template, TemplateId::Table(156));
        assert_eq!(lines(&requests), [expected], "player={by_player}");
    }
}

/// `BattleScript_EffectSpite` prints `STRINGID_PKMNREDUCEDPP` once
/// (`data/battle_scripts_1.s:1356`): the defender placeholder names the target
/// that lost PP, buffer one holds the reduced move and buffer two the PP
/// removed.
#[test]
fn spite_names_the_target_the_reduced_move_and_the_pp_removed() {
    let fixture = Fixture::new(
        &[(
            141,
            "{B_DEF_NAME_WITH_PREFIX} lost {B_BUFF2} from {B_BUFF1}",
        )],
        SPECIALS,
    );
    let reduced = |by_player, amount| BattleEvent::PpReduced {
        by_player,
        move_id: MoveId::SPITE,
        reduced_move: MoveId::SPLASH,
        amount,
    };

    for (by_player, amount, expected) in [
        (true, 2, "Wild RATTATA lost 2 from SPLASH"),
        (false, 5, "TORCHIC lost 5 from SPLASH"),
    ] {
        let mut narrator = narrator(BattleKind::Wild);
        let requests = narrate(&mut narrator, &[reduced(by_player, amount)]);

        assert_eq!(requests.len(), 1, "player={by_player}");
        assert_eq!(requests[0].template, TemplateId::Table(141));
        assert_eq!(
            render(&expand(&fixture.table(), &AssetNames, &requests[0]).unwrap()),
            expected,
            "player={by_player}"
        );
    }
}

/// `BattleScript_EffectPainSplit` prints `STRINGID_SHAREDPAIN` once, after the
/// target's HP update (`data/battle_scripts_1.s:1252`-`:1253`): the user's
/// record is silent, whichever side used the move, and a record that changed
/// nothing prints the same line.
#[test]
fn pain_split_prints_one_shared_pain_line_after_the_target_record() {
    let record =
        |by_player, battler_is_player, hp_before, hp_after| BattleEvent::PainSplitHpChanged {
            by_player,
            move_id: MoveId::PAIN_SPLIT,
            battler_is_player,
            hp_before,
            hp_after,
        };

    for by_player in [true, false] {
        for (user_after, target_after) in [(50, 50), (20, 20)] {
            let mut narrator = narrator(BattleKind::Wild);
            let user = narrate(
                &mut narrator,
                &[record(by_player, by_player, 10, user_after)],
            );
            let target = narrate(
                &mut narrator,
                &[record(by_player, !by_player, 90, target_after)],
            );

            assert!(user.is_empty(), "player={by_player}");
            assert_eq!(target.len(), 1, "player={by_player}");
            assert_eq!(target[0].template, TemplateId::Table(252));
        }
    }
}

/// `BattleScript_SpeedBoostActivates` names the holder as the scripting
/// battler (`data/battle_scripts_1.s:3965`-`:3969`).
#[test]
fn speed_boost_names_its_holder() {
    let mut scene = scene(BattleKind::Wild);
    scene.opponent = battler("NINJASK", Some(AbilityId::SPEED_BOOST));
    let mut narrator = Narrator::new(scene);
    let new_stage = StatStage::new(1).unwrap();

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::SpeedBoostActivated {
                    by_player: false,
                    new_stage,
                },
                BattleEvent::SpeedBoostActivated {
                    by_player: true,
                    new_stage,
                },
            ]
        )),
        [
            "Wild NINJASK's SPEED BOOST\nraised its SPEED!",
            "TORCHIC's SPEED BOOST\nraised its SPEED!",
        ]
    );
}

/// `BattleScript_BurnTurnDmg` and `BattleScript_PoisonTurnDmg` name the
/// battler taking the tick as the attacker (`data/battle_scripts_1.s:3736`-`:3753`).
#[test]
fn end_turn_poison_and_burn_name_the_battler_they_hurt() {
    let mut narrator = narrator(BattleKind::Wild);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::HurtByBurn {
                    by_player: true,
                    damage: 1,
                },
                BattleEvent::HurtByPoison {
                    by_player: false,
                    damage: 1,
                },
            ]
        )),
        [
            "TORCHIC is hurt\nby its burn!",
            "Wild RATTATA is hurt\nby poison!"
        ]
    );
}

/// `gLeechSeedStringIds` prints its set entry for the seeded target
/// (`data/battle_scripts_1.s:1164`-`:1170`) and its drain entry once for the
/// seeded battler, as the attacker, after both HP updates (`:3265`-`:3284`);
/// the seeder's share prints nothing. `BattleScript_ItemHealHP_RemoveItem`
/// names the holder as the scripting battler and its item as the last used one.
#[test]
fn leech_seed_and_oran_berry_print_their_own_messages() {
    let mut narrator = narrator(BattleKind::Wild);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::Seeded {
                    by_player: true,
                    move_id: MoveId::LEECH_SEED,
                },
                BattleEvent::SappedByLeechSeed {
                    by_player: false,
                    damage: 1,
                },
                BattleEvent::LeechSeedHealed {
                    by_player: true,
                    healed: 1,
                },
                BattleEvent::ItemRestoredHealth {
                    by_player: true,
                    item: ItemId::ORAN_BERRY,
                    healed: 10,
                },
            ]
        )),
        [
            "Wild RATTATA was seeded!",
            "Wild RATTATA's health is\nsapped by LEECH SEED!",
            "TORCHIC's ORAN BERRY\nrestored health!",
        ]
    );
}

/// The drain line names the seeded battler on either side, however much HP the
/// seeder's slot gained.
#[test]
fn the_leech_seed_drain_line_names_the_seeded_battler_on_either_side() {
    let mut narrator = narrator(BattleKind::Wild);

    for (seeded_is_player, healed, expected) in [
        (true, 1, "TORCHIC's health is\nsapped by LEECH SEED!"),
        (false, 0, "Wild RATTATA's health is\nsapped by LEECH SEED!"),
    ] {
        assert_eq!(
            lines(&narrate(
                &mut narrator,
                &[
                    BattleEvent::SappedByLeechSeed {
                        by_player: seeded_is_player,
                        damage: 1,
                    },
                    BattleEvent::LeechSeedHealed {
                        by_player: !seeded_is_player,
                        healed,
                    },
                ]
            )),
            [expected]
        );
    }
}

/// `BattleScript_LeechSeedTurnDrain` prints one `gLeechSeedStringIds` entry
/// after both HP updates (`data/battle_scripts_1.s:3265`-`:3284`), and for a
/// Liquid Ooze holder that entry replaces the drain line.
#[test]
fn a_leech_seed_drain_inverted_by_liquid_ooze_prints_only_the_ooze_line() {
    let mut narrator = narrator(BattleKind::Wild);

    for seeded_is_player in [false, true] {
        let requests = narrate(
            &mut narrator,
            &[
                BattleEvent::SappedByLeechSeed {
                    by_player: seeded_is_player,
                    damage: 1,
                },
                BattleEvent::LiquidOoze {
                    by_player: !seeded_is_player,
                    move_id: MoveId::LEECH_SEED,
                    damage: 1,
                },
            ],
        );
        let templates: Vec<TemplateId> = requests.iter().map(|request| request.template).collect();

        assert_eq!(templates, [TemplateId::Table(id::ITSUCKEDLIQUIDOOZE)]);
    }
}

/// `BattleScript_EffectLeechSeed`'s `accuracycheck` jumps to
/// `BattleScript_DoLeechSeed` on a miss (`data/battle_scripts_1.s:1163`), and
/// `Cmd_setseeded` picks `B_MSG_LEECH_SEED_MISS` for that miss and for an
/// already-seeded target alike (`src/battle_script_commands.c:6720`-`:6724`),
/// so either failure names the target (`gLeechSeedStringIds`,
/// `src/battle_message.c:963`) rather than the attacker's generic miss.
#[test]
fn a_missed_or_repeated_leech_seed_names_the_target_that_evaded_it() {
    let mut narrator = narrator(BattleKind::Wild);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::LeechSeedEvaded {
                    by_player: true,
                    move_id: MoveId::LEECH_SEED,
                },
                BattleEvent::LeechSeedEvaded {
                    by_player: false,
                    move_id: MoveId::LEECH_SEED,
                },
            ]
        )),
        [
            "Wild RATTATA evaded\nthe attack!",
            "TORCHIC evaded\nthe attack!",
        ]
    );
}

#[test]
fn attract_names_the_target_and_the_infatuated_actor_with_its_attractor() {
    let mut narrator = narrator(BattleKind::Wild);
    let move_id = MoveId::ATTRACT;

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[
                BattleEvent::Infatuated {
                    by_player: true,
                    move_id,
                },
                BattleEvent::InLove { by_player: false },
                BattleEvent::ImmobilizedByLove {
                    by_player: false,
                    move_id,
                },
                BattleEvent::ObliviousPreventsAttraction {
                    by_player: false,
                    move_id,
                },
            ]
        )),
        [
            "Wild RATTATA\nfell in love!",
            "Wild RATTATA is in love\nwith TORCHIC!",
            "Wild RATTATA is\nimmobilized by love!",
            "TORCHIC's OBLIVIOUS\nprevents romance!",
        ]
    );
}

/// `BattleScript_CuteCharmActivates` prints `STRINGID_PKMNSXINFATUATEDY` with
/// the holder as the defender and the infatuated attacker
/// (`data/battle_scripts_1.s:4193`-`:4197`).
#[test]
fn cute_charm_names_its_holder_and_the_attacker_it_infatuated() {
    let mut scene = scene(BattleKind::Wild);
    scene.opponent = battler("SKITTY", Some(AbilityId::CUTE_CHARM));
    let mut narrator = Narrator::new(scene);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[BattleEvent::InfatuatedByCuteCharm {
                by_player: true,
                move_id: MoveId::TACKLE,
            }]
        )),
        ["Wild SKITTY's CUTE CHARM\ninfatuated TORCHIC!"]
    );
}

#[test]
fn a_replacement_is_named_after_the_faint_that_precedes_it() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::Fainted { by_player: false },
        BattleEvent::TrainerSentOut {
            species: ZIGZAGOON,
            party_slot: 1,
            bench_remaining: 0,
        },
        BattleEvent::Missed {
            by_player: false,
            move_id: MoveId::TACKLE,
        },
    ];
    let requests = narrate(&mut narrator, &events);

    assert_eq!(
        lines(&requests),
        [
            "Foe RATTATA\nfainted!{CLEAR}",
            "YOUNGSTER BEN sent\nout ZIGZAGOON!",
            "Foe ZIGZAGOON's\nattack missed!"
        ]
    );
}

#[test]
fn the_players_replacement_wording_follows_the_health_scale() {
    let spoken = |hp_scale| {
        let mut scene = scene(BattleKind::Wild);
        scene.hp_scale = hp_scale;
        let mut narrator = Narrator::new(scene);
        let event = BattleEvent::PlayerSentOut {
            species: RATTATA,
            reserves_remaining: 1,
        };
        lines(&narrate(&mut narrator, &[event]))
    };

    assert_eq!(spoken(0), ["Go! RATTATA!"]);
    assert_eq!(spoken(1), ["Do it! RATTATA!"]);
    assert_eq!(spoken(2), ["Go for it, RATTATA!"]);
    assert_eq!(spoken(3), ["Your foe's weak!\nGet 'em, RATTATA!"]);
}

#[test]
fn experience_and_move_learning_print_in_upstream_order() {
    let mut narrator = narrator(BattleKind::Wild);
    let events = [
        BattleEvent::ExpGained {
            amount: 1234,
            boosted: false,
        },
        BattleEvent::MoveLearnPrompt {
            move_id: MoveId::EMBER,
        },
        BattleEvent::MoveReplaced {
            learned: MoveId::EMBER,
            forgotten: MoveId::SCRATCH,
            slot: 0,
        },
        BattleEvent::MoveLearnDeclined {
            move_id: MoveId::EMBER,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "TORCHIC gained\n1234 EXP. Points!{CLEAR}",
            "TORCHIC is trying to\nlearn EMBER.{CLEAR}",
            "But, TORCHIC can't learn\nmore than four moves.{CLEAR}",
            "Delete a move to make\nroom for EMBER?",
            "1, 2, and... Poof!{CLEAR}",
            "TORCHIC forgot\nSCRATCH.{CLEAR}",
            "And...{CLEAR}",
            "TORCHIC learned\nEMBER!{CLEAR}",
            // `decode_to_string` spells `{PAUSE 32}` as its control code.
            "{CTRL:0x08}Stop learning\nEMBER?",
            "TORCHIC did not learn\nEMBER.{CLEAR}",
        ]
    );
}

#[test]
fn a_trainer_victory_prints_the_defeat_the_trainers_words_then_the_prize() {
    let mut narrator = narrator(BattleKind::Trainer);
    let events = [
        BattleEvent::MoneyGained(120),
        BattleEvent::Ended(BattleOutcome::PlayerWon),
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Player defeated\nYOUNGSTER BEN!{CLEAR}",
            "Good battle!{CTRL:0x09}",
            "BRENDAN got ¥120\nfor winning!{CLEAR}"
        ]
    );
}

#[test]
fn a_loss_prints_both_whiteout_messages_and_a_wild_win_prints_nothing() {
    let mut narrator = narrator(BattleKind::Wild);

    assert_eq!(
        lines(&narrate(
            &mut narrator,
            &[BattleEvent::Ended(BattleOutcome::PlayerLost)]
        )),
        [
            "BRENDAN is out of\nusable POKéMON!{CLEAR}",
            "BRENDAN whited out!"
        ]
    );
    assert!(narrate(
        &mut narrator,
        &[BattleEvent::Ended(BattleOutcome::PlayerWon)]
    )
    .is_empty());
}

#[test]
fn running_and_a_fleeing_wild_pokemon_print_their_own_lines() {
    let mut narrator = narrator(BattleKind::Wild);
    let events = [
        BattleEvent::RunAttempt {
            by_player: true,
            success: false,
        },
        BattleEvent::RunAttempt {
            by_player: true,
            success: true,
        },
        BattleEvent::Ended(BattleOutcome::PlayerRan),
        BattleEvent::WildFled,
        BattleEvent::Ended(BattleOutcome::WildFled),
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "Can't escape!{CLEAR}",
            "Got away safely!{CLEAR}",
            "Wild RATTATA fled!"
        ]
    );
}

#[test]
fn a_cured_status_that_names_no_status_is_refused() {
    let mut narrator = narrator(BattleKind::Wild);
    let event = BattleEvent::ShedSkinCured {
        by_player: true,
        status: Status1::Healthy,
    };

    assert_eq!(
        narrator.requests(&AssetNames, &event),
        Err(NarrationError::MissingContext("cured status"))
    );
}

/// Shed Skin names the cured status through `STATUS1_POISON` for either
/// poison (`pokeemerald/src/battle_util.c:2620-2638`), so a bad poison cure
/// narrates exactly as an ordinary one, whatever its stored counter.
#[test]
fn a_shed_skin_bad_poison_cure_narrates_as_poison() {
    for by_player in [true, false] {
        let expected = narrator(BattleKind::Wild).requests(
            &AssetNames,
            &BattleEvent::ShedSkinCured {
                by_player,
                status: Status1::Poisoned,
            },
        );
        assert!(expected.is_ok(), "{expected:?}");
        for counter in [0, 5, 15] {
            let toxic = narrator(BattleKind::Wild).requests(
                &AssetNames,
                &BattleEvent::ShedSkinCured {
                    by_player,
                    status: Status1::BadPoisoned { counter },
                },
            );
            assert_eq!(toxic, expected, "counter {counter}, by_player {by_player}");
        }
    }
}

#[test]
fn a_request_keeps_the_names_it_was_made_with() {
    let mut narrator = narrator(BattleKind::Wild);
    let before = narrate(
        &mut narrator,
        &[BattleEvent::Missed {
            by_player: false,
            move_id: MoveId::TACKLE,
        }],
    );
    narrate(
        &mut narrator,
        &[BattleEvent::TrainerSentOut {
            species: ZIGZAGOON,
            party_slot: 1,
            bench_remaining: 0,
        }],
    );

    assert_eq!(lines(&before), ["Wild RATTATA's\nattack missed!"]);
    assert_eq!(
        request(TemplateId::Table(23), before[0].context.clone()),
        before[0]
    );
    assert_eq!(narrator.scene().opponent.name, "ZIGZAGOON");
    assert_eq!(narrator.scene().opponent.ability, None);
}

#[test]
fn a_staged_replacement_supplies_its_nickname_and_ability_to_later_requests() {
    let mut narrator = narrator(BattleKind::Wild);
    narrator.stage_replacement(Side::Player, battler("ACE", Some(AbilityId::WATER_ABSORB)));
    let events = [
        BattleEvent::PlayerSentOut {
            species: RATTATA,
            reserves_remaining: 0,
        },
        BattleEvent::AbilityHealed {
            by_player: false,
            move_id: MoveId::TACKLE,
            healed: 3,
            ability: AbilityId::WATER_ABSORB,
        },
    ];
    let mut requests = narrate(&mut narrator, &events);
    requests[1].template = TemplateId::Table(197);
    let fixture = Fixture::new(
        &[(
            197,
            "{B_DEF_NAME_WITH_PREFIX} restored HP\nusing its {B_DEF_ABILITY}!",
        )],
        SPECIALS,
    );

    let printed: Vec<String> = requests
        .iter()
        .map(|request| render(&expand(&fixture.table(), &AssetNames, request).unwrap()))
        .collect();

    assert_eq!(
        printed,
        ["Go! ACE!", "ACE restored HP\nusing its WATER ABSORB!"]
    );
}

#[test]
fn a_hit_prints_its_critical_line_before_its_effectiveness_line() {
    let mut narrator = narrator(BattleKind::Wild);
    let events = [
        BattleEvent::Hit {
            by_player: true,
            move_id: MoveId::TACKLE,
            damage: 9,
            is_critical: true,
        },
        BattleEvent::TypeEffectiveness {
            by_player: true,
            effectiveness: Effectiveness::SuperEffective,
        },
        BattleEvent::TypeEffectiveness {
            by_player: true,
            effectiveness: Effectiveness::NotVeryEffective,
        },
    ];

    assert_eq!(
        lines(&narrate(&mut narrator, &events)),
        [
            "A critical hit!",
            "It's super effective!",
            "It's not very effective…"
        ]
    );
}

#[test]
fn a_run_away_escape_names_the_fleeing_battler_and_its_ability() {
    let mut scene = scene(BattleKind::Wild);
    scene.player = battler("TORCHIC", Some(AbilityId::RUN_AWAY));
    let mut narrator = Narrator::new(scene);
    let escape = BattleEvent::RunAttempt {
        by_player: true,
        success: true,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[escape])),
        ["TORCHIC fled\nusing RUN AWAY!{CLEAR}"]
    );
}

#[test]
fn a_full_hp_water_absorb_activation_says_the_move_was_made_useless() {
    let mut scene = scene(BattleKind::Wild);
    scene.opponent = battler("VAPOREON", Some(AbilityId::WATER_ABSORB));
    let mut narrator = Narrator::new(scene);
    let useless = BattleEvent::AbsorbMadeMoveUseless {
        by_player: true,
        move_id: MoveId::WATER_GUN,
        ability: AbilityId::WATER_ABSORB,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[useless])),
        ["Wild VAPOREON's WATER ABSORB\nmade WATER GUN useless!"]
    );
}

#[test]
fn a_color_change_type_change_names_the_holder_its_ability_and_the_new_type() {
    let mut scene = scene(BattleKind::Wild);
    scene.opponent = battler("KECLEON", Some(AbilityId::COLOR_CHANGE));
    let mut narrator = Narrator::new(scene);
    let changed = BattleEvent::TypeChanged {
        by_player: true,
        move_id: MoveId::WATER_GUN,
        new_type: assets::Type::Water,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[changed])),
        ["Wild KECLEON's COLOR CHANGE\nmade it the WATER type!"]
    );
}

#[test]
fn a_users_own_type_change_names_the_user_and_the_new_type() {
    // `STRINGID_PKMNCHANGEDTYPE` (73) names the attacker, and no ability.
    let fixture = Fixture::new(
        &[(73, "{B_ATK_NAME_WITH_PREFIX} marker {B_BUFF1}")],
        SPECIALS,
    );
    let cases = [
        (BattleKind::Wild, true, "TORCHIC marker WATER"),
        (BattleKind::Wild, false, "Wild RATTATA marker WATER"),
        (BattleKind::Trainer, false, "Foe RATTATA marker WATER"),
    ];
    for (kind, by_player, expected) in cases {
        let changed = BattleEvent::UserTypeChanged {
            by_player,
            move_id: MoveId::CAMOUFLAGE,
            new_type: assets::Type::Water,
        };
        let lines: Vec<String> = narrate(&mut narrator(kind), &[changed])
            .iter()
            .map(|request| render(&expand(&fixture.table(), &AssetNames, request).unwrap()))
            .collect();

        assert_eq!(lines, [expected], "{kind:?}, by player: {by_player}");
    }
}

#[test]
fn an_unstaged_send_out_still_names_the_absorbing_ability() {
    let mut narrator = narrator(BattleKind::Trainer);
    let sent_out = BattleEvent::TrainerSentOut {
        species: ZIGZAGOON,
        party_slot: 1,
        bench_remaining: 0,
    };
    let absorbed = [
        BattleEvent::AbsorbMadeMoveUseless {
            by_player: true,
            move_id: MoveId::WATER_GUN,
            ability: AbilityId::WATER_ABSORB,
        },
        BattleEvent::AbilityHealed {
            by_player: true,
            move_id: MoveId::THUNDER_SHOCK,
            healed: 3,
            ability: AbilityId::VOLT_ABSORB,
        },
    ];

    narrate(&mut narrator, &[sent_out]);
    assert_eq!(narrator.scene().opponent.ability, None);
    assert_eq!(
        lines(&narrate(&mut narrator, &absorbed)),
        [
            "Foe ZIGZAGOON's WATER ABSORB\nmade WATER GUN useless!",
            "Foe ZIGZAGOON restored HP\nusing its VOLT ABSORB!",
        ]
    );
}

#[test]
fn replacement_wording_reflects_opponent_health_at_send_out() {
    let mut narrator = narrator(BattleKind::Wild);
    let sent_out = BattleEvent::PlayerSentOut {
        species: RATTATA,
        reserves_remaining: 1,
    };

    narrator.observe_opponent_health(30, 30);
    assert_eq!(
        lines(&narrate(&mut narrator, &[sent_out])),
        ["Go! RATTATA!"]
    );
    narrator.observe_opponent_health(2, 30);
    assert_eq!(
        lines(&narrate(&mut narrator, &[sent_out])),
        ["Your foe's weak!\nGet 'em, RATTATA!"]
    );
}

#[test]
fn opponent_health_maps_to_upstreams_hp_thresholds() {
    let scale = |current, max| {
        let mut narrator = narrator(BattleKind::Wild);
        narrator.observe_opponent_health(current, max);
        narrator.scene().hp_scale
    };

    assert_eq!(scale(100, 100), 0);
    assert_eq!(scale(70, 100), 0);
    assert_eq!(scale(69, 100), 1);
    assert_eq!(scale(40, 100), 1);
    assert_eq!(scale(39, 100), 2);
    assert_eq!(scale(10, 100), 2);
    assert_eq!(scale(9, 100), 3);
    assert_eq!(scale(1, 1000), 3);
    assert_eq!(scale(0, 100), 0);
}

#[test]
fn declining_a_move_asks_stop_learning_before_did_not_learn() {
    let mut narrator = narrator(BattleKind::Wild);
    let requests = narrate(
        &mut narrator,
        &[BattleEvent::MoveLearnDeclined {
            move_id: MoveId::EMBER,
        }],
    );
    let templates: Vec<TemplateId> = requests.iter().map(|r| r.template).collect();
    // STRINGID_STOPLEARNINGMOVE = 20, STRINGID_DIDNOTLEARNMOVE = 21.
    assert_eq!(templates, [TemplateId::Table(20), TemplateId::Table(21)]);
}

/// `Cmd_getexp` buffers `STRINGID_ABOOSTED` for a traded recipient's award and
/// `STRINGID_EMPTYSTRING4` otherwise (`src/battle_script_commands.c:3381`-`:3397`).
#[test]
fn a_boosted_award_reads_gained_a_boosted() {
    let mut narrator = narrator(BattleKind::Wild);
    let award = |boosted| BattleEvent::ExpGained {
        amount: 69,
        boosted,
    };

    assert_eq!(
        lines(&narrate(&mut narrator, &[award(false), award(true)])),
        [
            "TORCHIC gained\n69 EXP. Points!{CLEAR}",
            "TORCHIC gained a boosted\n69 EXP. Points!{CLEAR}",
        ]
    );
}

/// `Cmd_getexp` buffers the recipient's nickname and the new level as a
/// left-aligned number of up to three digits
/// (`src/battle_script_commands.c:3450`-`:3463`).
#[test]
fn a_level_up_names_the_recipient_and_its_new_level() {
    let mut narrator = narrator(BattleKind::Trainer);
    let level = |new_level| BattleEvent::LevelGained {
        party_slot: 0,
        new_level,
    };

    let requests = narrate(&mut narrator, &[level(6), level(16), level(100)]);

    // `STRINGID_PKMNGREWTOLV` = 14.
    let templates: Vec<TemplateId> = requests.iter().map(|r| r.template).collect();
    assert_eq!(templates, [TemplateId::Table(14); 3]);
    assert_eq!(
        lines(&requests),
        [
            "TORCHIC rank\n6 now{CLEAR}",
            "TORCHIC rank\n16 now{CLEAR}",
            "TORCHIC rank\n100 now{CLEAR}",
        ]
    );
}

#[test]
fn a_trace_copy_names_the_holder_the_source_and_the_copied_ability() {
    for (kind, player_line, opponent_line) in [
        (
            BattleKind::Wild,
            "TORCHIC TRACED\nWild RATTATA's LIMBER!",
            "Wild RATTATA TRACED\nTORCHIC's LIMBER!",
        ),
        (
            BattleKind::Trainer,
            "TORCHIC TRACED\nFoe RATTATA's LIMBER!",
            "Foe RATTATA TRACED\nTORCHIC's LIMBER!",
        ),
    ] {
        for (by_player, expected) in [(true, player_line), (false, opponent_line)] {
            let mut narrator = narrator(kind);
            let event = BattleEvent::TracedAbility {
                by_player,
                ability: AbilityId::LIMBER,
            };
            assert_eq!(
                lines(&narrate(&mut narrator, &[event])),
                [expected],
                "{kind:?}, by_player {by_player}"
            );
            let holder = if by_player {
                &narrator.scene().player
            } else {
                &narrator.scene().opponent
            };
            assert_eq!(
                holder.ability,
                Some(AbilityId::LIMBER),
                "later messages read the copied ability"
            );
        }
    }
}
