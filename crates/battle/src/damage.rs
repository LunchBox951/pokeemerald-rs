//! Generation III single-hit damage arithmetic and random-roll ordering.

use assets::{Effectiveness, MoveId, Type, TypeChart};

use crate::stat_stage::StatStage;

/// Struggle, which bypasses STAB and type effectiveness.
pub const STRUGGLE: MoveId = MoveId::STRUGGLE;

/// A move's type-based damage category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveCategory {
    /// Uses Attack and Defense.
    Physical,
    /// Uses Special Attack and Special Defense.
    Special,
}

impl MoveCategory {
    /// Returns the Generation III category for `move_type`.
    ///
    /// [`Type`] rejects the non-combat Mystery type, which belongs to neither
    /// category upstream.
    #[must_use]
    pub const fn for_type(move_type: Type) -> Self {
        match move_type {
            Type::Normal
            | Type::Fighting
            | Type::Flying
            | Type::Poison
            | Type::Ground
            | Type::Rock
            | Type::Bug
            | Type::Ghost
            | Type::Steel => Self::Physical,
            Type::Fire
            | Type::Water
            | Type::Grass
            | Type::Electric
            | Type::Psychic
            | Type::Ice
            | Type::Dragon
            | Type::Dark => Self::Special,
        }
    }
}

/// Effective weather for damage calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Weather {
    /// No effective weather.
    #[default]
    None,
    /// Weakens Fire, boosts Water, and weakens Solar Beam.
    Rain,
    /// Boosts Fire and weakens Water.
    Sun,
    /// Weakens Solar Beam.
    Sandstorm,
    /// Weakens Solar Beam.
    Hail,
}

/// Inputs to [`base_damage`].
///
/// The attack and defense fields must match [`MoveCategory::for_type`] and
/// include modifiers that the caller resolves before base damage. Screen
/// flags use the single-battle halving rules.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DamageInput {
    /// The attacker's level.
    pub attacker_level: u8,
    /// The move's base or overridden power.
    pub power: u32,
    /// The move's effective type, which also selects its category.
    pub move_type: Type,
    /// Attack or Special Attack, matching the move category.
    pub attack_stat: u32,
    /// The stage for `attack_stat`.
    pub attack_stage: StatStage,
    /// Defense or Special Defense, matching the move category.
    pub defense_stat: u32,
    /// The stage for `defense_stat`.
    pub defense_stage: StatStage,
    /// Whether burn halves this physical attack.
    pub attacker_burned: bool,
    /// Whether Reflect halves this physical attack.
    pub reflect: bool,
    /// Whether Light Screen halves this special attack.
    pub light_screen: bool,
    /// Weather after callers resolve effect-negating abilities.
    pub weather: Weather,
    /// Whether the move is Solar Beam.
    pub is_solar_beam: bool,
    /// Whether a matching low-HP ability boosts power before core arithmetic.
    pub attacker_pinch_boost: bool,
    /// Whether a field sport on either active battler halves this move's
    /// power once, before the pinch ability's boost (`CalculateBaseDamage`,
    /// `src/pokemon.c:3215`-`:3226`): Mud Sport for Electric moves, Water
    /// Sport for Fire moves. Callers resolve it from the effective move type
    /// with [`crate::volatile::field_sport_halves_power`].
    pub type_power_halved: bool,
}

/// Stage-scaled divisor, clamped to one; upstream would divide by zero here
/// (`src/pokemon.c:3308-3313`).
fn nonzero_stage_adjusted_divisor(stat: u32, stage: StatStage) -> u128 {
    stage.apply_widened(stat).max(1)
}

/// Stage-scaled attack numerator, left unfloored like `APPLY_STAT_MOD`
/// (`src/pokemon.c:3100-3104`, `:3298-3315`).
fn stage_adjusted_attack(stat: u32, stage: StatStage) -> u128 {
    stage.apply_widened(stat)
}

fn apply_weather(damage: u128, move_type: Type, weather: Weather, is_solar_beam: bool) -> u128 {
    match weather {
        Weather::Rain => {
            let damage = match move_type {
                Type::Fire => damage / 2,
                Type::Water => 15 * damage / 10,
                _ => damage,
            };
            if is_solar_beam {
                damage / 2
            } else {
                damage
            }
        }
        Weather::Sun => match move_type {
            Type::Fire => 15 * damage / 10,
            Type::Water => damage / 2,
            _ => damage,
        },
        Weather::Sandstorm | Weather::Hail if is_solar_beam => damage / 2,
        Weather::None | Weather::Sandstorm | Weather::Hail => damage,
    }
}

/// Calculates level, power, stat, burn, screen, and weather damage.
///
/// STAB, type effectiveness, and the random roll are later stages; use
/// [`calculate_damage`] for the complete single-effectiveness pipeline.
/// A stage-adjusted zero defense is clamped to one before division; a
/// stage-adjusted zero attack stays zero, as in upstream.
///
/// The stage-scaled stat, power, and level chain widens through `u128`
/// end to end (see [`StatStage::apply_widened`]), since three `u32` factors
/// can exceed even a `u64` intermediate; only the final sum narrows back,
/// saturating to `u32::MAX` if the true result would not fit.
#[must_use]
pub fn base_damage(input: &DamageInput) -> u32 {
    base_damage_with_flash_fire(input, false)
}

/// [`base_damage`] with the attacker's Flash Fire latch.
///
/// A latched Fire move multiplies the post-weather damage by 15/10 before the
/// final `+2` (`CalculateBaseDamage`, `src/pokemon.c:3366-3371`). The
/// multiplier belongs inside this function rather than after it so the
/// truncation happens before the constant is added.
#[must_use]
pub(crate) fn base_damage_with_flash_fire(input: &DamageInput, flash_fire_latched: bool) -> u32 {
    let category = MoveCategory::for_type(input.move_type);
    let attack = stage_adjusted_attack(input.attack_stat, input.attack_stage);
    let defense = nonzero_stage_adjusted_divisor(input.defense_stat, input.defense_stage);

    let sport_power = if input.type_power_halved {
        u128::from(input.power) / 2
    } else {
        u128::from(input.power)
    };
    let effective_power = if input.attacker_pinch_boost {
        150 * sport_power / 100
    } else {
        sport_power
    };

    let level_multiplier = 2 * u128::from(input.attacker_level) / 5 + 2;
    let attack_power = attack * effective_power;
    let level_scaled_damage = attack_power * level_multiplier;
    let defense_scaled_damage = level_scaled_damage / defense;
    let mut damage = defense_scaled_damage / 50;

    match category {
        MoveCategory::Physical => {
            if input.attacker_burned {
                damage /= 2;
            }
            if input.reflect {
                damage /= 2;
            }
            damage = damage.max(1);
        }
        MoveCategory::Special => {
            if input.light_screen {
                damage /= 2;
            }
            damage = apply_weather(damage, input.move_type, input.weather, input.is_solar_beam);
        }
    }

    if flash_fire_latched && input.move_type == Type::Fire {
        damage = 15 * damage / 10;
    }

    u32::try_from(damage + 2).unwrap_or(u32::MAX)
}

/// Applies STAB with truncating integer arithmetic.
///
/// The scaling multiply widens through `u64` and saturates to `u32::MAX` if
/// the true result would not fit back.
#[must_use]
pub fn apply_stab(damage: u32, has_stab: bool) -> u32 {
    if has_stab {
        u32::try_from(u64::from(damage) * 15 / 10).unwrap_or(u32::MAX)
    } else {
        damage
    }
}

/// Returns whether `mv` receives same-type attack bonus.
///
/// [`STRUGGLE`] never receives STAB. Callers must also bypass type
/// effectiveness for Struggle.
#[must_use]
pub fn has_stab(attacker_types: [Type; 2], mv: MoveId, move_type: Type) -> bool {
    if mv == STRUGGLE {
        return false;
    }
    attacker_types[0] == move_type || attacker_types[1] == move_type
}

/// Applies one type-effectiveness multiplier, flooring nonzero hits to one.
///
/// The scaling multiply widens through `u64` and saturates to `u32::MAX` if
/// the true result would not fit back.
#[must_use]
pub fn apply_type_effectiveness(damage: u32, effectiveness: Effectiveness) -> u32 {
    let multiplier_x10 = u32::from(effectiveness.multiplier_x10());
    let scaled_damage =
        u32::try_from(u64::from(damage) * u64::from(multiplier_x10) / 10).unwrap_or(u32::MAX);
    if scaled_damage == 0 && multiplier_x10 != 0 {
        1
    } else {
        scaled_damage
    }
}

/// Random draws consumed by battle mechanics.
pub trait BattleRng {
    /// Draws the next 16-bit value.
    fn next_u16(&mut self) -> u16;

    /// Draws a 32-bit value, consuming its low half before its high half.
    ///
    /// This order matches `Random32` in `pokeemerald/include/random.h`.
    fn next_u32(&mut self) -> u32 {
        let low_half = u32::from(self.next_u16());
        let high_half = u32::from(self.next_u16());
        low_half | (high_half << 16)
    }
}

/// Applies the uniformly distributed 85–100% damage roll.
///
/// The draw precedes the zero-damage guard, so immune hits still consume one
/// value (`pokeemerald/src/battle_script_commands.c:1639`). `percent` is
/// always `85..=100`, so the quotient after dividing the `u64`-widened
/// product by 100 can never exceed `u32::MAX`, even though the product
/// itself can.
///
/// # Panics
///
/// Never in practice: `percent <= 100` guarantees the widened roll narrows
/// back into `u32`.
#[must_use]
pub fn apply_damage_roll(damage: u32, rng: &mut impl BattleRng) -> u32 {
    let roll_reduction = u32::from(rng.next_u16()) % 16;
    let percent = 100 - roll_reduction;
    if damage == 0 {
        return 0;
    }
    let scaled = u64::from(damage) * u64::from(percent) / 100;
    u32::try_from(scaled)
        .expect("percent <= 100 keeps the scaled roll within u32")
        .max(1)
}

/// Applies dual-type effectiveness in [`TypeChart`] table order.
///
/// Repeated type slots apply once. Distinct slots each apply, including the
/// intermediate truncation and floor. Any matching immunity remains terminal,
/// as required by `Cmd_typecalc` in
/// `pokeemerald/src/battle_script_commands.c:1386`.
///
/// This form reads the full chart. Use
/// [`apply_dual_type_effectiveness_for`] for a battler that Foresight may
/// have identified.
#[must_use]
pub fn apply_dual_type_effectiveness(
    damage: u32,
    move_type: Type,
    defender_types: [Type; 2],
) -> u32 {
    apply_dual_type_effectiveness_for(damage, move_type, defender_types, false)
}

/// The chart rows `Cmd_typecalc` walks: the full table, or the prefix that
/// stops before the Normal and Fighting Ghost immunities once the defender
/// carries Foresight (`TYPE_FORESIGHT` sentinel, `src/battle_main.c:445`-`:448`;
/// `src/battle_script_commands.c:1388`-`:1393`).
fn chart_rows(foresight: bool) -> &'static [(Type, Type, Effectiveness)] {
    if foresight {
        TypeChart::rows_with_foresight()
    } else {
        TypeChart::rows()
    }
}

/// [`apply_dual_type_effectiveness`] over the chart a defender with or
/// without Foresight (`foresight`) is matched against.
#[must_use]
pub fn apply_dual_type_effectiveness_for(
    damage: u32,
    move_type: Type,
    defender_types: [Type; 2],
    foresight: bool,
) -> u32 {
    let second_type_is_distinct = defender_types[1] != defender_types[0];
    let mut damage = damage;
    let mut has_immunity = false;
    for &(attacking_type, defending_type, effectiveness) in chart_rows(foresight) {
        if attacking_type != move_type {
            continue;
        }
        let matches_first_type = defending_type == defender_types[0];
        let matches_second_type = second_type_is_distinct && defending_type == defender_types[1];
        if !matches_first_type && !matches_second_type {
            continue;
        }
        has_immunity |= effectiveness == Effectiveness::NoEffect;
        damage = apply_type_effectiveness(damage, effectiveness);
    }
    if has_immunity {
        0
    } else {
        damage
    }
}

/// Classifies dual-type effectiveness into the three-way bucket
/// `ModulateDmgByType` tracks via `MOVE_RESULT_SUPER_EFFECTIVE` and
/// `MOVE_RESULT_NOT_VERY_EFFECTIVE` (`pokeemerald/src/battle_script_commands.c:1321-1351`).
///
/// Each non-neutral row toggles the running bucket rather than multiplying a
/// scaled value: a super-effective row cancels an existing not-very-effective
/// bucket back to [`Effectiveness::Normal`] instead of compounding past it,
/// and the reverse cancellation holds too. A [`Effectiveness::NoEffect`] row
/// is terminal regardless of order, matching [`apply_dual_type_effectiveness`]'s
/// immunity handling. This is what Wonder Guard's admission check
/// (`battle_script_commands.c:1409-1411`) reads instead of
/// [`apply_dual_type_effectiveness`]'s floored running damage, since integer
/// flooring can hide whether the bucket is truly [`Effectiveness::SuperEffective`].
///
/// This form reads the full chart. Use [`aggregate_type_effectiveness_for`]
/// for a battler that Foresight may have identified.
#[must_use]
pub fn aggregate_type_effectiveness(move_type: Type, defender_types: [Type; 2]) -> Effectiveness {
    aggregate_type_effectiveness_for(move_type, defender_types, false)
}

/// [`aggregate_type_effectiveness`] over the chart a defender with or without
/// Foresight (`foresight`) is matched against.
#[must_use]
pub fn aggregate_type_effectiveness_for(
    move_type: Type,
    defender_types: [Type; 2],
    foresight: bool,
) -> Effectiveness {
    let second_type_is_distinct = defender_types[1] != defender_types[0];
    let mut bucket = Effectiveness::Normal;
    for &(attacking_type, defending_type, rule) in chart_rows(foresight) {
        if attacking_type != move_type {
            continue;
        }
        let matches_first_type = defending_type == defender_types[0];
        let matches_second_type = second_type_is_distinct && defending_type == defender_types[1];
        if !matches_first_type && !matches_second_type {
            continue;
        }
        bucket = match (bucket, rule) {
            (Effectiveness::NoEffect, _) | (_, Effectiveness::NoEffect) => Effectiveness::NoEffect,
            (_, Effectiveness::Normal) => bucket,
            (Effectiveness::SuperEffective, Effectiveness::NotVeryEffective)
            | (Effectiveness::NotVeryEffective, Effectiveness::SuperEffective) => {
                Effectiveness::Normal
            }
            (
                Effectiveness::Normal | Effectiveness::NotVeryEffective,
                Effectiveness::NotVeryEffective,
            ) => Effectiveness::NotVeryEffective,
            (
                Effectiveness::Normal | Effectiveness::SuperEffective,
                Effectiveness::SuperEffective,
            ) => Effectiveness::SuperEffective,
        };
    }
    bucket
}

/// Calculates one hit in base, STAB, single-effectiveness, and roll order.
///
/// Use [`apply_dual_type_effectiveness`] instead of the single-effectiveness
/// stage when the defender has two distinct types.
#[must_use]
pub fn calculate_damage(
    input: &DamageInput,
    attacker_has_stab: bool,
    single_type_effectiveness: Effectiveness,
    rng: &mut impl BattleRng,
) -> u32 {
    let damage = base_damage(input);
    let damage = apply_stab(damage, attacker_has_stab);
    let damage = apply_type_effectiveness(damage, single_type_effectiveness);
    apply_damage_roll(damage, rng)
}

#[cfg(test)]
mod tests {
    use super::{
        aggregate_type_effectiveness, apply_damage_roll, apply_dual_type_effectiveness, apply_stab,
        apply_type_effectiveness, base_damage, calculate_damage, has_stab, BattleRng, DamageInput,
        MoveCategory, Weather, STRUGGLE,
    };
    use crate::script_rng::SequenceRng;
    use crate::stat_stage::StatStage;
    use assets::{Effectiveness, MoveId, Type};

    const TACKLE: MoveId = MoveId::TACKLE;

    /// Foresight selects the chart prefix before the sentinel
    /// (`src/battle_main.c:445`-`:448`), which drops exactly the Normal and
    /// Fighting rows against Ghost.
    #[test]
    fn foresight_changes_only_the_normal_and_fighting_ghost_immunities() {
        for attacking in Type::ALL {
            for defending in Type::ALL {
                let plain = aggregate_type_effectiveness(attacking, [defending, defending]);
                let identified = super::aggregate_type_effectiveness_for(
                    attacking,
                    [defending, defending],
                    true,
                );
                let bypassed =
                    defending == Type::Ghost && matches!(attacking, Type::Normal | Type::Fighting);
                if bypassed {
                    assert_eq!(plain, Effectiveness::NoEffect);
                    assert_eq!(identified, Effectiveness::Normal);
                } else {
                    assert_eq!(identified, plain, "{attacking:?} into {defending:?}");
                }
            }
        }
    }

    #[test]
    fn foresight_keeps_the_other_defender_slot_and_the_other_immunities() {
        let with = |damage, attacking, defenders| {
            super::apply_dual_type_effectiveness_for(damage, attacking, defenders, true)
        };
        assert_eq!(with(100, Type::Normal, [Type::Ghost, Type::Rock]), 50);
        assert_eq!(with(100, Type::Normal, [Type::Rock, Type::Ghost]), 50);
        assert_eq!(with(100, Type::Fighting, [Type::Ghost, Type::Rock]), 200);
        assert_eq!(with(100, Type::Fighting, [Type::Ghost, Type::Poison]), 50);
        assert_eq!(with(100, Type::Normal, [Type::Ghost, Type::Ghost]), 100);
        assert_eq!(with(100, Type::Ghost, [Type::Normal, Type::Normal]), 0);
        assert_eq!(with(100, Type::Psychic, [Type::Dark, Type::Dark]), 0);
        assert_eq!(with(100, Type::Ground, [Type::Flying, Type::Flying]), 0);
        assert_eq!(with(100, Type::Electric, [Type::Ground, Type::Flying]), 0);
        assert_eq!(
            apply_dual_type_effectiveness(100, Type::Normal, [Type::Ghost, Type::Rock]),
            0
        );
    }

    struct FixedRng(u16);
    impl BattleRng for FixedRng {
        fn next_u16(&mut self) -> u16 {
            self.0
        }
    }

    struct CountingRng {
        value: u16,
        draws: u32,
    }
    impl CountingRng {
        fn new(value: u16) -> Self {
            Self { value, draws: 0 }
        }
    }
    impl BattleRng for CountingRng {
        fn next_u16(&mut self) -> u16 {
            self.draws += 1;
            self.value
        }
    }

    #[test]
    fn next_u32_default_method_composes_low_then_high_half() {
        let mut rng = SequenceRng::new([0x1234, 0xABCD]);
        assert_eq!(rng.next_u32(), 0xABCD_1234);
    }

    fn neutral_input(
        move_type: Type,
        attack: u32,
        defense: u32,
        power: u32,
        level: u8,
    ) -> DamageInput {
        DamageInput {
            attacker_level: level,
            power,
            move_type,
            attack_stat: attack,
            attack_stage: StatStage::NEUTRAL,
            defense_stat: defense,
            defense_stage: StatStage::NEUTRAL,
            attacker_burned: false,
            reflect: false,
            light_screen: false,
            weather: Weather::None,
            is_solar_beam: false,
            attacker_pinch_boost: false,
            type_power_halved: false,
        }
    }

    /// `src/pokemon.c:3100-3104`, `:3298-3315`: `3 * 10 / 40 == 0` stays zero.
    #[test]
    fn a_stage_adjusted_special_attack_of_zero_stays_zero() {
        let mut input = neutral_input(Type::Ice, 3, 2, 70, 5);
        input.attack_stage = StatStage::MIN;
        assert_eq!(base_damage(&input), 2);
    }

    /// Physical moves floor only the final damage (`src/pokemon.c:3279-3281`).
    #[test]
    fn a_stage_adjusted_physical_attack_of_zero_reaches_the_post_formula_floor() {
        let mut input = neutral_input(Type::Normal, 3, 2, 70, 5);
        input.attack_stage = StatStage::MIN;
        assert_eq!(base_damage(&input), 3);
    }

    /// A zero stage-adjusted defense is clamped to one instead of dividing by zero.
    #[test]
    fn a_stage_adjusted_defense_of_zero_is_clamped_to_one_for_the_divisor() {
        let mut input = neutral_input(Type::Ice, 3, 2, 70, 5);
        input.defense_stage = StatStage::MIN;
        assert_eq!(base_damage(&input), 18);
    }

    #[test]
    fn the_pinch_boost_scales_the_power_before_the_formula_reads_it() {
        let boosted = |power| {
            let mut input = neutral_input(Type::Grass, 20, 20, power, 10);
            input.attacker_pinch_boost = true;
            base_damage(&input)
        };
        let plain = |power| base_damage(&neutral_input(Type::Grass, 20, 20, power, 10));

        assert_eq!(plain(20), 4);
        assert_eq!(boosted(20), 5);
        assert_eq!(plain(35), 6);
        assert_eq!(boosted(35), 8);
        assert_eq!(150 * 35 / 100, 52, "the truncation is on the power");
    }

    #[test]
    fn move_category_matches_is_type_physical_and_special_macros() {
        for t in [
            Type::Normal,
            Type::Fighting,
            Type::Flying,
            Type::Poison,
            Type::Ground,
            Type::Rock,
            Type::Bug,
            Type::Ghost,
            Type::Steel,
        ] {
            assert_eq!(MoveCategory::for_type(t), MoveCategory::Physical, "{t:?}");
        }
        for t in [
            Type::Fire,
            Type::Water,
            Type::Grass,
            Type::Electric,
            Type::Psychic,
            Type::Ice,
            Type::Dragon,
            Type::Dark,
        ] {
            assert_eq!(MoveCategory::for_type(t), MoveCategory::Special, "{t:?}");
        }
    }

    #[test]
    fn base_damage_matches_a_hand_computed_physical_case() {
        let input = neutral_input(Type::Normal, 50, 50, 40, 50);
        assert_eq!(base_damage(&input), 19);
    }

    #[test]
    fn base_damage_applies_burn_before_the_floor_and_the_plus_two() {
        let mut input = neutral_input(Type::Normal, 50, 50, 40, 50);
        input.attacker_burned = true;
        assert_eq!(base_damage(&input), 10);
    }

    #[test]
    fn base_damage_reflect_halves_physical_damage() {
        let mut input = neutral_input(Type::Normal, 50, 50, 40, 50);
        input.reflect = true;
        assert_eq!(base_damage(&input), 10);
    }

    #[test]
    fn base_damage_light_screen_halves_special_damage() {
        let mut input = neutral_input(Type::Water, 50, 50, 40, 50);
        input.light_screen = true;
        assert_eq!(base_damage(&input), 10);
    }

    #[test]
    fn base_damage_floors_a_zero_result_to_one_for_physical_moves_only() {
        let physical = neutral_input(Type::Normal, 1, 100_000, 1, 1);
        assert_eq!(base_damage(&physical), 3);

        let special = neutral_input(Type::Water, 1, 100_000, 1, 1);
        assert_eq!(base_damage(&special), 2);
    }

    #[test]
    fn base_damage_stat_stages_shift_attack_and_defense_independently() {
        let mut boosted = neutral_input(Type::Normal, 50, 50, 40, 50);
        boosted.attack_stage = StatStage::new(2).unwrap();
        assert_eq!(base_damage(&boosted), 37);

        let mut lowered_defense = neutral_input(Type::Normal, 50, 50, 40, 50);
        lowered_defense.defense_stage = StatStage::new(-2).unwrap();
        assert_eq!(base_damage(&lowered_defense), 37);
    }

    #[test]
    fn weather_rain_weakens_fire_and_boosts_water() {
        let mut fire = neutral_input(Type::Fire, 50, 50, 40, 50);
        fire.weather = Weather::Rain;
        assert_eq!(base_damage(&fire), 10);

        let mut water = neutral_input(Type::Water, 50, 50, 40, 50);
        water.weather = Weather::Rain;
        assert_eq!(base_damage(&water), 27);
    }

    #[test]
    fn weather_sun_boosts_fire_and_weakens_water() {
        let mut fire = neutral_input(Type::Fire, 50, 50, 40, 50);
        fire.weather = Weather::Sun;
        assert_eq!(base_damage(&fire), 27);

        let mut water = neutral_input(Type::Water, 50, 50, 40, 50);
        water.weather = Weather::Sun;
        assert_eq!(base_damage(&water), 10);
    }

    #[test]
    fn base_damage_keeps_a_representable_result_past_a_u32_overflowing_intermediate() {
        // attack * effective_power (4_000_000_000) fits u32, but the further
        // `* level_multiplier` (168_000_000_000) does not.
        let input = neutral_input(Type::Normal, 1_000_000, 1_000_000, 4_000, 100);
        assert_eq!(base_damage(&input), 3_362);
    }

    #[test]
    fn base_damage_keeps_a_representable_result_past_a_stage_adjusted_overflow() {
        // The neutral-stage adjustment itself (500_000_000 * 10) overflows
        // u32 before StatStage::apply's own widening narrows it back.
        let input = neutral_input(Type::Normal, 500_000_000, 1, 1, 1);
        assert_eq!(base_damage(&input), 20_000_002);
    }

    #[test]
    fn base_damage_keeps_a_representable_result_past_a_u64_overflowing_product() {
        // attack * effective_power * level_multiplier (33_600_000_000_000_000_000)
        // exceeds even u64::MAX, so the chain needs a u128 intermediate.
        let input = neutral_input(Type::Normal, 400_000_000, 400_000_000, 2_000_000_000, 100);
        assert_eq!(base_damage(&input), 1_680_000_002);
    }

    #[test]
    fn base_damage_keeps_a_representable_result_past_a_stage_ratio_overflowing_the_stat() {
        // The +6 stage quadruples the attack stat to 16_000_000_000, which does
        // not fit a u32 even though the base damage it produces (640_000_002)
        // does.
        let mut input = neutral_input(Type::Normal, 4_000_000_000, 1, 1, 1);
        input.attack_stage = StatStage::MAX;
        assert_eq!(base_damage(&input), 640_000_002);
    }

    #[test]
    fn base_damage_saturates_at_u32_max() {
        // attack * power * level_multiplier / 50 + 2 is exactly u32::MAX here.
        let exact = neutral_input(Type::Normal, 2_556_528_151, 1, 2, 100);
        assert_eq!(base_damage(&exact), u32::MAX);

        // One unit of product further, the true result is u32::MAX + 1.
        let past = neutral_input(Type::Normal, 1_704_352_101, 1, 3, 100);
        assert_eq!(base_damage(&past), u32::MAX);

        let far_past = neutral_input(Type::Normal, u32::MAX, 1, u32::MAX, 100);
        assert_eq!(base_damage(&far_past), u32::MAX);
    }

    #[test]
    fn weather_other_than_sun_weakens_solar_beam() {
        for weather in [Weather::Rain, Weather::Sandstorm, Weather::Hail] {
            let mut input = neutral_input(Type::Grass, 50, 50, 40, 50);
            input.weather = weather;
            input.is_solar_beam = true;
            assert_eq!(base_damage(&input), 10, "{weather:?}");
        }

        let mut sunny = neutral_input(Type::Grass, 50, 50, 40, 50);
        sunny.weather = Weather::Sun;
        sunny.is_solar_beam = true;
        assert_eq!(base_damage(&sunny), 19);
    }

    #[test]
    fn has_stab_checks_both_type_slots() {
        assert!(has_stab([Type::Fire, Type::Flying], TACKLE, Type::Fire));
        assert!(has_stab([Type::Fire, Type::Flying], TACKLE, Type::Flying));
        assert!(!has_stab([Type::Fire, Type::Flying], TACKLE, Type::Water));
        assert!(has_stab([Type::Water, Type::Water], TACKLE, Type::Water));
    }

    #[test]
    fn has_stab_never_applies_to_struggle() {
        assert!(!has_stab(
            [Type::Normal, Type::Normal],
            STRUGGLE,
            Type::Normal
        ));
        assert!(has_stab([Type::Normal, Type::Normal], TACKLE, Type::Normal));
    }

    #[test]
    fn apply_stab_multiplies_by_fifteen_over_ten() {
        assert_eq!(apply_stab(100, true), 150);
        assert_eq!(apply_stab(100, false), 100);
        assert_eq!(apply_stab(19, true), 28);
    }

    #[test]
    fn apply_stab_keeps_a_representable_result_past_a_u32_overflowing_product() {
        // 300_000_000 * 15 exceeds u32::MAX before the divide.
        assert_eq!(apply_stab(300_000_000, true), 450_000_000);
    }

    #[test]
    fn apply_stab_saturates_at_u32_max() {
        assert_eq!(apply_stab(2_863_311_529, true), 4_294_967_293);
        assert_eq!(apply_stab(2_863_311_530, true), u32::MAX);
        assert_eq!(apply_stab(u32::MAX, true), u32::MAX);
    }

    #[test]
    fn apply_type_effectiveness_scales_and_floors_super_and_not_very_effective() {
        assert_eq!(apply_type_effectiveness(28, Effectiveness::Normal), 28);
        assert_eq!(
            apply_type_effectiveness(28, Effectiveness::SuperEffective),
            56
        );
        assert_eq!(
            apply_type_effectiveness(28, Effectiveness::NotVeryEffective),
            14
        );
        assert_eq!(apply_type_effectiveness(0, Effectiveness::NoEffect), 0);
        assert_eq!(
            apply_type_effectiveness(1, Effectiveness::NotVeryEffective),
            1
        );
        assert_eq!(apply_type_effectiveness(100, Effectiveness::NoEffect), 0);
    }

    #[test]
    fn apply_type_effectiveness_keeps_a_representable_result_past_a_u32_overflowing_product() {
        // 300_000_000 * 20 exceeds u32::MAX before the divide.
        assert_eq!(
            apply_type_effectiveness(300_000_000, Effectiveness::SuperEffective),
            600_000_000
        );
    }

    #[test]
    fn apply_type_effectiveness_saturates_at_u32_max() {
        assert_eq!(
            apply_type_effectiveness(2_147_483_647, Effectiveness::SuperEffective),
            4_294_967_294
        );
        assert_eq!(
            apply_type_effectiveness(u32::MAX, Effectiveness::SuperEffective),
            u32::MAX
        );
        assert_eq!(
            apply_type_effectiveness(u32::MAX, Effectiveness::Normal),
            u32::MAX
        );
    }

    #[test]
    fn dual_type_immunity_is_terminal() {
        assert_eq!(
            apply_dual_type_effectiveness(56, Type::Electric, [Type::Ground, Type::Flying]),
            0
        );
        assert_eq!(
            apply_dual_type_effectiveness(56, Type::Electric, [Type::Flying, Type::Ground]),
            0
        );
    }

    #[test]
    fn dual_type_distinct_slots_stack_and_keep_the_intermediate_floor() {
        assert_eq!(
            apply_dual_type_effectiveness(10, Type::Fighting, [Type::Rock, Type::Steel]),
            40
        );
        assert_eq!(
            apply_dual_type_effectiveness(3, Type::Electric, [Type::Grass, Type::Dragon]),
            1
        );
    }

    #[test]
    fn dual_type_applies_in_table_order_not_slot_order() {
        assert_eq!(
            apply_dual_type_effectiveness(7, Type::Grass, [Type::Rock, Type::Grass]),
            6
        );
        assert_eq!(
            apply_dual_type_effectiveness(7, Type::Grass, [Type::Grass, Type::Rock]),
            6
        );
    }

    #[test]
    fn dual_type_repeated_slot_applies_only_once() {
        assert_eq!(
            apply_dual_type_effectiveness(10, Type::Water, [Type::Fire, Type::Fire]),
            20
        );
    }

    #[test]
    fn apply_damage_roll_covers_the_full_eighty_five_to_one_hundred_percent_range() {
        assert_eq!(apply_damage_roll(56, &mut FixedRng(0)), 56);
        assert_eq!(apply_damage_roll(56, &mut FixedRng(16)), 56);
        assert_eq!(apply_damage_roll(56, &mut FixedRng(15)), 47);
        assert_eq!(apply_damage_roll(0, &mut FixedRng(0)), 0);
    }

    #[test]
    fn apply_damage_roll_floors_a_nonzero_damage_to_one() {
        assert_eq!(apply_damage_roll(1, &mut FixedRng(15)), 1);
    }

    #[test]
    fn apply_damage_roll_keeps_a_representable_result_past_a_u32_overflowing_product() {
        // 60_000_000 * 100 and * 85 both exceed u32::MAX before the divide.
        assert_eq!(apply_damage_roll(60_000_000, &mut FixedRng(0)), 60_000_000);
        assert_eq!(apply_damage_roll(60_000_000, &mut FixedRng(15)), 51_000_000);
    }

    #[test]
    fn apply_damage_roll_draws_the_rng_even_for_zero_damage() {
        let mut rng = CountingRng::new(0);
        assert_eq!(apply_damage_roll(0, &mut rng), 0);
        assert_eq!(rng.draws, 1, "zero-damage roll must still draw once");

        let mut rng = CountingRng::new(0);
        assert_eq!(apply_damage_roll(56, &mut rng), 56);
        assert_eq!(rng.draws, 1);
    }

    #[test]
    fn calculate_damage_chains_every_step_in_upstream_order() {
        let input = neutral_input(Type::Fire, 50, 50, 40, 50);
        let base = base_damage(&input);
        assert_eq!(base, 19);
        let with_stab = apply_stab(base, true);
        assert_eq!(with_stab, 28);
        let super_effective = apply_type_effectiveness(with_stab, Effectiveness::SuperEffective);
        assert_eq!(super_effective, 56);
        let worst_roll = apply_damage_roll(super_effective, &mut FixedRng(15));
        assert_eq!(worst_roll, 47);

        let calculated = calculate_damage(
            &input,
            true,
            Effectiveness::SuperEffective,
            &mut FixedRng(15),
        );
        assert_eq!(calculated, worst_roll);

        let best_roll = calculate_damage(
            &input,
            true,
            Effectiveness::SuperEffective,
            &mut FixedRng(0),
        );
        assert_eq!(best_roll, 56);
    }

    #[test]
    fn calculate_damage_no_effect_stays_zero_through_the_whole_pipeline() {
        let input = neutral_input(Type::Electric, 50, 50, 40, 50);
        let got = calculate_damage(&input, false, Effectiveness::NoEffect, &mut FixedRng(0));
        assert_eq!(got, 0);
    }

    #[test]
    fn aggregate_effectiveness_matches_a_single_applicable_row() {
        assert_eq!(
            aggregate_type_effectiveness(Type::Water, [Type::Fire, Type::Fire]),
            Effectiveness::SuperEffective
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Normal, [Type::Rock, Type::Rock]),
            Effectiveness::NotVeryEffective
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Normal, [Type::Grass, Type::Grass]),
            Effectiveness::Normal
        );
    }

    #[test]
    fn aggregate_effectiveness_is_terminal_on_immunity_regardless_of_order() {
        assert_eq!(
            aggregate_type_effectiveness(Type::Electric, [Type::Ground, Type::Flying]),
            Effectiveness::NoEffect
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Electric, [Type::Flying, Type::Ground]),
            Effectiveness::NoEffect
        );
        // Ghost is super effective against Psychic but has no effect on
        // Normal; the immunity must win regardless of which type slot is
        // checked first.
        assert_eq!(
            aggregate_type_effectiveness(Type::Ghost, [Type::Normal, Type::Psychic]),
            Effectiveness::NoEffect
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Ghost, [Type::Psychic, Type::Normal]),
            Effectiveness::NoEffect
        );
    }

    #[test]
    fn aggregate_effectiveness_cancels_a_resist_and_a_boost_to_normal() {
        // Fire is not very effective against Rock but super effective
        // against Grass; upstream's flag toggling cancels the pair back to
        // neutral rather than compounding to a true 1x multiplier.
        assert_eq!(
            aggregate_type_effectiveness(Type::Fire, [Type::Rock, Type::Grass]),
            Effectiveness::Normal
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Fire, [Type::Grass, Type::Rock]),
            Effectiveness::Normal
        );
    }

    #[test]
    fn aggregate_effectiveness_diverges_from_comparing_floored_damage() {
        // Water is not-very-effective against Water and super effective
        // against Ground, applied in that table order
        // (`TypeChart::rows`). At a starting damage of one,
        // `apply_dual_type_effectiveness`'s one-hp floor rescue
        // (`apply_type_effectiveness`'s `scaled_damage == 0` branch) turns
        // the not-very-effective step into a no-op, so the super-effective
        // step afterward leaves the floored damage *higher* than where it
        // started -- a naive "did the floored damage rise" comparison would
        // misclassify this matchup as super effective. The flag-toggle
        // bucket does not: a not-very-effective row followed by a
        // super-effective row cancels back to `Normal`, exactly like
        // upstream's `ModulateDmgByType` (`battle_script_commands.c:1334-1351`),
        // so Wonder Guard still blocks it.
        let floored = apply_dual_type_effectiveness(1, Type::Water, [Type::Water, Type::Ground]);
        assert_eq!(
            floored, 2,
            "fixture sanity: the floor rescue must inflate the floored \
             damage above its one-hp start"
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Water, [Type::Water, Type::Ground]),
            Effectiveness::Normal,
            "the true bucket cancels back to neutral despite the floored \
             damage rising, so this matchup must still block Wonder Guard"
        );
    }

    #[test]
    fn aggregate_effectiveness_two_supers_stay_a_single_super_bucket() {
        // Fighting is super effective against both Rock and Steel; the
        // bucket stays `SuperEffective` rather than compounding further,
        // matching upstream's single flag bit.
        assert_eq!(
            aggregate_type_effectiveness(Type::Fighting, [Type::Rock, Type::Steel]),
            Effectiveness::SuperEffective
        );
    }

    #[test]
    fn aggregate_effectiveness_two_resists_stay_a_single_weak_bucket() {
        assert_eq!(
            aggregate_type_effectiveness(Type::Electric, [Type::Grass, Type::Dragon]),
            Effectiveness::NotVeryEffective
        );
    }

    #[test]
    fn aggregate_effectiveness_matches_shedinjas_matchups() {
        // Shedinja (Bug/Ghost): Water Gun is neutral, Dragon Rage's Dragon
        // typing has no chart row against either type (also neutral), Sonic
        // Boom's Normal typing is immune to Ghost, and Faint Attack's Dark
        // typing is super effective against Ghost and neutral against Bug.
        let shedinja = [Type::Bug, Type::Ghost];
        assert_eq!(
            aggregate_type_effectiveness(Type::Water, shedinja),
            Effectiveness::Normal
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Dragon, shedinja),
            Effectiveness::Normal
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Normal, shedinja),
            Effectiveness::NoEffect
        );
        assert_eq!(
            aggregate_type_effectiveness(Type::Dark, shedinja),
            Effectiveness::SuperEffective
        );
    }
}
