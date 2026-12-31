//! Secondary-effect chance handling after damaging moves.
//!
//! Emerald checks a certain effect before drawing. Every other path draws
//! before checking whether the move prepared an effect or the hit had an
//! effect (`pokeemerald/src/battle_script_commands.c:2908-2939`). Plain and
//! ineffective hits therefore consume a discarded draw, while a certain
//! effect on a successful hit consumes none.
//!
//! Take Down and Submission share Struggle's recoil script, which prepares a
//! certain user-side effect (`pokeemerald/data/battle_scripts_1.s:897-898`).
//! Double-Edge prepares the same kind of effect with a third of the damage
//! (`data/battle_scripts_1.s:2567-2569`). An effective hit returns
//! [`SecondaryApplication::Recoil`], carrying the [`RecoilFraction`], without a
//! draw; the caller applies it. Struggle stays the explicit move exception:
//! [`resolve_hit`](crate::hit::resolve_hit) never reaches this module for it,
//! and a direct call still fails closed after consuming exactly the draw
//! Emerald consumes.
//!
//! [`EFFECT_POISON_HIT`] and [`MoveEffect::POISON_TAIL`]
//! (`battle_script_commands.c:2299-2340`),
//! [`EFFECT_CONFUSE_HIT`] (the `status2` `MOVE_EFFECT_CONFUSION` case,
//! `:2528-2544`), [`EFFECT_SPEED_DOWN_HIT`] (the `MOVE_EFFECT_SPD_MINUS_1`
//! case, `:2666-2683`), [`EFFECT_ACCURACY_DOWN_HIT`] (its
//! `MOVE_EFFECT_ACC_MINUS_1` sibling) and [`EFFECT_THAW_HIT`] (the
//! `STATUS1_BURN` case, `:2341-2379`), [`EFFECT_ATTACK_DOWN_HIT`] (its
//! `MOVE_EFFECT_ATK_MINUS_1` sibling), [`EFFECT_SPECIAL_ATTACK_DOWN_HIT`]
//! (its `MOVE_EFFECT_SP_ATK_MINUS_1` sibling), [`EFFECT_DEFENSE_DOWN_HIT`]
//! (its `MOVE_EFFECT_DEF_MINUS_1` sibling), [`EFFECT_SPECIAL_DEFENSE_DOWN_HIT`]
//! (its `MOVE_EFFECT_SP_DEF_MINUS_1` sibling), [`EFFECT_DEFENSE_UP_HIT`] (the
//! user-side `MOVE_EFFECT_DEF_PLUS_1 | MOVE_EFFECT_AFFECTS_USER` case,
//! `:2644-2664`), [`EFFECT_ALL_STATS_UP_HIT`] (its `MOVE_EFFECT_ALL_STATS_UP`
//! sibling, `:2814-2817`), [`EFFECT_PARALYZE_HIT`] (the `STATUS1_PARALYSIS`
//! case, `:2395-2426`) and the two flinch wrappers are the ported
//! trampolines, as is [`MoveEffect::SNORE`]'s flinch, which only its own
//! pipeline reaches (`BattleScript_EffectSnore`,
//! `data/battle_scripts_1.s:1257`-`:1273`).

use assets::{AbilityId, Effectiveness, MoveEffect, MoveId, Type};

use crate::damage::{aggregate_type_effectiveness_for, BattleRng, STRUGGLE};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::leech_seed::is_leech_seed_effect;
use crate::pokemon::BattlePokemon;
use crate::stat_change::{ChangedStat, StatChangeDirection, StatChangeEffect, StatChangeMagnitude};

/// Move effect shared by Poison Sting, Smog, Sludge, and Sludge Bomb.
pub const EFFECT_POISON_HIT: MoveEffect = MoveEffect::POISON_HIT;
/// Move effect shared by Thunder Punch, Body Slam, Thunder Shock, Thunderbolt,
/// Lick, Zap Cannon, Spark and Dragon Breath: a chance to paralyse the target.
pub const EFFECT_PARALYZE_HIT: MoveEffect = MoveEffect::PARALYZE_HIT;
/// Move effect shared by Constrict, Bubble, Bubble Beam, Icy Wind and Mud Shot.
pub const EFFECT_SPEED_DOWN_HIT: MoveEffect = MoveEffect::SPEED_DOWN_HIT;
/// Move effect of Aurora Beam.
pub const EFFECT_ATTACK_DOWN_HIT: MoveEffect = MoveEffect::ATTACK_DOWN_HIT;
/// Move effect of Mist Ball.
pub const EFFECT_SPECIAL_ATTACK_DOWN_HIT: MoveEffect = MoveEffect::SPECIAL_ATTACK_DOWN_HIT;
/// Move effect shared by Acid, Iron Tail, Rock Smash and Crush Claw.
pub const EFFECT_DEFENSE_DOWN_HIT: MoveEffect = MoveEffect::DEFENSE_DOWN_HIT;
/// Move effect shared by Psychic, Crunch, Shadow Ball and Luster Purge.
pub const EFFECT_SPECIAL_DEFENSE_DOWN_HIT: MoveEffect = MoveEffect::SPECIAL_DEFENSE_DOWN_HIT;
/// Move effect of Steel Wing: a chance to raise the *user's* Defense.
pub const EFFECT_DEFENSE_UP_HIT: MoveEffect = MoveEffect::DEFENSE_UP_HIT;
/// Move effect shared by Ancient Power and Silver Wind: a chance to raise five
/// of the *user's* stats.
pub const EFFECT_ALL_STATS_UP_HIT: MoveEffect = MoveEffect::ALL_STATS_UP_HIT;
/// Move effect shared by Mud-Slap and Octazooka.
pub const EFFECT_ACCURACY_DOWN_HIT: MoveEffect = MoveEffect::ACCURACY_DOWN_HIT;
/// Move effect shared by Confusion and Psybeam.
pub const EFFECT_CONFUSE_HIT: MoveEffect = MoveEffect::CONFUSE_HIT;
/// Move effect shared by Flame Wheel and Sacred Fire: a burn secondary, plus
/// the user's thaw at `CANCELER_THAW`. `EFFECT_BURN_HIT` prepares the same
/// byte but stays unported with the rest of the trampolines.
pub const EFFECT_THAW_HIT: MoveEffect = MoveEffect::THAW_HIT;

/// Metadata for a damaging move-effect script that prepares one
/// `setmoveeffect` and then enters `BattleScript_EffectHit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Trampoline {
    /// The damaging move effect that uses the trampoline.
    pub effect: MoveEffect,
    /// The symbolic `MOVE_EFFECT_*` value prepared by the script.
    pub move_effect: &'static str,
    /// Whether a successful hit skips the chance draw.
    pub certain: bool,
    /// Whether the effect applies to the move user instead of its target.
    pub affects_user: bool,
}

const fn chance_on_target(effect: MoveEffect, move_effect: &'static str) -> Trampoline {
    Trampoline {
        effect,
        move_effect,
        certain: false,
        affects_user: false,
    }
}

const fn chance_on_user(effect: MoveEffect, move_effect: &'static str) -> Trampoline {
    Trampoline {
        effect,
        move_effect,
        certain: false,
        affects_user: true,
    }
}

const fn certain_on_target(effect: MoveEffect, move_effect: &'static str) -> Trampoline {
    Trampoline {
        effect,
        move_effect,
        certain: true,
        affects_user: false,
    }
}

const fn certain_on_user(effect: MoveEffect, move_effect: &'static str) -> Trampoline {
    Trampoline {
        effect,
        move_effect,
        certain: true,
        affects_user: true,
    }
}

/// The complete sorted set of damaging move effects with a [`Trampoline`]
/// script suffix.
pub const SECONDARY_TRAMPOLINES: [Trampoline; 33] = [
    chance_on_target(EFFECT_POISON_HIT, "MOVE_EFFECT_POISON"),
    chance_on_target(MoveEffect::BURN_HIT, "MOVE_EFFECT_BURN"),
    chance_on_target(MoveEffect::FREEZE_HIT, "MOVE_EFFECT_FREEZE"),
    chance_on_target(EFFECT_PARALYZE_HIT, "MOVE_EFFECT_PARALYSIS"),
    chance_on_target(MoveEffect::FLINCH_HIT, "MOVE_EFFECT_FLINCH"),
    chance_on_target(MoveEffect::PAY_DAY, "MOVE_EFFECT_PAYDAY"),
    chance_on_target(MoveEffect::TRI_ATTACK, "MOVE_EFFECT_TRI_ATTACK"),
    chance_on_target(MoveEffect::TRAP, "MOVE_EFFECT_WRAP"),
    certain_on_user(MoveEffect::RECOIL, "MOVE_EFFECT_RECOIL_25"),
    chance_on_target(EFFECT_ATTACK_DOWN_HIT, "MOVE_EFFECT_ATK_MINUS_1"),
    chance_on_target(EFFECT_DEFENSE_DOWN_HIT, "MOVE_EFFECT_DEF_MINUS_1"),
    chance_on_target(EFFECT_SPEED_DOWN_HIT, "MOVE_EFFECT_SPD_MINUS_1"),
    chance_on_target(EFFECT_SPECIAL_ATTACK_DOWN_HIT, "MOVE_EFFECT_SP_ATK_MINUS_1"),
    chance_on_target(
        EFFECT_SPECIAL_DEFENSE_DOWN_HIT,
        "MOVE_EFFECT_SP_DEF_MINUS_1",
    ),
    chance_on_target(EFFECT_ACCURACY_DOWN_HIT, "MOVE_EFFECT_ACC_MINUS_1"),
    chance_on_target(EFFECT_CONFUSE_HIT, "MOVE_EFFECT_CONFUSION"),
    chance_on_target(MoveEffect::SNORE, "MOVE_EFFECT_FLINCH"),
    chance_on_target(MoveEffect::THIEF, "MOVE_EFFECT_STEAL_ITEM"),
    chance_on_target(MoveEffect::THAW_HIT, "MOVE_EFFECT_BURN"),
    certain_on_user(MoveEffect::RAPID_SPIN, "MOVE_EFFECT_RAPIDSPIN"),
    chance_on_user(MoveEffect::DEFENSE_UP_HIT, "MOVE_EFFECT_DEF_PLUS_1"),
    chance_on_user(MoveEffect::ATTACK_UP_HIT, "MOVE_EFFECT_ATK_PLUS_1"),
    chance_on_user(EFFECT_ALL_STATS_UP_HIT, "MOVE_EFFECT_ALL_STATS_UP"),
    chance_on_target(MoveEffect::TWISTER, "MOVE_EFFECT_FLINCH"),
    chance_on_target(MoveEffect::FLINCH_MINIMIZE_HIT, "MOVE_EFFECT_FLINCH"),
    certain_on_target(MoveEffect::FAKE_OUT, "MOVE_EFFECT_FLINCH"),
    certain_on_user(MoveEffect::SUPERPOWER, "MOVE_EFFECT_ATK_DEF_DOWN"),
    chance_on_target(MoveEffect::KNOCK_OFF, "MOVE_EFFECT_KNOCK_OFF"),
    certain_on_user(MoveEffect::DOUBLE_EDGE, "MOVE_EFFECT_RECOIL_33"),
    chance_on_target(MoveEffect::BLAZE_KICK, "MOVE_EFFECT_BURN"),
    chance_on_target(MoveEffect::POISON_FANG, "MOVE_EFFECT_TOXIC"),
    certain_on_user(MoveEffect::OVERHEAT, "MOVE_EFFECT_SP_ATK_TWO_DOWN"),
    chance_on_target(MoveEffect::POISON_TAIL, "MOVE_EFFECT_POISON"),
];

/// Returns `effect`'s secondary-effect trampoline metadata.
#[must_use]
pub fn trampoline_for_effect(effect: MoveEffect) -> Option<&'static Trampoline> {
    SECONDARY_TRAMPOLINES.iter().find(|t| t.effect == effect)
}

/// Returns whether `effect`'s script has a modeled [`Trampoline`] suffix.
#[must_use]
pub fn is_secondary_effect(effect: MoveEffect) -> bool {
    trampoline_for_effect(effect).is_some()
}

/// Returns whether `effect` is [`EFFECT_POISON_HIT`] or
/// [`MoveEffect::POISON_TAIL`], the [`SECONDARY_TRAMPOLINES`] entries
/// [`spend_effect_chance_draw`] resolves as `MOVE_EFFECT_POISON`.
///
/// Both use `BattleScript_EffectPoisonHit`
/// (`data/battle_scripts_1.s:23`, `:230`, `:319-321`). Poison Tail keeps its own
/// effect, which `crate::critical` reads for its extra critical stage.
#[must_use]
pub fn is_poison_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_POISON_HIT || effect == MoveEffect::POISON_TAIL
}

/// Returns whether `effect` resolves its secondary as a chance to inflict
/// `MOVE_EFFECT_POISON`: [`is_poison_hit_effect`] or Twineedle.
///
/// Twineedle is not a [`SECONDARY_TRAMPOLINES`] entry: its script prepares the
/// poison with `setbyte sMULTIHIT_EFFECT` and runs the multi-hit loop instead
/// of `BattleScript_EffectHit` (`data/battle_scripts_1.s:1075`-`:1083`), so
/// [`crate::hit::ensure_resolvable`] keeps rejecting it.
fn resolves_as_chance_poison(effect: MoveEffect) -> bool {
    is_poison_hit_effect(effect) || effect == MoveEffect::TWINEEDLE
}

/// Returns whether `effect` is [`EFFECT_PARALYZE_HIT`], the
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves as
/// `MOVE_EFFECT_PARALYSIS`.
///
/// Its script prepares the effect and enters the ordinary damage script
/// (`data/battle_scripts_1.s:370`-`:372`). Serene Grace doubles its chance
/// (`battle_script_commands.c:2912`-`:2915`).
#[must_use]
pub fn is_paralyze_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_PARALYZE_HIT
}

/// The share of the HP a target lost that a recoil move returns to its user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoilFraction {
    /// A quarter: `MOVE_EFFECT_RECOIL_25` for Take Down, Submission and
    /// Struggle (`battle_script_commands.c:2636`-`:2642`).
    Quarter,
    /// A third: `MOVE_EFFECT_RECOIL_33` for Double-Edge
    /// (`battle_script_commands.c:2843`-`:2850`).
    Third,
}

impl RecoilFraction {
    /// The integer divisor applied to the HP the target lost.
    #[must_use]
    pub const fn divisor(self) -> u32 {
        match self {
            Self::Quarter => 4,
            Self::Third => 3,
        }
    }
}

/// Returns the recoil fraction of `effect`, or `None` when `effect` is
/// neither `EFFECT_RECOIL` (a quarter, shared by Take Down, Submission and
/// Struggle) nor `EFFECT_DOUBLE_EDGE` (a third); both are
/// [`SECONDARY_TRAMPOLINES`] entries.
#[must_use]
pub fn recoil_fraction(effect: MoveEffect) -> Option<RecoilFraction> {
    if effect == MoveEffect::RECOIL {
        Some(RecoilFraction::Quarter)
    } else if effect == MoveEffect::DOUBLE_EDGE {
        Some(RecoilFraction::Third)
    } else {
        None
    }
}

/// Returns whether `effect` is `EFFECT_RECOIL` or `EFFECT_DOUBLE_EDGE`, the
/// [`SECONDARY_TRAMPOLINES`] recoil entries.
#[must_use]
pub fn is_recoil_effect(effect: MoveEffect) -> bool {
    recoil_fraction(effect).is_some()
}

/// Returns whether `effect` is [`EFFECT_CONFUSE_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_confuse_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_CONFUSE_HIT
}

/// One [`SECONDARY_TRAMPOLINES`] entry whose secondary lowers one stage of a
/// single target stat (`MOVE_EFFECT_*_MINUS_1`,
/// `battle_script_commands.c:2665-2684`).
///
/// A further stat is one more row here, one more [`SecondaryApplication`]
/// variant, and the variant's name in `Battle::apply_hit_secondary_effect`'s
/// stat-drop arm.
struct StatDropHit {
    effect: MoveEffect,
    stat: ChangedStat,
    application: SecondaryApplication,
}

const STAT_DROP_HITS: [StatDropHit; 6] = [
    StatDropHit {
        effect: EFFECT_ATTACK_DOWN_HIT,
        stat: ChangedStat::Attack,
        application: SecondaryApplication::AttackDown,
    },
    StatDropHit {
        effect: EFFECT_DEFENSE_DOWN_HIT,
        stat: ChangedStat::Defense,
        application: SecondaryApplication::DefenseDown,
    },
    StatDropHit {
        effect: EFFECT_SPEED_DOWN_HIT,
        stat: ChangedStat::Speed,
        application: SecondaryApplication::SpeedDown,
    },
    StatDropHit {
        effect: EFFECT_SPECIAL_ATTACK_DOWN_HIT,
        stat: ChangedStat::SpAttack,
        application: SecondaryApplication::SpecialAttackDown,
    },
    StatDropHit {
        effect: EFFECT_SPECIAL_DEFENSE_DOWN_HIT,
        stat: ChangedStat::SpDefense,
        application: SecondaryApplication::SpecialDefenseDown,
    },
    StatDropHit {
        effect: EFFECT_ACCURACY_DOWN_HIT,
        stat: ChangedStat::Accuracy,
        application: SecondaryApplication::AccuracyDown,
    },
];

fn stat_drop_hit(effect: MoveEffect) -> Option<&'static StatDropHit> {
    STAT_DROP_HITS.iter().find(|row| row.effect == effect)
}

/// One [`SECONDARY_TRAMPOLINES`] entry whose secondary raises a stat of the
/// *user* (`MOVE_EFFECT_AFFECTS_USER | MOVE_EFFECT_*_PLUS_1`,
/// `battle_script_commands.c:2240-2251,2644-2664`).
///
/// Kept apart from the target-side [`STAT_DROP_HITS`], whose defender guards
/// sit in `ChangeStatBuffs`'s decrease branch (`:6987-7037`). Every row must
/// raise: the applier reports `BattleEvent::StatRose`.
pub(crate) struct UserStatHit {
    pub(crate) effect: MoveEffect,
    pub(crate) change: StatChangeEffect,
}

pub(crate) const USER_STAT_HITS: [UserStatHit; 1] = [UserStatHit {
    effect: EFFECT_DEFENSE_UP_HIT,
    change: StatChangeEffect {
        stat: ChangedStat::Defense,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Raise,
    },
}];

/// `MOVE_EFFECT_SP_ATK_TWO_DOWN | MOVE_EFFECT_AFFECTS_USER | MOVE_EFFECT_CERTAIN`
/// (`data/battle_scripts_1.s:2648-2650,3698-3707`).
pub(crate) const OVERHEAT_DROP: StatChangeEffect = StatChangeEffect {
    stat: ChangedStat::SpAttack,
    magnitude: StatChangeMagnitude::Two,
    direction: StatChangeDirection::Lower,
};

/// `MOVE_EFFECT_ATK_DEF_DOWN | MOVE_EFFECT_AFFECTS_USER | MOVE_EFFECT_CERTAIN`
/// (`data/battle_scripts_1.s:2388-2390,3624-3641`): one stage off the user's
/// Attack, then one off its Defense, in that order.
pub(crate) const SUPERPOWER_DROPS: [StatChangeEffect; 2] = [
    StatChangeEffect {
        stat: ChangedStat::Attack,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Lower,
    },
    StatChangeEffect {
        stat: ChangedStat::Defense,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Lower,
    },
];

fn user_stat_hit(effect: MoveEffect) -> Option<&'static UserStatHit> {
    USER_STAT_HITS.iter().find(|row| row.effect == effect)
}

/// Returns whether `effect` is [`EFFECT_DEFENSE_UP_HIT`], the
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves as a
/// raise of the user's Defense.
#[must_use]
pub fn is_defense_up_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_DEFENSE_UP_HIT
}

/// Returns whether `effect` is [`EFFECT_ALL_STATS_UP_HIT`], the
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves as
/// [`SecondaryApplication::UserAllStatsUp`].
#[must_use]
pub fn is_all_stats_up_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_ALL_STATS_UP_HIT
}

/// The stats [`SecondaryApplication::UserAllStatsUp`] raises, in the order
/// `BattleScript_AllStatsUp` raises them (`data/battle_scripts_1.s:3461-3484`).
/// Accuracy and Evasion are not among them.
pub(crate) const ALL_STATS_UP_ORDER: [ChangedStat; 5] = [
    ChangedStat::Attack,
    ChangedStat::Defense,
    ChangedStat::Speed,
    ChangedStat::SpAttack,
    ChangedStat::SpDefense,
];

/// Returns whether `effect` is [`MoveEffect::OVERHEAT`], the certain
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves as a
/// two-stage Special Attack drop of the user.
#[must_use]
pub fn is_overheat_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::OVERHEAT
}

/// Returns whether `effect` is [`MoveEffect::SUPERPOWER`], the certain
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves as an
/// ordered one-stage Attack then Defense drop of the user.
#[must_use]
pub fn is_superpower_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::SUPERPOWER
}

/// Returns whether `effect` is [`EFFECT_ATTACK_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_attack_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_ATTACK_DOWN_HIT
}

/// Returns whether `effect` is [`EFFECT_SPECIAL_ATTACK_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_special_attack_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_SPECIAL_ATTACK_DOWN_HIT
}

/// Returns whether `effect` is [`EFFECT_DEFENSE_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_defense_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_DEFENSE_DOWN_HIT
}

/// Returns whether `effect` is [`EFFECT_SPECIAL_DEFENSE_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_special_defense_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_SPECIAL_DEFENSE_DOWN_HIT
}

/// Returns whether `effect` is [`EFFECT_SPEED_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_speed_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_SPEED_DOWN_HIT
}

/// Returns whether `effect` is [`MoveEffect::FLINCH_HIT`] or
/// [`MoveEffect::FLINCH_MINIMIZE_HIT`], the two [`SECONDARY_TRAMPOLINES`]
/// entries [`spend_effect_chance_draw`] resolves as `MOVE_EFFECT_FLINCH`.
///
/// Dispatch is by effect ID, never by the trampoline's symbolic
/// `"MOVE_EFFECT_FLINCH"` string: [`MoveEffect::FAKE_OUT`] (certain, see
/// [`is_fake_out_effect`]) and [`MoveEffect::TWISTER`] (airborne rule, still
/// unported) share it. [`MoveEffect::FLINCH_MINIMIZE_HIT`] is modelled only for
/// its non-Minimized path, since no Minimized volatile exists
/// (`BattleScript_EffectStomp`, `data/battle_scripts_1.s:1898`-`:1901`).
#[must_use]
pub fn is_flinch_hit_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::FLINCH_HIT || effect == MoveEffect::FLINCH_MINIMIZE_HIT
}

/// Whether the secondary step resolves `effect` as the chance flinch: the two
/// ordinary wrappers plus Snore, whose script prepares the same flinch only
/// after its own sleep check, so ordinary-hit admission must not accept it.
fn resolves_as_chance_flinch(effect: MoveEffect) -> bool {
    is_flinch_hit_effect(effect) || effect == MoveEffect::SNORE
}

/// Returns whether `effect` is [`MoveEffect::FAKE_OUT`], the certain flinch
/// [`spend_effect_chance_draw`] resolves without a draw. It is dispatched by
/// effect ID like [`is_flinch_hit_effect`] and kept out of that chance set:
/// its Inner Focus refusal is reported, not silent.
#[must_use]
pub fn is_fake_out_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::FAKE_OUT
}

/// `MOVE_EFFECT_FLINCH`'s silent ability guards on a secondary landing: Shield
/// Dust blocks any chance-based effect whose byte is at most nine
/// (`battle_script_commands.c:2253`-`:2255`), and Inner Focus refuses the
/// flinch itself; with neither `primary` nor `certain` it says nothing
/// (`:2547`-`:2559`). Safeguard's guard stops at byte seven, so it never
/// applies.
#[must_use]
fn flinch_can_land(defender: &BattlePokemon) -> bool {
    !matches!(
        defender.ability(),
        AbilityId::SHIELD_DUST | AbilityId::INNER_FOCUS
    )
}

/// Returns whether `effect` is [`EFFECT_ACCURACY_DOWN_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
#[must_use]
pub fn is_accuracy_down_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_ACCURACY_DOWN_HIT
}

/// Returns whether `effect` is [`EFFECT_THAW_HIT`], a
/// [`SECONDARY_TRAMPOLINES`] entry [`spend_effect_chance_draw`] resolves.
/// `EFFECT_BURN_HIT` and Blaze Kick share its symbolic `MOVE_EFFECT_BURN`
/// byte but stay unported.
#[must_use]
pub fn is_thaw_hit_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_THAW_HIT
}

/// `SetMoveEffect`'s silent `STATUS1_BURN` guards on a secondary landing: a
/// Fire-type or Water Veil defender, or one already carrying a primary status,
/// is left unchanged (`battle_script_commands.c:2361-2379`), and Shield Dust
/// blocks any chance-based effect the same way (`:2253-2255`). Water Veil's
/// prevention message needs `primary` or `MOVE_EFFECT_CERTAIN`, which a chance
/// roll below 100 never sets (`:2342-2359`).
#[must_use]
fn burn_can_land(defender: &BattlePokemon) -> bool {
    defender.status1().is_healthy() && burn_could_ever_land(defender)
}

/// [`burn_can_land`] without the primary-status guard, for the screen in
/// [`ensure_admissible`]: a defender can clear its status on its own earlier
/// action the same turn ([`status_may_clear`]), so the status read at that
/// checkpoint cannot rule a burn out.
#[must_use]
fn burn_could_ever_land(defender: &BattlePokemon) -> bool {
    !defender.types().contains(&Type::Fire)
        && defender.ability() != AbilityId::WATER_VEIL
        && defender.ability() != AbilityId::SHIELD_DUST
}

/// Whether a defender's current primary status, read at an admission
/// checkpoint, can clear on the defender's own action before the attacker's
/// move executes: a sleeper can wake and a frozen defender thaw, and any other
/// primary status is cured by a Refresh-effect move it knows
/// (`battle_script_commands.c:9119-9133`). Move order is not decided at the
/// checkpoint, so a slower defender's Refresh counts too.
fn defender_status_may_clear(dex: &Dex, defender: &BattlePokemon) -> bool {
    let status = defender.status1();
    status.is_asleep()
        || status.is_frozen()
        || defender.moves().iter().any(|slot| {
            dex.move_data(slot.move_id)
                .is_ok_and(|mv| mv.effect == MoveEffect::REFRESH)
        })
}

/// Whether the defender's primary status, as read at an admission checkpoint,
/// can still clear before the attacker's move executes: sleep and freeze end
/// on the defender's own action, and a defender that knows Refresh cures every
/// other status there (`Cmd_cureifburnedparalyzedorpoisoned`,
/// `battle_script_commands.c:9119`-`:9133`). Its PP is not read because an
/// admission checkpoint cannot rule out a later use.
fn status_may_clear(defender: &BattlePokemon) -> bool {
    let status = defender.status1();
    status.is_healthy()
        || status.is_asleep()
        || status.is_frozen()
        || defender
            .moves()
            .iter()
            .any(|slot| slot.move_id == MoveId::REFRESH)
}

/// A `MOVE_EFFECT_*_MINUS_1` secondary's silent guards on a landing: Clear Body
/// and White Smoke refuse any stat drop that is not `certain`, and Shield Dust
/// refuses it when `ChangeStatBuffs` runs with `flags == 0`, which is how
/// `SetMoveEffect` calls it (`battle_script_commands.c:6987-7007,7035-7037`).
/// Keen Eye additionally refuses an Accuracy drop and Hyper Cutter an Attack
/// drop, each only for its own stat (`:7009-7033`). Every guard leaves the
/// defender unchanged with no message, unlike the `STAT_CHANGE_ALLOW_PTR` path
/// a stat-lowering move takes.
#[must_use]
fn stat_drop_can_land(stat: ChangedStat, defender: &BattlePokemon) -> bool {
    let ability = defender.ability();
    // `None` is "no own-stat guard"; `AbilityId::NONE` is a real value a
    // defender can hold (`ABILITY_NONE`) and must never match it.
    let own_stat_guard = match stat {
        ChangedStat::Accuracy => Some(AbilityId::KEEN_EYE),
        ChangedStat::Attack => Some(AbilityId::HYPER_CUTTER),
        _ => None,
    };
    own_stat_guard != Some(ability)
        && !matches!(
            ability,
            AbilityId::CLEAR_BODY | AbilityId::WHITE_SMOKE | AbilityId::SHIELD_DUST
        )
}

/// `SetMoveEffect`'s silent `STATUS1_POISON` guards
/// (`battle_script_commands.c:2330-2337`), plus Shield Dust's silent block
/// of a plain move's chance-based effect (`:2253-2255`), and Wonder Guard's
/// `MOVE_RESULT_MISSED` foreclosing the hit -- and so the secondary it would
/// have carried -- before `SetMoveEffect` ever runs
/// (`battle_script_commands.c:1409-1418`).
#[must_use]
fn poison_can_land(move_type: Type, defender: &BattlePokemon) -> bool {
    defender.status1().is_healthy() && poison_can_land_ignoring_status(move_type, defender)
}

/// [`poison_can_land`] without the primary-status guard, for the screen in
/// [`ensure_admissible`]: that screen runs at construction and at each
/// turn's start, before move order is decided, and a sleeping defender can
/// wake on its own earlier action the same turn
/// ([`crate::status1::tick_sleep`], including Early Bird's two-turn
/// decrement) before this attacker's move executes, and a frozen defender can
/// thaw on its own canceller draw ([`crate::status1::draw_freeze_canceller`])
/// the same way. A burned, paralysed or poisoned defender that knows a
/// Refresh-effect move can cure itself on its own earlier action
/// (`Cmd_cureifburnedparalyzedorpoisoned`, `battle_script_commands.c:9119-9133`),
/// so [`defender_status_may_clear`] skips its status too.
#[must_use]
fn poison_can_land_ignoring_status(move_type: Type, defender: &BattlePokemon) -> bool {
    let types = defender.types();
    let is_poison_or_steel_type = types.contains(&Type::Poison) || types.contains(&Type::Steel);
    let wonder_guard_blocks = defender.ability() == AbilityId::WONDER_GUARD
        && aggregate_type_effectiveness_for(move_type, types, defender.volatiles().foresight)
            != Effectiveness::SuperEffective;
    !is_poison_or_steel_type
        && !wonder_guard_blocks
        && defender.ability() != AbilityId::IMMUNITY
        && defender.ability() != AbilityId::SHIELD_DUST
}

/// Whether Poison Point's `MOVE_EFFECT_AFFECTS_USER | MOVE_EFFECT_POISON` can
/// poison `attacker`.
///
/// The ability re-enters `SetMoveEffect` through `seteffectsecondary` with
/// `primary == FALSE` and no certain flag, so the Immunity and Poison-/Steel-type
/// prevention branches stay silent and fall through to the plain guards: a
/// Poison or Steel type, an existing primary status, or Immunity leave the
/// attacker unchanged (`battle_util.c:2806`-`:2818`,
/// `battle_script_commands.c:2299`-`:2340`). Shield Dust is skipped because the
/// ability marker `HITMARKER_STATUS_ABILITY_EFFECT` is set (`:2253`-`:2255`).
#[must_use]
pub(crate) fn poison_point_can_land(attacker: &BattlePokemon) -> bool {
    let types = attacker.types();
    attacker.status1().is_healthy()
        && !types.contains(&Type::Poison)
        && !types.contains(&Type::Steel)
        && attacker.ability() != AbilityId::IMMUNITY
}

/// Whether Flame Body's `MOVE_EFFECT_AFFECTS_USER | MOVE_EFFECT_BURN` can burn
/// `attacker`.
///
/// The ability re-enters `SetMoveEffect` through `BattleScript_ApplySecondaryEffect`
/// with `primary == FALSE` and no certain flag, so the Water Veil and Fire-type
/// prevention branches stay silent and fall through to the plain guards: a
/// Fire type, Water Veil and an existing primary status leave the attacker
/// unchanged (`battle_util.c:2836`-`:2850`, `battle_script_commands.c:2341`-
/// `:2379`). Shield Dust and Safeguard are skipped because the ability marker
/// `HITMARKER_STATUS_ABILITY_EFFECT` is set (`:2253`-`:2259`), so unlike
/// [`burn_can_land`] neither is read here.
#[must_use]
pub(crate) fn flame_body_can_land(attacker: &BattlePokemon) -> bool {
    attacker.status1().is_healthy()
        && !attacker.types().contains(&Type::Fire)
        && attacker.ability() != AbilityId::WATER_VEIL
}

/// The result of reflecting a Synchronize holder's burn onto the battler its
/// burn came from: the Flame Body holder of a contact burn, or the attacker
/// of a direct burn move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SynchronizeBurnReflectionOutcome {
    /// The recipient's Water Veil protected it.
    WaterVeilProtected,
    /// The recipient's Fire typing protected it.
    TypeProtected,
    /// The recipient already carries a primary status, so the reflection
    /// writes nothing.
    AlreadyStatused,
    /// The recipient must be burned.
    Applied,
}

/// Resolves a Synchronize burn reflection against `recipient`: `SetMoveEffect`'s
/// `STATUS1_BURN` case reached through `seteffectprimary` with
/// `HITMARKER_STATUS_ABILITY_EFFECT` set, so Water Veil and a Fire type earn
/// their prevention messages ahead of the existing-status no-op, in that order
/// (`battle_util.c:2971`-`:3001`, `battle_script_commands.c:2341`-`:2379`).
#[must_use]
pub(crate) fn resolve_synchronize_burn_reflection(
    recipient: &BattlePokemon,
) -> SynchronizeBurnReflectionOutcome {
    if recipient.ability() == AbilityId::WATER_VEIL {
        return SynchronizeBurnReflectionOutcome::WaterVeilProtected;
    }
    if recipient.types().contains(&Type::Fire) {
        return SynchronizeBurnReflectionOutcome::TypeProtected;
    }
    if !recipient.status1().is_healthy() {
        return SynchronizeBurnReflectionOutcome::AlreadyStatused;
    }
    SynchronizeBurnReflectionOutcome::Applied
}

/// A `secondaryEffectChance` that every roll of `Cmd_seteffectwithchance`'s
/// chance branch passes. That branch still spends its `Random() % 100` draw,
/// and both this value and Serene Grace's doubled 200 clear the same
/// comparison, so the doubling is unobservable
/// (`battle_script_commands.c:2912-2930`). The draw-free branch at `:2917`
/// is chosen by a prepared `MOVE_EFFECT_CERTAIN` flag, never by this chance.
const GUARANTEED_EFFECT_CHANCE: u8 = 100;

/// `SetMoveEffect`'s `MOVE_EFFECT_CONFUSION` guards for the trampoline path:
/// Own Tempo and an already-active confusion volatile both leave the byte
/// silently discarded (`battle_script_commands.c:2531-2538`), and Shield
/// Dust blocks any chance-based `status2`/`status1` effect the same way it
/// blocks poison's (`:2253-2255`) -- unlike the direct
/// [`crate::confuse::resolve_confuse_move`] path, which runs through
/// `seteffectprimary` and so never reaches that guard.
#[must_use]
fn confuse_hit_can_land(defender: &BattlePokemon) -> bool {
    defender.ability() != AbilityId::OWN_TEMPO
        && defender.ability() != AbilityId::SHIELD_DUST
        && !defender.volatiles().confused()
}

/// Whether Serene Grace's unported chance-doubling
/// (`battle_script_commands.c:2912-2915`) could still matter for an
/// [`EFFECT_CONFUSE_HIT`] move landing on `defender`.
///
/// Unlike [`poison_can_land`], this intentionally omits the defender's
/// current confusion volatile: [`ensure_admissible`] runs at construction and
/// at each turn's start, before that turn's own move order is decided, and a
/// defender that is confused at that checkpoint can still snap out on its
/// own earlier action the same turn
/// (`crate::volatile::Volatiles::tick_confusion`) before this attacker's
/// move ever executes. Reading only Own Tempo and Shield Dust -- neither of
/// which changes mid-battle -- keeps the screen sound at every checkpoint
/// instead of trusting a volatile that can go stale within the same turn.
#[must_use]
fn confuse_hit_could_ever_land(defender: &BattlePokemon) -> bool {
    defender.ability() != AbilityId::OWN_TEMPO && defender.ability() != AbilityId::SHIELD_DUST
}

/// Rejects an [`EFFECT_POISON_HIT`], [`MoveEffect::POISON_TAIL`] or
/// [`MoveEffect::TWINEEDLE`] move when landing the status would
/// activate an unsupported ability interaction.
///
/// A no-op whenever the poison guards already refuse the target. Upstream's
/// poison case admits Guts and Marvel Scale
/// (`battle_script_commands.c:2299-2340`); their status-dependent damage
/// reads (`pokemon.c:3211-3214`) are modelled by
/// [`BattlePokemon::attacking_stat`] and [`BattlePokemon::defending_stat`], so
/// newly poisoning either holder is admitted. Shed Skin is likewise admitted:
/// its end-turn cure draw lives in `Battle::residual_effects` instead of
/// here. The defender's Synchronize is admitted too:
/// [`resolve_synchronize_poison_reflection`] models the move-end reflection
/// onto the original attacker, so there is nothing left here to refuse.
///
/// [`EFFECT_CONFUSE_HIT`] gets the same Serene Grace screen, through
/// `confuse_hit_could_ever_land` rather than `poison_can_land`'s full
/// landing check -- see that function's docs for why the defender's current
/// confusion volatile is deliberately not read here.
/// A move whose `secondaryEffectChance` is already 100 is exempt: Serene
/// Grace only doubles it to 200 (`battle_script_commands.c:2912-2915`), and
/// both values stay in the same chance branch, spend its `Random() % 100`
/// draw, and clear the same comparison (`:2923-2930`), so the doubling
/// changes neither outcome nor RNG use.
///
/// [`EFFECT_PARALYZE_HIT`] is admitted for a Serene Grace attacker:
/// [`spend_effect_chance_draw`] doubles its chance and a Limber target's certain
/// prevention report is modelled, so nothing there is unported.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] when `move_id` is not in `dex`,
/// [`BattleError::UnsupportedMoveType`] when its type cannot participate in
/// battle calculations, or [`BattleError::UnportedAbilityInteraction`] for
/// the attacker's Serene Grace, when the move's secondary effect could land on
/// the defender (poison, confusion, a stat drop, a flinch or, for
/// [`EFFECT_THAW_HIT`], a burn) or is a user-side raise (Steel Wing's Defense,
/// Ancient Power's and Silver Wind's five stats), which no defender can stop; for the defender's Synchronize, when an
/// [`EFFECT_THAW_HIT`] burn could land on it.
pub fn ensure_admissible(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
) -> Result<(), BattleError> {
    let mv = dex.move_data(move_id)?;
    if is_leech_seed_effect(mv.effect) {
        return Ok(());
    }
    if resolves_as_chance_poison(mv.effect) {
        let move_type = mv
            .move_type
            .battle_type()
            .ok_or(BattleError::UnsupportedMoveType(move_id))?;
        // Twineedle reads the defender's typing after its strikes, and a
        // Color Change holder takes the move's Bug type on the first one, so
        // its current typing guards nothing.
        let types_may_change =
            mv.effect == MoveEffect::TWINEEDLE && defender.ability() == AbilityId::COLOR_CHANGE;
        let could_land = if types_may_change {
            defender_status_may_clear(dex, defender) || defender.status1().is_healthy()
        } else if defender_status_may_clear(dex, defender) {
            poison_can_land_ignoring_status(move_type, defender)
        } else {
            poison_can_land(move_type, defender)
        };
        if attacker.ability() == AbilityId::SERENE_GRACE && could_land {
            return Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE,
            ));
        }
        return Ok(());
    }
    if is_thaw_hit_effect(mv.effect) {
        return ensure_thaw_hit_admissible(mv.secondary_effect_chance, attacker, defender);
    }
    let status_could_ever_land = if let Some(row) = stat_drop_hit(mv.effect) {
        stat_drop_can_land(row.stat, defender)
    } else if is_confuse_hit_effect(mv.effect) {
        confuse_hit_could_ever_land(defender)
    } else if user_stat_hit(mv.effect).is_some() || is_all_stats_up_hit_effect(mv.effect) {
        // A user-side rise can always land; only the doubled chance is unported.
        true
    } else if resolves_as_chance_flinch(mv.effect) {
        // The defender's current ability is read, so a Trace copy of Shield
        // Dust or Inner Focus counts and the Trace projection screen covers
        // the rest; the target's current action position and flinch state
        // are execution-time facts deliberately not read.
        flinch_can_land(defender)
    } else {
        false
    };
    if status_could_ever_land
        && mv.secondary_effect_chance < GUARANTEED_EFFECT_CHANCE
        && attacker.ability() == AbilityId::SERENE_GRACE
    {
        return Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE,
        ));
    }
    Ok(())
}

/// Rejects an [`EFFECT_THAW_HIT`] move whose landing would activate an unsupported
/// ability interaction.
///
/// A burned Synchronize holder reflects the burn onto the attacker through
/// `MOVEEND_SYNCHRONIZE_TARGET` (`battle_util.c:2971`-`:2986`), which the
/// engine does not model. Serene Grace doubles the chance
/// (`battle_script_commands.c:2912-2915`): that is unobservable only when the
/// burn can never land, with one exception. A doubled chance of 100 or more
/// calls `SetMoveEffect` with `MOVE_EFFECT_CERTAIN` (`:2923-2930`), which
/// makes a Water Veil holder print its prevention message
/// (`:2342-2359`) where the plain chance would be silently discarded, so
/// Sacred Fire's 50% still needs the refusal against that holder.
fn ensure_thaw_hit_admissible(
    secondary_effect_chance: u8,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
) -> Result<(), BattleError> {
    let could_burn = burn_could_ever_land(defender) && status_may_clear(defender);
    if defender.ability() == AbilityId::SYNCHRONIZE && could_burn {
        return Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SYNCHRONIZE,
        ));
    }
    let doubled_chance_is_certain =
        u32::from(secondary_effect_chance) * 2 >= u32::from(GUARANTEED_EFFECT_CHANCE);
    let certain_effect_exposes_water_veil =
        doubled_chance_is_certain && defender.ability() == AbilityId::WATER_VEIL;
    if attacker.ability() == AbilityId::SERENE_GRACE
        && (could_burn || certain_effect_exposes_water_veil)
    {
        return Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE,
        ));
    }
    Ok(())
}

/// What a landed [`spend_effect_chance_draw`] call asks the caller to apply.
///
/// A move carries exactly one `EFFECT_*`, so at most one variant besides
/// [`SecondaryApplication::None`] can ever come back from a single call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SecondaryApplication {
    /// Nothing lands: an unmodeled path, a discarded draw, or a guard that
    /// silently blocked the landing.
    #[default]
    None,
    /// The caller must write [`crate::status1::Status1::Poisoned`] to
    /// `defender`, still subject to the caller's own post-damage faint
    /// check: `SetMoveEffect` leads with an `hp == 0` guard
    /// (`battle_script_commands.c:2261`-`:2264`).
    Poison,
    /// The caller must write [`crate::status1::Status1::Paralysed`] to
    /// `defender`, subject to the same post-damage faint check
    /// (`battle_script_commands.c:2261`-`:2264`, `:2395`-`:2426`). A
    /// Synchronize holder then reflects it onto the attacker at move end,
    /// without a draw.
    Paralyze,
    /// A certain paralysis effect met the defender's Limber: the caller
    /// reports the prevention, subject to the same post-damage faint check,
    /// and writes nothing (`battle_script_commands.c:2395`-`:2412`). Below a
    /// 100% effective chance the same guard is silent and returns
    /// [`SecondaryApplication::None`] instead.
    ParalysisPrevented,
    /// The caller must cure the defender's paralysis, subject to the same
    /// post-damage faint check (`battle_script_commands.c:2261`-`:2264`,
    /// `:2822`-`:2838`). It is the certain effect a disobedient `SmellingSalt`'s
    /// replacement inherits (`battle_scripts_1.s:2268`-`:2275`), so no chance
    /// draw was spent (`battle_script_commands.c:2917`-`:2921`).
    RemoveParalysis,
    /// The caller must draw a duration
    /// (`crate::confuse::draw_confusion_duration`) and write it to the
    /// defender's confusion volatile, subject to that same post-damage faint
    /// check: the duration draw itself is inside the guard, not before it
    /// (`battle_script_commands.c:2529-2544`).
    Confuse,
    /// The caller must lower the defender's Speed stage by one, subject to
    /// the same post-damage faint check. A defender already at the minimum
    /// stage is left unchanged without a message
    /// (`battle_script_commands.c:7056-7059,7094-7095`).
    SpeedDown,
    /// The caller must set the defender's flinch flag, subject to the
    /// caller's post-damage faint check and to the defender not having acted
    /// yet this turn (`GetBattlerTurnOrderNum(gEffectBattler) >
    /// gCurrentTurnActionNumber`, `battle_script_commands.c:2561`-`:2565`).
    /// Setting the flag draws nothing and emits no event.
    Flinch,
    /// Fake Out's certain flinch (`MOVE_EFFECT_FLINCH | MOVE_EFFECT_CERTAIN`),
    /// applied by the caller subject to its faint, Inner Focus and action-order
    /// checks. Shield Dust never reaches it: certainty does not make the effect
    /// primary (`battle_script_commands.c:2253`-`:2255`).
    CertainFlinch,
    /// The caller must write [`crate::status1::Status1::Burned`] to the
    /// defender, subject to the same post-damage faint check
    /// (`battle_script_commands.c:2261`-`:2264`).
    Burn,
    /// The caller must lower the defender's Accuracy stage by one, subject to
    /// the same post-damage faint check and silent stage floor as
    /// [`SecondaryApplication::SpeedDown`]. Keen Eye, Clear Body, White Smoke
    /// and Shield Dust never reach this point
    /// (`battle_script_commands.c:6987-7037`).
    AccuracyDown,
    /// The caller must lower the defender's Attack stage by one, subject to
    /// the same post-damage faint check and silent stage floor as
    /// [`SecondaryApplication::SpeedDown`]. Hyper Cutter, Clear Body, White
    /// Smoke and Shield Dust never reach this point
    /// (`battle_script_commands.c:6987-7037`).
    AttackDown,
    /// The caller must lower the defender's Special Attack stage by one,
    /// subject to the same post-damage faint check and silent stage floor as
    /// [`SecondaryApplication::SpeedDown`]. Clear Body, White Smoke and Shield
    /// Dust never reach this point; Hyper Cutter guards Attack only, so it
    /// does not stop this drop (`battle_script_commands.c:6987-7037`).
    SpecialAttackDown,
    /// The caller must apply the given [`RecoilFraction`] (a quarter or a
    /// third) of the HP the target lost, floored to one, to the attacker unless
    /// its Rock Head prevents it
    /// (`battle_script_commands.c:2636`-`:2642` and `:2843`-`:2850`;
    /// `data/battle_scripts_1.s:3938`-`:3949`). It is the certain effect of
    /// an effective hit, so no chance draw was spent, and it applies even
    /// when the target fainted: the attacker, not the target, is the effect's
    /// battler (`battle_script_commands.c:2240`-`:2264`).
    Recoil {
        /// How much of the target's HP loss the attacker takes back.
        fraction: RecoilFraction,
    },
    /// The caller must lower the defender's Defense stage by one, subject to
    /// the same post-damage faint check and silent stage floor as
    /// [`SecondaryApplication::SpeedDown`]. Clear Body, White Smoke and Shield
    /// Dust never reach this point; Hyper Cutter and Keen Eye guard Attack and
    /// Accuracy only, so neither stops this drop
    /// (`battle_script_commands.c:6987-7037`).
    DefenseDown,
    /// The caller must lower the defender's Special Defense stage by one,
    /// subject to the same post-damage faint check and silent stage floor as
    /// [`SecondaryApplication::SpeedDown`]. Clear Body, White Smoke and Shield
    /// Dust never reach this point; Hyper Cutter and Keen Eye guard Attack and
    /// Accuracy only, so neither stops this drop, and the stat lowered is
    /// Special Defense whatever the move's own damage category is
    /// (`battle_script_commands.c:6987-7037`).
    SpecialDefenseDown,
    /// The caller must apply the stat change to the *user*, the effect
    /// battler of `MOVE_EFFECT_AFFECTS_USER` (`battle_script_commands.c:2240-2251`);
    /// no defender state gates it. A lowering change comes from Overheat and
    /// Psycho Boost, whose certain flag also skips the user's own Clear Body
    /// and White Smoke guards (`:6987-7007`).
    UserStatChange(StatChangeEffect),
    /// The caller must raise the *user's* Attack, Defense, Speed, Special
    /// Attack and Special Defense by one stage each, in that order
    /// ([`ALL_STATS_UP_ORDER`]); no defender state gates it and a knocked-out
    /// target does not suppress it. Unlike [`SecondaryApplication::UserStatChange`],
    /// an already-maxed stat is reported and marks the move missed unless all
    /// five are maxed, which returns silently
    /// (`data/battle_scripts_1.s:3452-3486`, `battle_script_commands.c:7079-7105`).
    UserAllStatsUp,
    /// The caller must apply both stat changes to the *user*, in array order,
    /// each independently of the other: a capped first stat never stops the
    /// second (`data/battle_scripts_1.s:3624-3641`). It comes from Superpower,
    /// whose certain effect skips the user's own Clear Body, White Smoke and
    /// Hyper Cutter guards for both calls (`battle_script_commands.c:6987-7033`).
    UserStatChanges([StatChangeEffect; 2]),
}

impl SecondaryApplication {
    /// The stat a stage-drop application lowers by one, or `None` for every
    /// other application.
    #[must_use]
    pub fn dropped_stat(self) -> Option<ChangedStat> {
        STAT_DROP_HITS
            .iter()
            .find(|row| row.application == self)
            .map(|row| row.stat)
    }
}

/// Resolves `MOVE_EFFECT_PARALYSIS` against `defender` once its chance passed.
///
/// `SetMoveEffect` checks Shield Dust first, which stays silent
/// (`battle_script_commands.c:2253`-`:2255`). Limber comes before the
/// existing-status check: it prevents the paralysis silently unless the
/// effective chance was 100 or more, which calls `SetMoveEffect` with
/// `MOVE_EFFECT_CERTAIN` and reports the prevention, even for a holder that
/// already carries another status (`:2395`-`:2412`). Any other primary status
/// is left alone, and paralysis has no type immunity here (`:2395`-`:2426`).
fn paralysis_application(effect_chance: u32, defender: &BattlePokemon) -> SecondaryApplication {
    if defender.ability() == AbilityId::SHIELD_DUST {
        return SecondaryApplication::None;
    }
    if defender.ability() == AbilityId::LIMBER {
        return if effect_chance >= u32::from(GUARANTEED_EFFECT_CHANCE) {
            SecondaryApplication::ParalysisPrevented
        } else {
            SecondaryApplication::None
        };
    }
    if defender.status1().is_healthy() {
        SecondaryApplication::Paralyze
    } else {
        SecondaryApplication::None
    }
}

/// Spends the post-damage effect-chance draw for `move_id`.
///
/// A certain effect on a successful hit skips the draw. Every other path
/// spends one draw, even when the hit had no effect or the move has no
/// modeled trampoline. A successful Take Down or Submission hit returns
/// [`SecondaryApplication::Recoil`], to be applied to the attacker, and a
/// successful Overheat or Psycho Boost hit returns the two-stage Special
/// Attack drop of the user as [`SecondaryApplication::UserStatChange`]. A
/// landed Ancient Power or Silver Wind proc returns
/// [`SecondaryApplication::UserAllStatsUp`], and a successful Superpower hit
/// returns its ordered Attack and Defense drops as
/// [`SecondaryApplication::UserStatChanges`]. A passing [`EFFECT_PARALYZE_HIT`]
/// chance returns [`SecondaryApplication::Paralyze`], or
/// [`SecondaryApplication::ParalysisPrevented`] for a Limber target when the
/// effective chance, doubled for an `attacker_ability` of Serene Grace, is 100
/// or more (a 100% move always passes but still spends its draw).
/// `attacker_ability` doubles no other family's chance: their Serene Grace
/// users are refused by [`ensure_admissible`] wherever the doubling could show.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] before drawing when `move_id` is not
/// in `dex`. Returns [`BattleError::UnportedSecondaryEffect`] when a modeled
/// trampoline effect other than [`EFFECT_POISON_HIT`], [`MoveEffect::POISON_TAIL`],
/// [`EFFECT_PARALYZE_HIT`], [`EFFECT_CONFUSE_HIT`],
/// [`EFFECT_SPEED_DOWN_HIT`], [`EFFECT_ACCURACY_DOWN_HIT`],
/// [`EFFECT_ATTACK_DOWN_HIT`], [`EFFECT_SPECIAL_ATTACK_DOWN_HIT`],
/// [`EFFECT_DEFENSE_DOWN_HIT`], [`EFFECT_SPECIAL_DEFENSE_DOWN_HIT`],
/// [`EFFECT_DEFENSE_UP_HIT`],
/// [`EFFECT_ALL_STATS_UP_HIT`], [`EFFECT_THAW_HIT`],
/// [`MoveEffect::FLINCH_HIT`], [`MoveEffect::FLINCH_MINIMIZE_HIT`],
/// [`MoveEffect::FAKE_OUT`] (on a successful hit),
/// `EFFECT_RECOIL`, [`MoveEffect::DOUBLE_EDGE`], [`MoveEffect::OVERHEAT`] or
/// [`MoveEffect::SUPERPOWER`], or
/// Struggle's certain recoil effect, would apply,
/// or [`BattleError::UnsupportedMoveType`] for an [`EFFECT_POISON_HIT`],
/// [`MoveEffect::POISON_TAIL`] or [`MoveEffect::TWINEEDLE`] move whose type cannot participate in battle calculations; either way, any
/// required chance draw has already been consumed.
pub fn spend_effect_chance_draw(
    dex: &Dex,
    move_id: MoveId,
    attacker_ability: AbilityId,
    hit_had_effect: bool,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<SecondaryApplication, BattleError> {
    let mv = dex.move_data(move_id)?;
    let trampoline = trampoline_for_effect(mv.effect);
    let is_struggle = move_id == STRUGGLE;
    let has_modeled_effect =
        is_struggle || trampoline.is_some() || mv.effect == MoveEffect::TWINEEDLE;
    let modeled_effect_is_certain = is_struggle || trampoline.is_some_and(|effect| effect.certain);

    if hit_had_effect && modeled_effect_is_certain {
        if let Some(fraction) = recoil_fraction(mv.effect).filter(|_| !is_struggle) {
            return Ok(SecondaryApplication::Recoil { fraction });
        }
        if is_overheat_effect(mv.effect) {
            return Ok(SecondaryApplication::UserStatChange(OVERHEAT_DROP));
        }
        if is_superpower_effect(mv.effect) {
            return Ok(SecondaryApplication::UserStatChanges(SUPERPOWER_DROPS));
        }
        if is_fake_out_effect(mv.effect) {
            return Ok(if defender.ability() == AbilityId::SHIELD_DUST {
                SecondaryApplication::None
            } else {
                SecondaryApplication::CertainFlinch
            });
        }
        return Err(BattleError::UnportedSecondaryEffect(move_id));
    }

    let effect_chance_roll = u32::from(rng.next_u16()) % 100;
    // Serene Grace doubles the chance (`battle_script_commands.c:2912`-`:2915`).
    // Only the paralysis family models it here: `ensure_admissible` refuses the
    // other families' Serene Grace users wherever the doubling could show.
    let effect_chance =
        if is_paralyze_hit_effect(mv.effect) && attacker_ability == AbilityId::SERENE_GRACE {
            u32::from(mv.secondary_effect_chance) * 2
        } else {
            u32::from(mv.secondary_effect_chance)
        };
    let effect_chance_succeeded = effect_chance_roll < effect_chance;

    if !(hit_had_effect && has_modeled_effect && effect_chance_succeeded) {
        return Ok(SecondaryApplication::None);
    }

    if resolves_as_chance_poison(mv.effect) {
        let move_type = mv
            .move_type
            .battle_type()
            .ok_or(BattleError::UnsupportedMoveType(move_id))?;
        return Ok(if poison_can_land(move_type, defender) {
            SecondaryApplication::Poison
        } else {
            SecondaryApplication::None
        });
    }

    if is_paralyze_hit_effect(mv.effect) {
        return Ok(paralysis_application(effect_chance, defender));
    }

    if is_confuse_hit_effect(mv.effect) {
        return Ok(if confuse_hit_can_land(defender) {
            SecondaryApplication::Confuse
        } else {
            SecondaryApplication::None
        });
    }

    if let Some(row) = stat_drop_hit(mv.effect) {
        return Ok(if stat_drop_can_land(row.stat, defender) {
            row.application
        } else {
            SecondaryApplication::None
        });
    }

    // The effect battler is the user, so no defender ability is consulted.
    if let Some(row) = user_stat_hit(mv.effect) {
        return Ok(SecondaryApplication::UserStatChange(row.change));
    }

    if is_all_stats_up_hit_effect(mv.effect) {
        return Ok(SecondaryApplication::UserAllStatsUp);
    }

    if resolves_as_chance_flinch(mv.effect) {
        return Ok(if flinch_can_land(defender) {
            SecondaryApplication::Flinch
        } else {
            SecondaryApplication::None
        });
    }

    if is_thaw_hit_effect(mv.effect) {
        return Ok(if burn_can_land(defender) {
            SecondaryApplication::Burn
        } else {
            SecondaryApplication::None
        });
    }

    Err(BattleError::UnportedSecondaryEffect(move_id))
}

/// The result of reflecting a Synchronize holder's poison back onto the
/// original attacker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SynchronizePoisonReflectionOutcome {
    /// The original attacker's [`AbilityId::IMMUNITY`] protected it.
    ImmunityProtected,
    /// The original attacker's Poison or Steel typing protected it.
    TypeProtected,
    /// The original attacker already carries a primary status, so the
    /// reflection writes nothing.
    AlreadyStatused,
    /// The original attacker must be poisoned.
    Applied,
}

/// Resolves a Synchronize poison reflection against `attacker`: `SetMoveEffect`'s
/// `STATUS1_POISON` case re-entered through `MOVE_EFFECT_AFFECTS_USER` with
/// `primary == TRUE`, which protects an Immunity or Poison-/Steel-typed
/// attacker ahead of the existing-status no-op
/// (`battle_util.c:2971`-`:2986`, `battle_script_commands.c:2299`-`:2340`).
#[must_use]
pub fn resolve_synchronize_poison_reflection(
    attacker: &BattlePokemon,
) -> SynchronizePoisonReflectionOutcome {
    if attacker.ability() == AbilityId::IMMUNITY {
        return SynchronizePoisonReflectionOutcome::ImmunityProtected;
    }
    let types = attacker.types();
    if types.contains(&Type::Poison) || types.contains(&Type::Steel) {
        return SynchronizePoisonReflectionOutcome::TypeProtected;
    }
    if !attacker.status1().is_healthy() {
        return SynchronizePoisonReflectionOutcome::AlreadyStatused;
    }
    SynchronizePoisonReflectionOutcome::Applied
}

#[cfg(test)]
#[path = "secondary/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "secondary/paralyze_hit_tests.rs"]
mod paralyze_hit_tests;

#[cfg(test)]
#[path = "secondary/thaw_hit_tests.rs"]
mod thaw_hit_tests;

#[cfg(test)]
#[path = "secondary/accuracy_down_tests.rs"]
mod accuracy_down_tests;

#[cfg(test)]
#[path = "secondary/attack_down_tests.rs"]
mod attack_down_tests;

#[cfg(test)]
#[path = "secondary/special_attack_down_tests.rs"]
mod special_attack_down_tests;

#[cfg(test)]
#[path = "secondary/defense_down_tests.rs"]
mod defense_down_tests;

#[cfg(test)]
#[path = "secondary/special_defense_down_tests.rs"]
mod special_defense_down_tests;

#[cfg(test)]
#[path = "secondary/defense_up_tests.rs"]
mod defense_up_tests;

#[cfg(test)]
#[path = "secondary/all_stats_up_tests.rs"]
mod all_stats_up_tests;

#[cfg(test)]
#[path = "secondary/overheat_tests.rs"]
mod overheat_tests;

#[cfg(test)]
#[path = "secondary/superpower_tests.rs"]
mod superpower_tests;
