//! Stat-stage changes caused by primary move effects.
//!
//! Raising effects target the user and skip the accuracy check. Lowering effects
//! target the defender and spend one accuracy draw before checking ability
//! protection, except a Soundproof block on a sound move (see
//! `SOUND_MOVES`), which precedes the draw. Ability protection is
//! checked before the stage floor.
//!
//! # Random draws
//!
//! A raising effect consumes no random values on any path. Its shared script
//! has no accuracy check, critical-hit calculation, damage roll, or secondary-
//! effect roll (`data/battle_scripts_1.s:489-508`).
//!
//! A lowering effect consumes exactly one accuracy draw whether it misses,
//! changes a stage, reaches the floor, or is blocked by an ability, except a
//! Soundproof block, which consumes none. Its shared script checks accuracy
//! before stage resolution and has no later random step
//! (`data/battle_scripts_1.s:534-553`).
//!
//! # Model boundary
//!
//! Substitute is not represented, so lowering effects do not take the script's
//! pre-accuracy Substitute exit. Mist and Protect are also not represented;
//! their stat-loss guards would run after accuracy and before ability protection.
//! Shield Dust does not guard these primary effects because its upstream branch
//! requires a secondary-effect call without `STAT_CHANGE_ALLOW_PTR`
//! (`src/battle_script_commands.c:6937-7038`). Adding any of those states or a
//! secondary stat-drop pipeline requires preserving that order and revisiting
//! the draw contract above.

use assets::{AbilityId, MoveEffect, MoveId};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::BattlePokemon;
use crate::stat_stage::StatStage;

/// The move-effect ID for lowering Attack by one stage.
pub const EFFECT_ATTACK_DOWN: MoveEffect = MoveEffect::ATTACK_DOWN;

/// The move-effect ID for lowering Defense by one stage.
pub const EFFECT_DEFENSE_DOWN: MoveEffect = MoveEffect::DEFENSE_DOWN;

/// The Clear Body ability ID.
pub const CLEAR_BODY: AbilityId = AbilityId::CLEAR_BODY;

/// The White Smoke ability ID.
pub const WHITE_SMOKE: AbilityId = AbilityId::WHITE_SMOKE;

/// The Keen Eye ability ID.
pub const KEEN_EYE: AbilityId = AbilityId::KEEN_EYE;

/// The Hyper Cutter ability ID.
pub const HYPER_CUTTER: AbilityId = AbilityId::HYPER_CUTTER;

/// The Soundproof ability ID.
pub const SOUNDPROOF: AbilityId = AbilityId::SOUNDPROOF;

/// Emerald's sound-based moves, in the order of `sSoundMovesTable`
/// (`src/battle_util.c:686-692`). Soundproof blocks every entry, whatever the
/// move's effect.
const SOUND_MOVES: [MoveId; 10] = [
    MoveId::GROWL,
    MoveId::ROAR,
    MoveId::SING,
    MoveId::SUPERSONIC,
    MoveId::SCREECH,
    MoveId::SNORE,
    MoveId::UPROAR,
    MoveId::METAL_SOUND,
    MoveId::GRASS_WHISTLE,
    MoveId::HYPER_VOICE,
];

/// A battle stat that a move effect can raise or lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangedStat {
    /// Physical Attack.
    Attack,
    /// Physical Defense.
    Defense,
    /// Speed.
    Speed,
    /// Special Attack.
    SpAttack,
    /// Special Defense.
    SpDefense,
    /// Move accuracy.
    Accuracy,
    /// Move evasion.
    Evasion,
}

/// Whether an effect raises or lowers a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatChangeDirection {
    /// Raise the stage.
    Raise,
    /// Lower the stage.
    Lower,
}

/// The battler whose stage an effect changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatChangeTarget {
    /// The move user (`MOVE_EFFECT_AFFECTS_USER` for secondary effects).
    User,
    /// The move's defender.
    Defender,
}

/// The number of stages changed by an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatChangeMagnitude {
    /// One stage.
    One,
    /// Two stages.
    Two,
}

impl StatChangeMagnitude {
    /// Returns the unsigned number of stages.
    #[must_use]
    pub const fn get(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }

    const fn signed(self) -> i8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

/// The stat, magnitude, direction, and target encoded by a move effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StatChangeEffect {
    /// The stat to change.
    pub stat: ChangedStat,
    /// The number of stages to change.
    pub magnitude: StatChangeMagnitude,
    /// Whether to raise or lower the stat.
    pub direction: StatChangeDirection,
    /// The battler whose stage changes.
    pub target: StatChangeTarget,
}

impl StatChangeEffect {
    /// Returns the signed stage delta.
    #[must_use]
    pub const fn delta(self) -> i8 {
        let magnitude = self.magnitude.signed();
        match self.direction {
            StatChangeDirection::Raise => magnitude,
            StatChangeDirection::Lower => -magnitude,
        }
    }

    /// Returns the stage boundary in this effect's direction.
    #[must_use]
    pub const fn cap(self) -> StatStage {
        match self.direction {
            StatChangeDirection::Raise => StatStage::MAX,
            StatChangeDirection::Lower => StatStage::MIN,
        }
    }

    /// Returns whether the effect changes the move user rather than the defender.
    #[must_use]
    pub const fn affects_user(self) -> bool {
        matches!(self.target, StatChangeTarget::User)
    }
}

const fn raise(stat: ChangedStat, magnitude: StatChangeMagnitude) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude,
        direction: StatChangeDirection::Raise,
        target: StatChangeTarget::User,
    }
}

const fn lower(stat: ChangedStat, magnitude: StatChangeMagnitude) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude,
        direction: StatChangeDirection::Lower,
        target: StatChangeTarget::Defender,
    }
}

/// Maps the 18 move-effect IDs that use Emerald's shared stat-change scripts.
///
/// Stat-named IDs omitted from this table use the ordinary-hit script instead:
/// Speed Up, Special Defense Up, Accuracy Up, Special Attack Down, Special
/// Defense Down, Accuracy Up Two, Evasion Up Two, Special Attack Down Two,
/// Accuracy Down Two, and Evasion Down Two. Minimize and Defense Curl are also
/// excluded because their scripts set their own persistent flags before raising
/// a stat.
pub const STAT_CHANGE_EFFECTS: [(MoveEffect, StatChangeEffect); 18] = [
    (
        MoveEffect::ATTACK_UP,
        raise(ChangedStat::Attack, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::DEFENSE_UP,
        raise(ChangedStat::Defense, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::SPECIAL_ATTACK_UP,
        raise(ChangedStat::SpAttack, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::EVASION_UP,
        raise(ChangedStat::Evasion, StatChangeMagnitude::One),
    ),
    (
        EFFECT_ATTACK_DOWN,
        lower(ChangedStat::Attack, StatChangeMagnitude::One),
    ),
    (
        EFFECT_DEFENSE_DOWN,
        lower(ChangedStat::Defense, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::SPEED_DOWN,
        lower(ChangedStat::Speed, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::ACCURACY_DOWN,
        lower(ChangedStat::Accuracy, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::EVASION_DOWN,
        lower(ChangedStat::Evasion, StatChangeMagnitude::One),
    ),
    (
        MoveEffect::ATTACK_UP_2,
        raise(ChangedStat::Attack, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::DEFENSE_UP_2,
        raise(ChangedStat::Defense, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::SPEED_UP_2,
        raise(ChangedStat::Speed, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::SPECIAL_ATTACK_UP_2,
        raise(ChangedStat::SpAttack, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::SPECIAL_DEFENSE_UP_2,
        raise(ChangedStat::SpDefense, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::ATTACK_DOWN_2,
        lower(ChangedStat::Attack, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::DEFENSE_DOWN_2,
        lower(ChangedStat::Defense, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::SPEED_DOWN_2,
        lower(ChangedStat::Speed, StatChangeMagnitude::Two),
    ),
    (
        MoveEffect::SPECIAL_DEFENSE_DOWN_2,
        lower(ChangedStat::SpDefense, StatChangeMagnitude::Two),
    ),
];

/// Returns the stat change encoded by `effect`.
#[must_use]
pub fn stat_change_for_effect(effect: MoveEffect) -> Option<StatChangeEffect> {
    STAT_CHANGE_EFFECTS
        .iter()
        .find(|(id, _)| *id == effect)
        .map(|(_, change)| *change)
}

/// Returns whether `effect` uses a shared stat-change script.
#[must_use]
pub fn is_stat_change_effect(effect: MoveEffect) -> bool {
    stat_change_for_effect(effect).is_some()
}

/// Returns `mon`'s current stage for `stat`.
#[must_use]
pub fn stage_of(mon: &BattlePokemon, stat: ChangedStat) -> StatStage {
    let stages = mon.stages();
    match stat {
        ChangedStat::Attack => stages.attack,
        ChangedStat::Defense => stages.defense,
        ChangedStat::Speed => stages.speed,
        ChangedStat::SpAttack => stages.sp_attack,
        ChangedStat::SpDefense => stages.sp_defense,
        ChangedStat::Accuracy => stages.accuracy,
        ChangedStat::Evasion => stages.evasion,
    }
}

/// Sets `mon`'s stage for `stat`.
pub fn set_stage(mon: &mut BattlePokemon, stat: ChangedStat, stage: StatStage) {
    let stages = mon.stages_mut();
    match stat {
        ChangedStat::Attack => stages.attack = stage,
        ChangedStat::Defense => stages.defense = stage,
        ChangedStat::Speed => stages.speed = stage,
        ChangedStat::SpAttack => stages.sp_attack = stage,
        ChangedStat::SpDefense => stages.sp_defense = stage,
        ChangedStat::Accuracy => stages.accuracy = stage,
        ChangedStat::Evasion => stages.evasion = stage,
    }
}

/// The result of resolving a stat-changing move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatChangeOutcome {
    /// The lowering move missed its defender.
    Miss,
    /// The defender's ability blocked a lowering effect.
    AbilityProtected {
        /// The attempted stat change.
        change: StatChangeEffect,
        /// The ability that blocked the change.
        ability: AbilityId,
    },
    /// The defender's Soundproof blocked the move itself
    /// (`BattleScript_SoundproofProtected`, `data/battle_scripts_1.s:4158-4164`),
    /// not a named stat drop, so this outcome carries no stat.
    SoundproofProtected,
    /// The move connected and produced a stage result.
    Applied {
        /// The resolved stat change.
        change: StatChangeEffect,
        /// The clamped stage after applying the change.
        new_stage: StatStage,
        /// Whether the subject was already at the boundary and did not move.
        capped: bool,
    },
}

/// Checks whether `move_id` has a supported stat-change effect.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] for an unknown move or
/// [`BattleError::UnsupportedMoveEffect`] for any other move effect.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    let mv = dex.move_data(move_id)?;
    if is_stat_change_effect(mv.effect) {
        Ok(())
    } else {
        Err(BattleError::UnsupportedMoveEffect(move_id))
    }
}

fn ability_blocks_drop(ability: AbilityId, stat: ChangedStat) -> bool {
    ability == CLEAR_BODY
        || ability == WHITE_SMOKE
        || (ability == KEEN_EYE && stat == ChangedStat::Accuracy)
        || (ability == HYPER_CUTTER && stat == ChangedStat::Attack)
}

/// Whether `defender`'s Soundproof blocks `move_id` outright, before PP and
/// accuracy (`ABILITYEFFECT_MOVES_BLOCK`, `battle_util.c:2659-2675`).
fn soundproof_blocks(move_id: MoveId, defender: &BattlePokemon) -> bool {
    defender.ability() == SOUNDPROOF && SOUND_MOVES.contains(&move_id)
}

/// Whether `defender`'s Soundproof blocks `move_id` outright; `false` for
/// every move outside `SOUND_MOVES`. A listed move is blocked whatever its
/// effect, so a damaging sound move never reaches hit resolution.
///
/// # Errors
///
/// Propagates a missing move entry from `dex`.
pub fn soundproof_block(
    dex: &Dex,
    move_id: MoveId,
    defender: &BattlePokemon,
) -> Result<bool, BattleError> {
    dex.move_data(move_id)?;
    Ok(soundproof_blocks(move_id, defender))
}

/// Resolves a stat-changing move without mutating either battler.
///
/// Raising effects consume no RNG. Lowering effects consume one accuracy draw
/// before any ability or stage-boundary outcome, except a Soundproof block.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] for an unknown move or
/// [`BattleError::UnsupportedMoveEffect`] for any other move effect, without
/// consuming RNG.
pub fn resolve_stat_change_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<StatChangeOutcome, BattleError> {
    let mv = dex.move_data(move_id)?;
    let change =
        stat_change_for_effect(mv.effect).ok_or(BattleError::UnsupportedMoveEffect(move_id))?;

    if change.direction == StatChangeDirection::Lower {
        if soundproof_blocks(move_id, defender) {
            return Ok(StatChangeOutcome::SoundproofProtected);
        }

        if !accuracy_check(
            mv.accuracy,
            mv.effect,
            mv.move_type,
            attacker.ability(),
            attacker.stages().accuracy,
            defender.stages().evasion,
            rng,
        ) {
            return Ok(StatChangeOutcome::Miss);
        }
    }

    let subject = if change.affects_user() {
        attacker
    } else {
        defender
    };
    Ok(resolve_stage_change(change, subject))
}

/// Resolves one stage change on `subject` with no accuracy draw, returning
/// [`StatChangeOutcome::AbilityProtected`] when a lowering effect meets a
/// protecting ability (checked before the stage floor) and
/// [`StatChangeOutcome::Applied`] otherwise, with `capped` set when the stage
/// already sat at the boundary. Never returns `Miss` or `SoundproofProtected`.
pub(crate) fn resolve_stage_change(
    change: StatChangeEffect,
    subject: &BattlePokemon,
) -> StatChangeOutcome {
    if change.direction == StatChangeDirection::Lower {
        let ability = subject.ability();
        if ability_blocks_drop(ability, change.stat) {
            return StatChangeOutcome::AbilityProtected { change, ability };
        }
    }

    let current_stage = stage_of(subject, change.stat);
    StatChangeOutcome::Applied {
        change,
        new_stage: current_stage.saturating_add(change.delta()),
        capped: current_stage == change.cap(),
    }
}

#[cfg(test)]
#[path = "stat_change/tests.rs"]
mod tests;
