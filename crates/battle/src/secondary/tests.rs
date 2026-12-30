use super::{
    ensure_admissible, is_confuse_hit_effect, is_fake_out_effect, is_flinch_hit_effect,
    is_poison_hit_effect, is_recoil_effect, is_secondary_effect, is_speed_down_hit_effect,
    recoil_fraction, resolve_synchronize_poison_reflection, spend_effect_chance_draw,
    trampoline_for_effect, RecoilFraction, SecondaryApplication,
    SynchronizePoisonReflectionOutcome, EFFECT_CONFUSE_HIT, EFFECT_POISON_HIT,
    SECONDARY_TRAMPOLINES,
};
use crate::damage::STRUGGLE;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

const TACKLE: MoveId = MoveId::TACKLE;
/// `MOVE_DOUBLE_EDGE` (`EFFECT_DOUBLE_EDGE`, Normal, power 120, accuracy 100).
const DOUBLE_EDGE: MoveId = MoveId::DOUBLE_EDGE;
/// `MOVE_VOLT_TACKLE` shares `EFFECT_DOUBLE_EDGE`.
const VOLT_TACKLE: MoveId = MoveId::VOLT_TACKLE;
const TWINEEDLE: MoveId = MoveId::TWINEEDLE;
const POISON_STING: MoveId = MoveId::POISON_STING;
const POISON_TAIL: MoveId = MoveId::POISON_TAIL;
const THUNDER_SHOCK: MoveId = MoveId::THUNDER_SHOCK;
const ICE_BEAM: MoveId = MoveId::ICE_BEAM;
/// `MOVE_PSYBEAM` (`EFFECT_CONFUSE_HIT`), 100 accuracy, 10% chance, Psychic type.
const PSYBEAM: MoveId = MoveId::PSYBEAM;
/// `MOVE_DYNAMIC_PUNCH` (`EFFECT_CONFUSE_HIT`), 100% `secondaryEffectChance`.
const DYNAMIC_PUNCH: MoveId = MoveId::DYNAMIC_PUNCH;
const DRAW_WRAPPING_BELOW_ICE_BEAM_CHANCE: u16 = 109;
const DRAW_WRAPPING_ONTO_ICE_BEAM_CHANCE: u16 = 110;
const FAKE_OUT: MoveId = MoveId::FAKE_OUT;
const TAKE_DOWN: MoveId = MoveId::TAKE_DOWN;
const SUBMISSION: MoveId = MoveId::SUBMISSION;
const UNKNOWN_EFFECT: MoveEffect = MoveEffect(u8::MAX);

/// `SPECIES_ZIGZAGOON`, Normal-type: eligible for poison, no interfering
/// ability.
const ZIGZAGOON: u16 = 288;
/// `SPECIES_EKANS`: mono Poison-type, immune to poison outright.
const EKANS: u16 = 23;
/// `SPECIES_MAGNEMITE`: Electric/Steel, immune to poison outright.
const MAGNEMITE: u16 = 81;
/// `SPECIES_ZANGOOSE`: Immunity in its only ability slot.
const ZANGOOSE: u16 = 380;
/// `SPECIES_WURMPLE`: Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// `SPECIES_DUNSPARCE`: Serene Grace in its primary ability slot.
/// `SPECIES_KECLEON`: Color Change in its only ability slot.
const KECLEON: u16 = SpeciesId::KECLEON.0;
const DUNSPARCE: u16 = 206;
/// `SPECIES_RALTS`: Synchronize in its primary ability slot.
const RALTS: u16 = 392;
/// `SPECIES_DRATINI`: Shed Skin in its only ability slot, and Dragon-type,
/// so the type guard does not pre-empt the poison-landing check.
const DRATINI: u16 = 147;
/// `SPECIES_MACHOP`: Guts in its primary ability slot.
const MACHOP: u16 = 66;
/// `SPECIES_MILOTIC`: Marvel Scale in its primary ability slot.
const MILOTIC: u16 = 329;
/// `SPECIES_SPINDA`: Own Tempo in its only ability slot.
const SPINDA: u16 = 308;

const PRIMARY_ABILITY_PERSONALITY: u32 = 0;

fn mon(dex: &Dex, species: u16) -> BattlePokemon {
    BattlePokemon::new(
        dex,
        SpeciesId(species),
        10,
        MAX_IVS,
        PRIMARY_ABILITY_PERSONALITY,
        vec![TACKLE],
    )
    .unwrap()
}

#[test]
fn trampoline_effects_are_sorted_and_free_of_duplicates() {
    let ids: Vec<u8> = SECONDARY_TRAMPOLINES
        .iter()
        .map(|trampoline| trampoline.effect.id())
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        ids, sorted,
        "SECONDARY_TRAMPOLINES must be sorted and unique"
    );
    assert_eq!(SECONDARY_TRAMPOLINES.len(), 33);
}

#[test]
fn certain_trampolines_have_the_expected_effects_and_target_sides() {
    let certain: Vec<(MoveEffect, &str, bool)> = SECONDARY_TRAMPOLINES
        .iter()
        .filter(|trampoline| trampoline.certain)
        .map(|trampoline| {
            (
                trampoline.effect,
                trampoline.move_effect,
                trampoline.affects_user,
            )
        })
        .collect();
    assert_eq!(
        certain,
        [
            (MoveEffect::RECOIL, "MOVE_EFFECT_RECOIL_25", true),
            (MoveEffect::RAPID_SPIN, "MOVE_EFFECT_RAPIDSPIN", true),
            (MoveEffect::FAKE_OUT, "MOVE_EFFECT_FLINCH", false),
            (MoveEffect::SUPERPOWER, "MOVE_EFFECT_ATK_DEF_DOWN", true),
            (MoveEffect::DOUBLE_EDGE, "MOVE_EFFECT_RECOIL_33", true),
            (MoveEffect::OVERHEAT, "MOVE_EFFECT_SP_ATK_TWO_DOWN", true),
        ]
    );
}

/// One expected trampoline row, re-derived from
/// `pokeemerald/data/battle_scripts_1.s` and
/// `pokeemerald/include/constants/battle_move_effects.h` rather than read back
/// from `SECONDARY_TRAMPOLINES`, so a corrupted row cannot agree by
/// construction.
#[derive(Debug, PartialEq, Eq)]
struct ExpectedRow {
    effect_id: u8,
    move_effect: &'static str,
    certain: bool,
    affects_user: bool,
}

impl ExpectedRow {
    const fn chance_on_target(effect_id: u8, move_effect: &'static str) -> Self {
        Self {
            effect_id,
            move_effect,
            certain: false,
            affects_user: false,
        }
    }

    const fn chance_on_user(effect_id: u8, move_effect: &'static str) -> Self {
        Self {
            effect_id,
            move_effect,
            certain: false,
            affects_user: true,
        }
    }

    const fn certain_on_target(effect_id: u8, move_effect: &'static str) -> Self {
        Self {
            effect_id,
            move_effect,
            certain: true,
            affects_user: false,
        }
    }

    const fn certain_on_user(effect_id: u8, move_effect: &'static str) -> Self {
        Self {
            effect_id,
            move_effect,
            certain: true,
            affects_user: true,
        }
    }
}

#[test]
fn every_trampoline_row_matches_its_upstream_script() {
    let rows: Vec<ExpectedRow> = SECONDARY_TRAMPOLINES
        .iter()
        .map(|trampoline| ExpectedRow {
            effect_id: trampoline.effect.id(),
            move_effect: trampoline.move_effect,
            certain: trampoline.certain,
            affects_user: trampoline.affects_user,
        })
        .collect();
    assert_eq!(
        rows,
        [
            ExpectedRow::chance_on_target(2, "MOVE_EFFECT_POISON"), // battle_scripts_1.s:319-321
            ExpectedRow::chance_on_target(4, "MOVE_EFFECT_BURN"),   // battle_scripts_1.s:362-364
            ExpectedRow::chance_on_target(5, "MOVE_EFFECT_FREEZE"), // battle_scripts_1.s:366-368
            ExpectedRow::chance_on_target(6, "MOVE_EFFECT_PARALYSIS"), // battle_scripts_1.s:370-372
            ExpectedRow::chance_on_target(31, "MOVE_EFFECT_FLINCH"), // battle_scripts_1.s:668-670
            ExpectedRow::chance_on_target(34, "MOVE_EFFECT_PAYDAY"), // battle_scripts_1.s:720-722
            ExpectedRow::chance_on_target(36, "MOVE_EFFECT_TRI_ATTACK"), // battle_scripts_1.s:731-733
            // Whirlpool's setup falls into the unflagged Wrap handler.
            ExpectedRow::chance_on_target(42, "MOVE_EFFECT_WRAP"), // battle_scripts_1.s:830-837
            ExpectedRow::certain_on_user(48, "MOVE_EFFECT_RECOIL_25"), // battle_scripts_1.s:897-899
            ExpectedRow::chance_on_target(68, "MOVE_EFFECT_ATK_MINUS_1"), // battle_scripts_1.s:1040-1042
            ExpectedRow::chance_on_target(69, "MOVE_EFFECT_DEF_MINUS_1"), // battle_scripts_1.s:1044-1046
            ExpectedRow::chance_on_target(70, "MOVE_EFFECT_SPD_MINUS_1"), // battle_scripts_1.s:1048-1050
            ExpectedRow::chance_on_target(71, "MOVE_EFFECT_SP_ATK_MINUS_1"), // battle_scripts_1.s:1052-1054
            ExpectedRow::chance_on_target(72, "MOVE_EFFECT_SP_DEF_MINUS_1"), // battle_scripts_1.s:1056-1058
            ExpectedRow::chance_on_target(73, "MOVE_EFFECT_ACC_MINUS_1"), // battle_scripts_1.s:1060-1062
            ExpectedRow::chance_on_target(76, "MOVE_EFFECT_CONFUSION"), // battle_scripts_1.s:1071-1073
            // Snore's asleep branch prepares the flinch before joining the
            // shared hit tail (battle_scripts_1.s:1270-1272).
            ExpectedRow::chance_on_target(92, "MOVE_EFFECT_FLINCH"),
            ExpectedRow::chance_on_target(105, "MOVE_EFFECT_STEAL_ITEM"), // battle_scripts_1.s:1440-1442
            // Thaw Hit prepares Burn, not a Thaw-named effect.
            ExpectedRow::chance_on_target(125, "MOVE_EFFECT_BURN"), // battle_scripts_1.s:1679-1681
            ExpectedRow::certain_on_user(129, "MOVE_EFFECT_RAPIDSPIN"), // battle_scripts_1.s:1716-1718
            ExpectedRow::chance_on_user(138, "MOVE_EFFECT_DEF_PLUS_1"), // battle_scripts_1.s:1764-1766
            ExpectedRow::chance_on_user(139, "MOVE_EFFECT_ATK_PLUS_1"), // battle_scripts_1.s:1768-1770
            ExpectedRow::chance_on_user(140, "MOVE_EFFECT_ALL_STATS_UP"), // battle_scripts_1.s:1772-1774
            // Twister dispatches (battle_scripts_1.s:167) into the unflagged
            // flinch handler.
            ExpectedRow::chance_on_target(146, "MOVE_EFFECT_FLINCH"), // battle_scripts_1.s:1826-1832
            // Flinch/Minimize dispatches to Stomp (battle_scripts_1.s:171,
            // :1898-1901), which falls into the same unflagged flinch handler.
            ExpectedRow::chance_on_target(150, "MOVE_EFFECT_FLINCH"), // battle_scripts_1.s:1830-1832
            ExpectedRow::certain_on_target(158, "MOVE_EFFECT_FLINCH"), // battle_scripts_1.s:2048-2052
            ExpectedRow::certain_on_user(182, "MOVE_EFFECT_ATK_DEF_DOWN"), // battle_scripts_1.s:2388-2390
            ExpectedRow::chance_on_target(188, "MOVE_EFFECT_KNOCK_OFF"), // battle_scripts_1.s:2475-2477
            ExpectedRow::certain_on_user(198, "MOVE_EFFECT_RECOIL_33"), // battle_scripts_1.s:2567-2569
            // Blaze Kick dispatches (battle_scripts_1.s:221) into the
            // unflagged Burn handler.
            ExpectedRow::chance_on_target(200, "MOVE_EFFECT_BURN"), // battle_scripts_1.s:362-364
            ExpectedRow::chance_on_target(202, "MOVE_EFFECT_TOXIC"), // battle_scripts_1.s:2640-2642
            ExpectedRow::certain_on_user(204, "MOVE_EFFECT_SP_ATK_TWO_DOWN"), // battle_scripts_1.s:2648-2650
            // Poison Tail dispatches (battle_scripts_1.s:230) into the
            // unflagged Poison handler.
            ExpectedRow::chance_on_target(209, "MOVE_EFFECT_POISON"), // battle_scripts_1.s:319-321
        ]
    );
}

#[test]
fn lookup_returns_metadata_for_table_members() {
    let dex = Dex::new();
    for (move_id, name) in [
        (POISON_STING, "MOVE_EFFECT_POISON"),
        (THUNDER_SHOCK, "MOVE_EFFECT_PARALYSIS"),
    ] {
        let effect = dex.move_data(move_id).unwrap().effect;
        assert!(is_secondary_effect(effect), "move {}", move_id.0);
        assert_eq!(trampoline_for_effect(effect).unwrap().move_effect, name);
    }
    let plain = dex.move_data(TACKLE).unwrap().effect;
    assert!(!is_secondary_effect(plain));
    assert_eq!(trampoline_for_effect(plain), None);
    assert!(!is_secondary_effect(UNKNOWN_EFFECT));
}

#[test]
fn both_poison_wrappers_are_modelled_with_distinct_effect_identities() {
    let dex = Dex::new();
    assert!(is_poison_hit_effect(EFFECT_POISON_HIT));
    assert_eq!(
        dex.move_data(POISON_STING).unwrap().effect,
        EFFECT_POISON_HIT
    );

    assert!(is_poison_hit_effect(MoveEffect::POISON_TAIL));
    assert_eq!(
        dex.move_data(POISON_TAIL).unwrap().effect,
        MoveEffect::POISON_TAIL
    );
    assert_ne!(EFFECT_POISON_HIT, MoveEffect::POISON_TAIL);
    for effect in [EFFECT_POISON_HIT, MoveEffect::POISON_TAIL] {
        let row = trampoline_for_effect(effect).unwrap();
        assert_eq!(row.move_effect, "MOVE_EFFECT_POISON");
        assert!(!row.certain && !row.affects_user);
    }

    assert!(!is_poison_hit_effect(MoveEffect::POISON_FANG));
    assert!(!is_poison_hit_effect(dex.move_data(TACKLE).unwrap().effect));
}

#[test]
fn a_plain_move_discards_one_draw_even_when_the_hit_has_no_effect() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(dex.move_data(TACKLE).unwrap().secondary_effect_chance, 0);
    for had_effect in [true, false] {
        for value in [0u16, 29, 30, 99, u16::MAX] {
            let mut rng = SequenceRng::new([value]);
            assert_eq!(
                spend_effect_chance_draw(
                    &dex,
                    TACKLE,
                    AbilityId::NONE,
                    had_effect,
                    &defender,
                    &mut rng
                ),
                Ok(SecondaryApplication::None)
            );
            assert_eq!(rng.draws(), 1, "value {value}, had_effect {had_effect}");
        }
    }
}

#[test]
fn a_successful_unported_effect_chance_fails_closed_after_drawing() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(dex.move_data(ICE_BEAM).unwrap().secondary_effect_chance, 10);

    let mut successful_roll_rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            ICE_BEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut successful_roll_rng
        ),
        Err(BattleError::UnportedSecondaryEffect(ICE_BEAM))
    );
    assert_eq!(successful_roll_rng.draws(), 1);

    let mut failed_roll_rng = SequenceRng::new([10]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            ICE_BEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut failed_roll_rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(failed_roll_rng.draws(), 1);

    let mut ineffective_hit_rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            ICE_BEAM,
            AbilityId::NONE,
            false,
            &defender,
            &mut ineffective_hit_rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(ineffective_hit_rng.draws(), 1);
}

#[test]
fn poison_tail_poisons_on_roll_nine_and_not_on_roll_ten() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let tail = dex.move_data(POISON_TAIL).unwrap();
    assert_eq!(tail.secondary_effect_chance, 10);
    assert_eq!(tail.power, 50);
    assert_eq!(tail.accuracy, 100);
    assert_eq!(tail.pp, 25);
    assert!(tail.flags.makes_contact());

    for (roll, expected) in [
        (9, SecondaryApplication::Poison),
        (10, SecondaryApplication::None),
        (109, SecondaryApplication::Poison),
        (110, SecondaryApplication::None),
    ] {
        let mut rng = SequenceRng::new([roll]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                POISON_TAIL,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(expected),
            "roll {roll}"
        );
        assert_eq!(rng.draws(), 1, "roll {roll}");
    }

    let mut ineffective_hit = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_TAIL,
            AbilityId::NONE,
            false,
            &defender,
            &mut ineffective_hit
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(ineffective_hit.draws(), 1);
}

#[test]
fn poison_tail_keeps_every_poison_guard_but_still_draws() {
    let dex = Dex::new();
    for species in [EKANS, MAGNEMITE, ZANGOOSE, WURMPLE] {
        let defender = mon(&dex, species);
        let mut rng = SequenceRng::new([9]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                POISON_TAIL,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(SecondaryApplication::None),
            "species {species}"
        );
        assert_eq!(rng.draws(), 1, "species {species}");
    }

    let mut statused = mon(&dex, ZIGZAGOON);
    statused.set_status1(Status1::Paralysed);
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_TAIL,
            AbilityId::NONE,
            true,
            &statused,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
    assert_eq!(statused.status1(), Status1::Paralysed);
}

#[test]
fn a_successful_struggle_fails_closed_without_drawing() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        spend_effect_chance_draw(&dex, STRUGGLE, AbilityId::NONE, true, &defender, &mut rng),
        Err(BattleError::UnportedSecondaryEffect(STRUGGLE))
    );
    assert_eq!(rng.draws(), 0);

    let mut ineffective_hit_rng = SequenceRng::new([0]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            STRUGGLE,
            AbilityId::NONE,
            false,
            &defender,
            &mut ineffective_hit_rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(ineffective_hit_rng.draws(), 1);
}

#[test]
fn take_down_and_submission_are_the_certain_recoil_trampoline() {
    let dex = Dex::new();
    for move_id in [TAKE_DOWN, SUBMISSION] {
        let data = dex.move_data(move_id).unwrap();
        assert_eq!(data.secondary_effect_chance, 0, "{move_id:?}");
        assert!(is_recoil_effect(data.effect), "{move_id:?}");
        let row = trampoline_for_effect(data.effect).unwrap();
        assert_eq!(row.move_effect, "MOVE_EFFECT_RECOIL_25");
        assert!(row.certain && row.affects_user);
    }
    assert!(!is_recoil_effect(MoveEffect::RECOIL_IF_MISS));
}

#[test]
fn double_edge_is_the_certain_one_third_recoil_trampoline() {
    let dex = Dex::new();
    for move_id in [DOUBLE_EDGE, VOLT_TACKLE] {
        let data = dex.move_data(move_id).unwrap();
        assert_eq!(data.secondary_effect_chance, 0, "{move_id:?}");
        assert!(is_recoil_effect(data.effect), "{move_id:?}");
        assert_eq!(
            recoil_fraction(data.effect),
            Some(RecoilFraction::Third),
            "{move_id:?}"
        );
        let row = trampoline_for_effect(data.effect).unwrap();
        assert_eq!(row.move_effect, "MOVE_EFFECT_RECOIL_33");
        assert!(row.certain && row.affects_user);
    }
    assert_eq!(
        recoil_fraction(MoveEffect::RECOIL),
        Some(RecoilFraction::Quarter)
    );
    assert_eq!(recoil_fraction(MoveEffect::RECOIL_IF_MISS), None);
    assert_eq!(RecoilFraction::Quarter.divisor(), 4);
    assert_eq!(RecoilFraction::Third.divisor(), 3);
}

#[test]
fn an_effective_recoil_hit_signals_recoil_without_drawing() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    for (move_id, fraction) in [
        (TAKE_DOWN, RecoilFraction::Quarter),
        (SUBMISSION, RecoilFraction::Quarter),
        (DOUBLE_EDGE, RecoilFraction::Third),
        (VOLT_TACKLE, RecoilFraction::Third),
    ] {
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, AbilityId::NONE, true, &defender, &mut rng),
            Ok(SecondaryApplication::Recoil { fraction }),
            "{move_id:?}"
        );
        assert_eq!(rng.draws(), 0, "{move_id:?}");
    }
}

#[test]
fn an_ineffective_recoil_hit_spends_one_discarded_draw_and_signals_nothing() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    for move_id in [TAKE_DOWN, SUBMISSION, DOUBLE_EDGE] {
        for roll in [0, 99, u16::MAX] {
            let mut rng = SequenceRng::new([roll]);
            assert_eq!(
                spend_effect_chance_draw(
                    &dex,
                    move_id,
                    AbilityId::NONE,
                    false,
                    &defender,
                    &mut rng
                ),
                Ok(SecondaryApplication::None),
                "{move_id:?} {roll}"
            );
            assert_eq!(rng.draws(), 1, "{move_id:?} {roll}");
        }
    }
}

#[test]
fn serene_grace_does_not_refuse_a_certain_recoil_move() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let defender = mon(&dex, ZIGZAGOON);
    for move_id in [TAKE_DOWN, SUBMISSION, DOUBLE_EDGE] {
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &defender),
            Ok(())
        );
    }
}

#[test]
fn effect_chance_uses_the_draw_modulo_one_hundred() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let mut successful_wrapped_roll_rng = SequenceRng::new([DRAW_WRAPPING_BELOW_ICE_BEAM_CHANCE]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            ICE_BEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut successful_wrapped_roll_rng,
        ),
        Err(BattleError::UnportedSecondaryEffect(ICE_BEAM))
    );
    let mut failed_wrapped_roll_rng = SequenceRng::new([DRAW_WRAPPING_ONTO_ICE_BEAM_CHANCE]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            ICE_BEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut failed_wrapped_roll_rng,
        ),
        Ok(SecondaryApplication::None)
    );
}

#[test]
fn an_unknown_move_is_rejected_without_drawing() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let unknown = MoveId(60_000);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        spend_effect_chance_draw(&dex, unknown, AbilityId::NONE, true, &defender, &mut rng),
        Err(BattleError::UnknownMove(unknown))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_certain_effect_draws_only_when_the_hit_has_no_effect() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);

    // A successful Fake Out hit applies its certain flinch without a draw.
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        spend_effect_chance_draw(&dex, FAKE_OUT, AbilityId::NONE, true, &defender, &mut rng),
        Ok(SecondaryApplication::CertainFlinch)
    );
    assert_eq!(rng.draws(), 0);

    // An ineffective hit falls through to the discarded chance draw.
    let mut rng = SequenceRng::new([9999]);
    assert_eq!(
        spend_effect_chance_draw(&dex, FAKE_OUT, AbilityId::NONE, false, &defender, &mut rng),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
    rng.assert_exhausted();

    // A certain effect this module has not ported still fails closed,
    // before any draw.
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            MoveId::RAPID_SPIN,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Err(BattleError::UnportedSecondaryEffect(MoveId::RAPID_SPIN))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn fake_out_flinches_through_every_defender_but_shield_dust_without_a_draw() {
    let dex = Dex::new();
    // Inner Focus is refused later, where the engine reports it.
    for (species, expected) in [
        (ZIGZAGOON, SecondaryApplication::CertainFlinch),
        (ZUBAT, SecondaryApplication::CertainFlinch),
        (WURMPLE, SecondaryApplication::None),
    ] {
        let defender = mon(&dex, species);
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            spend_effect_chance_draw(&dex, FAKE_OUT, AbilityId::NONE, true, &defender, &mut rng),
            Ok(expected),
            "species {species}"
        );
        assert_eq!(rng.draws(), 0, "species {species}");
    }
}

#[test]
fn fake_out_is_not_a_chance_flinch_wrapper_and_serene_grace_does_not_refuse_it() {
    let dex = Dex::new();
    assert!(is_fake_out_effect(dex.move_data(FAKE_OUT).unwrap().effect));
    assert!(!is_flinch_hit_effect(
        dex.move_data(FAKE_OUT).unwrap().effect
    ));
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [ZIGZAGOON, ZUBAT, WURMPLE] {
        let defender = mon(&dex, species);
        assert_eq!(
            ensure_admissible(&dex, FAKE_OUT, &attacker, &defender),
            Ok(()),
            "species {species}"
        );
    }
}

#[test]
fn poison_sting_applies_poison_on_a_successful_roll_against_an_eligible_target() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        dex.move_data(POISON_STING).unwrap().secondary_effect_chance,
        30
    );

    let mut succeeds = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut succeeds
        ),
        Ok(SecondaryApplication::Poison)
    );
    assert_eq!(succeeds.draws(), 1, "exactly one chance draw");

    let mut fails = SequenceRng::new([30]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut fails
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(fails.draws(), 1);
}

#[test]
fn an_ineffective_hit_never_poisons_regardless_of_the_roll() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            false,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(
        rng.draws(),
        1,
        "the draw still happens; only its result is discarded"
    );
}

#[test]
fn a_poison_type_defender_is_immune_but_still_consumes_the_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, EKANS);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn a_steel_type_defender_is_immune_but_still_consumes_the_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, MAGNEMITE);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn an_already_statused_defender_refuses_a_second_status_but_still_draws() {
    let dex = Dex::new();
    let mut defender = mon(&dex, ZIGZAGOON);
    defender.set_status1(Status1::Paralysed);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn an_immunity_ability_defender_blocks_poison_silently_but_still_draws() {
    let dex = Dex::new();
    let defender = mon(&dex, ZANGOOSE);
    assert_eq!(defender.ability(), AbilityId::IMMUNITY);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn a_shield_dust_defender_blocks_poison_silently_but_still_draws() {
    let dex = Dex::new();
    let defender = mon(&dex, WURMPLE);
    assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
    let mut rng = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn a_serene_grace_attacker_is_refused_before_any_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &defender),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
}

#[test]
fn a_serene_grace_attacker_is_admitted_once_poison_could_never_land_anyway() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    let immune_defender = mon(&dex, EKANS);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &immune_defender),
        Ok(()),
        "a Poison-type target can never be poisoned, so Serene Grace's doubled \
         threshold changes nothing observable"
    );
}

/// [`resolve_synchronize_poison_reflection`] models the move-end reflection
/// onto the original attacker, so there is nothing left for admission to
/// refuse, healthy attacker or not (`battle_util.c:2971-2986`).
#[test]
fn a_synchronize_defender_is_admitted_regardless_of_the_attackers_own_status() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, RALTS);
    assert_eq!(defender.ability(), AbilityId::SYNCHRONIZE);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &defender),
        Ok(())
    );

    let mut statused_attacker = mon(&dex, ZIGZAGOON);
    statused_attacker.set_status1(Status1::Poisoned);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &statused_attacker, &defender),
        Ok(()),
        "an attacker that already carries a primary status leaves the reflection \
         nothing to write"
    );
}

#[test]
fn resolve_synchronize_poison_reflection_applies_to_a_healthy_untyped_attacker() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    assert_eq!(
        resolve_synchronize_poison_reflection(&attacker),
        SynchronizePoisonReflectionOutcome::Applied
    );
}

#[test]
fn resolve_synchronize_poison_reflection_reports_an_existing_status_without_changing_it() {
    let dex = Dex::new();
    for status in [Status1::Paralysed, Status1::Poisoned] {
        let mut attacker = mon(&dex, ZIGZAGOON);
        attacker.set_status1(status);
        assert_eq!(
            resolve_synchronize_poison_reflection(&attacker),
            SynchronizePoisonReflectionOutcome::AlreadyStatused,
            "{status:?}"
        );
        assert_eq!(
            attacker.status1(),
            status,
            "resolve_synchronize_poison_reflection never mutates its argument"
        );
    }
}

/// Unlike the initial hit's own [`super::poison_can_land`] guard, the
/// reflection's `primary == TRUE` always takes the guarded prevention
/// branch: an Immunity attacker earns its own observable here
/// (`battle_script_commands.c:2300`-`:2319`).
#[test]
fn resolve_synchronize_poison_reflection_is_blocked_by_the_attackers_own_immunity() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZANGOOSE);
    assert_eq!(attacker.ability(), AbilityId::IMMUNITY);
    assert_eq!(
        resolve_synchronize_poison_reflection(&attacker),
        SynchronizePoisonReflectionOutcome::ImmunityProtected
    );
}

/// `battle_script_commands.c:2320`-`:2329`: a Poison- or Steel-typed
/// original attacker earns its own prevention observable during the
/// reflection, where the initial hit's guard refuses silently.
#[test]
fn resolve_synchronize_poison_reflection_is_blocked_by_the_attackers_own_poison_or_steel_typing() {
    let dex = Dex::new();
    for species in [EKANS, MAGNEMITE] {
        let attacker = mon(&dex, species);
        assert_eq!(
            resolve_synchronize_poison_reflection(&attacker),
            SynchronizePoisonReflectionOutcome::TypeProtected,
            "species {species}"
        );
    }
}

/// Shed Skin's end-turn cure draw lives in `Battle::residual_effects`
/// instead of here, so this pipeline never refuses a freshly-poisoned
/// holder (`battle_script_commands.c:2299-2340`).
#[test]
fn a_shed_skin_defender_is_admitted() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, DRATINI);
    assert_eq!(defender.ability(), AbilityId::SHED_SKIN);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &defender),
        Ok(())
    );
}

/// Upstream's `STATUS1_POISON` case does not guard Guts
/// (`battle_script_commands.c:2299-2340`).
#[test]
fn a_guts_defender_is_admitted() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, MACHOP);
    assert_eq!(defender.ability(), AbilityId::GUTS);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &defender),
        Ok(())
    );
}

/// Upstream's `STATUS1_POISON` case does not guard Marvel Scale
/// (`battle_script_commands.c:2299-2340`).
#[test]
fn a_marvel_scale_defender_is_admitted() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, MILOTIC);
    assert_eq!(defender.ability(), AbilityId::MARVEL_SCALE);
    assert_eq!(
        ensure_admissible(&dex, POISON_STING, &attacker, &defender),
        Ok(())
    );
}

#[test]
fn ensure_admissible_is_a_no_op_for_a_move_without_a_poison_secondary() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    let defender = mon(&dex, RALTS);
    assert_eq!(
        ensure_admissible(&dex, TACKLE, &attacker, &defender),
        Ok(())
    );
}

#[test]
fn poison_tail_admission_matches_poison_sting() {
    let dex = Dex::new();
    let serene_grace = mon(&dex, DUNSPARCE);
    let healthy = mon(&dex, ZIGZAGOON);
    let cases: [(&BattlePokemon, &BattlePokemon, Result<(), BattleError>); 6] = [
        (
            &serene_grace,
            &healthy,
            Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE,
            )),
        ),
        (&serene_grace, &mon(&dex, EKANS), Ok(())),
        (&healthy, &mon(&dex, RALTS), Ok(())),
        (&healthy, &mon(&dex, DRATINI), Ok(())),
        (&healthy, &mon(&dex, MACHOP), Ok(())),
        (&healthy, &mon(&dex, MILOTIC), Ok(())),
    ];
    for (attacker, defender, expected) in cases {
        for move_id in [POISON_STING, POISON_TAIL] {
            assert_eq!(
                ensure_admissible(&dex, move_id, attacker, defender),
                expected,
                "move {move_id:?}, defender {:?}",
                defender.ability()
            );
        }
    }
}

#[test]
fn ensure_admissible_propagates_an_unknown_move() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, ZIGZAGOON);
    let unknown = MoveId(60_000);
    assert_eq!(
        ensure_admissible(&dex, unknown, &attacker, &defender),
        Err(BattleError::UnknownMove(unknown))
    );
}

#[test]
fn only_effect_confuse_hit_is_the_modelled_confuse_trampoline() {
    let dex = Dex::new();
    assert!(is_confuse_hit_effect(EFFECT_CONFUSE_HIT));
    assert_eq!(dex.move_data(PSYBEAM).unwrap().effect, EFFECT_CONFUSE_HIT);
    assert!(!is_confuse_hit_effect(EFFECT_POISON_HIT));
}

#[test]
fn psybeam_applies_confuse_on_a_successful_roll_against_an_eligible_target() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(dex.move_data(PSYBEAM).unwrap().secondary_effect_chance, 10);

    let mut succeeds = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            PSYBEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut succeeds
        ),
        Ok(SecondaryApplication::Confuse)
    );
    assert_eq!(succeeds.draws(), 1, "exactly one chance draw");

    let mut fails = SequenceRng::new([10]);
    assert_eq!(
        spend_effect_chance_draw(&dex, PSYBEAM, AbilityId::NONE, true, &defender, &mut fails),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(fails.draws(), 1);
}

#[test]
fn an_ineffective_hit_never_confuses_regardless_of_the_roll() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(&dex, PSYBEAM, AbilityId::NONE, false, &defender, &mut rng),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(
        rng.draws(),
        1,
        "the draw still happens; only its result is discarded"
    );
}

#[test]
fn an_own_tempo_defender_blocks_confuse_silently_but_still_draws() {
    let dex = Dex::new();
    let defender = mon(&dex, SPINDA);
    assert_eq!(defender.ability(), AbilityId::OWN_TEMPO);
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(&dex, PSYBEAM, AbilityId::NONE, true, &defender, &mut rng),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn an_already_confused_defender_blocks_a_second_confusion_but_still_draws() {
    let dex = Dex::new();
    let mut defender = mon(&dex, ZIGZAGOON);
    defender.volatiles_mut().set_confusion(2);
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(&dex, PSYBEAM, AbilityId::NONE, true, &defender, &mut rng),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn a_shield_dust_defender_blocks_confuse_silently_but_still_draws() {
    let dex = Dex::new();
    let defender = mon(&dex, WURMPLE);
    assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(&dex, PSYBEAM, AbilityId::NONE, true, &defender, &mut rng),
        Ok(SecondaryApplication::None)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn poison_and_confuse_never_both_apply_from_one_call() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    let mut poison_roll = SequenceRng::new([29]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            POISON_STING,
            AbilityId::NONE,
            true,
            &defender,
            &mut poison_roll
        ),
        Ok(SecondaryApplication::Poison)
    );
    let mut confuse_roll = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            PSYBEAM,
            AbilityId::NONE,
            true,
            &defender,
            &mut confuse_roll
        ),
        Ok(SecondaryApplication::Confuse)
    );
}

#[test]
fn a_serene_grace_attacker_is_refused_for_a_confuse_hit_before_any_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        ensure_admissible(&dex, PSYBEAM, &attacker, &defender),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
}

#[test]
fn a_serene_grace_attacker_is_admitted_against_an_own_tempo_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    let defender = mon(&dex, SPINDA);
    assert_eq!(
        ensure_admissible(&dex, PSYBEAM, &attacker, &defender),
        Ok(()),
        "Own Tempo can never change mid-battle, so confusion can never land \
         regardless of the doubled threshold"
    );
}

/// [`ensure_admissible`] deliberately still refuses a Serene Grace attacker
/// against an *already confused* defender: unlike Own Tempo, that volatile
/// can clear before this move executes if the defender snaps out on its own
/// earlier action the same turn.
#[test]
fn a_serene_grace_attacker_is_still_refused_against_a_currently_confused_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    let mut defender = mon(&dex, ZIGZAGOON);
    defender.volatiles_mut().set_confusion(1);
    assert_eq!(
        ensure_admissible(&dex, PSYBEAM, &attacker, &defender),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
}

/// `MOVE_DYNAMIC_PUNCH`'s 100% chance is unchanged by Serene Grace's doubling
/// (`battle_script_commands.c:2912-2930`), so the screen admits it.
#[test]
fn a_serene_grace_attacker_is_admitted_for_a_guaranteed_confusion_move() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        dex.move_data(DYNAMIC_PUNCH)
            .unwrap()
            .secondary_effect_chance,
        100
    );
    assert_eq!(
        ensure_admissible(&dex, DYNAMIC_PUNCH, &attacker, &defender),
        Ok(())
    );
}

/// `SPECIES_TENTACOOL`: Clear Body in its first ability slot.
const TENTACOOL: u16 = 72;
const CONSTRICT: MoveId = MoveId::CONSTRICT;

#[test]
fn only_effect_speed_down_hit_is_the_modelled_speed_trampoline() {
    let dex = Dex::new();
    assert!(is_speed_down_hit_effect(
        dex.move_data(CONSTRICT).unwrap().effect
    ));
    assert!(!is_speed_down_hit_effect(
        dex.move_data(TACKLE).unwrap().effect
    ));
}

#[test]
fn constrict_reports_a_speed_drop_on_a_successful_roll_and_draws_once() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    for (roll, expected) in [
        (9, SecondaryApplication::SpeedDown),
        (10, SecondaryApplication::None),
    ] {
        let mut rng = SequenceRng::new([roll]);
        assert_eq!(
            spend_effect_chance_draw(&dex, CONSTRICT, AbilityId::NONE, true, &defender, &mut rng),
            Ok(expected),
            "roll {roll}"
        );
        assert_eq!(rng.draws(), 1);
    }
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(&dex, CONSTRICT, AbilityId::NONE, false, &defender, &mut rng),
        Ok(SecondaryApplication::None),
        "an ineffective hit never carries the secondary"
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn clear_body_and_shield_dust_stop_the_speed_drop_but_still_draw() {
    let dex = Dex::new();
    for species in [TENTACOOL, WURMPLE] {
        let defender = mon(&dex, species);
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, CONSTRICT, AbilityId::NONE, true, &defender, &mut rng),
            Ok(SecondaryApplication::None),
            "species {species}"
        );
        assert_eq!(rng.draws(), 1);
    }
}

#[test]
fn a_serene_grace_attacker_is_refused_for_a_speed_down_hit_only_where_it_could_land() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(
        ensure_admissible(&dex, CONSTRICT, &attacker, &mon(&dex, ZIGZAGOON)),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
    for species in [TENTACOOL, WURMPLE] {
        assert_eq!(
            ensure_admissible(&dex, CONSTRICT, &attacker, &mon(&dex, species)),
            Ok(()),
            "species {species}: the drop can never land, so the doubling is unobservable"
        );
    }
}

/// `SPECIES_ZUBAT`: Inner Focus in its only ability slot.
const ZUBAT: u16 = 41;
const FLINCH_MOVES: [MoveId; 3] = [MoveId::HEADBUTT, MoveId::BITE, MoveId::ASTONISH];

#[test]
fn only_the_two_non_minimized_flinch_wrappers_are_the_modelled_flinch_trampolines() {
    let dex = Dex::new();
    for move_id in FLINCH_MOVES {
        assert!(
            is_flinch_hit_effect(dex.move_data(move_id).unwrap().effect),
            "{move_id:?}"
        );
    }
    // Fake Out's certain flinch has its own path ([`is_fake_out_effect`]).
    for move_id in [FAKE_OUT, MoveId::TWISTER, TACKLE] {
        assert!(
            !is_flinch_hit_effect(dex.move_data(move_id).unwrap().effect),
            "{move_id:?}: shares MOVE_EFFECT_FLINCH or is not a flinch move"
        );
    }
}

#[test]
fn a_flinch_move_reports_a_flinch_on_residues_29_and_not_30_and_draws_once() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    for move_id in FLINCH_MOVES {
        for (roll, expected) in [
            (29, SecondaryApplication::Flinch),
            (30, SecondaryApplication::None),
            (129, SecondaryApplication::Flinch),
            (130, SecondaryApplication::None),
        ] {
            let mut rng = SequenceRng::new([roll]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, AbilityId::NONE, true, &defender, &mut rng),
                Ok(expected),
                "{move_id:?} roll {roll}"
            );
            assert_eq!(rng.draws(), 1);
        }
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, AbilityId::NONE, false, &defender, &mut rng),
            Ok(SecondaryApplication::None),
            "an ineffective hit never carries the secondary"
        );
        assert_eq!(rng.draws(), 1);
    }
}

#[test]
fn shield_dust_and_inner_focus_stop_the_flinch_but_still_draw() {
    let dex = Dex::new();
    for species in [WURMPLE, ZUBAT] {
        let defender = mon(&dex, species);
        assert!(
            matches!(
                defender.ability(),
                AbilityId::SHIELD_DUST | AbilityId::INNER_FOCUS
            ),
            "species {species}"
        );
        for move_id in FLINCH_MOVES {
            let mut rng = SequenceRng::new([0]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, AbilityId::NONE, true, &defender, &mut rng),
                Ok(SecondaryApplication::None),
                "species {species} {move_id:?}"
            );
            assert_eq!(rng.draws(), 1);
        }
    }
}

#[test]
fn a_serene_grace_attacker_is_refused_for_a_flinch_move_only_where_it_could_land() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    for move_id in FLINCH_MOVES {
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &mon(&dex, ZIGZAGOON)),
            Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "{move_id:?}"
        );
        for species in [WURMPLE, ZUBAT] {
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &mon(&dex, species)),
                Ok(()),
                "{move_id:?} vs species {species}: the flinch can never land"
            );
        }
        // A non-Serene-Grace attacker is always admitted.
        assert_eq!(
            ensure_admissible(&dex, move_id, &mon(&dex, ZIGZAGOON), &mon(&dex, ZIGZAGOON)),
            Ok(()),
            "{move_id:?}"
        );
    }
}

/// A Color Change holder takes Twineedle's Bug type on the first strike, before
/// the post-loop poison chance reads its typing, so a current Poison or Steel
/// typing is not a permanent guard against a Serene Grace user's unmodelled
/// chance doubling (`battle_script_commands.c:2912`-`:2915`).
#[test]
fn a_serene_grace_twineedle_is_refused_against_a_color_change_holder_with_a_poison_guard_typing() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for guard_type in [Type::Poison, Type::Steel] {
        let mut defender = mon(&dex, KECLEON);
        assert_eq!(defender.ability(), AbilityId::COLOR_CHANGE);
        defender.set_temporary_type(guard_type);
        assert_eq!(
            ensure_admissible(&dex, TWINEEDLE, &attacker, &defender),
            Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "{guard_type:?}"
        );
        // Poison Sting resolves its chance before any Color Change, so the
        // same typing still guards it.
        assert_eq!(
            ensure_admissible(&dex, POISON_STING, &attacker, &defender),
            Ok(()),
            "{guard_type:?}"
        );
    }
}
