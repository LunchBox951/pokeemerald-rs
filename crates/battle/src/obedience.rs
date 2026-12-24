//! The pre-PP obedience gate for traded Pokémon
//! (`IsMonDisobedient`, `pokeemerald/src/battle_util.c:3923`-`:4038`, called
//! from `Cmd_attackcanceler`, `src/battle_script_commands.c:944`-`:957`).
//!
//! Modelled: the ownership and badge exemptions, the first `Random() & 255`
//! draw, the second draw that picks the alternate-move branch, that
//! branch's `CheckMoveLimitations` mask and `Random() % 4` slot sampling,
//! the alternate move's `GetMoveTarget` draws, the third draw of the
//! nap/self-hit/loaf branch, the nap, the self-hit and the loaf-message
//! draw. A Mew or Deoxys without the fateful-encounter bit
//! ([`BattlePokemon::is_modern_fateful_encounter`], upstream's
//! `IsBattlerModernFatefulEncounter`, `battle_util.c:3913`-`:3921`) skips the
//! ownership and badge exemptions and runs every draw with a limit of zero
//! (`:3934`-`:3955`), so it always ends in the nap, self-hit or loaf of the
//! third draw, and the already-asleep Snore/Sleep Talk ignore that ends the
//! gate after the first draw (`:3968`-`:3972`). Unreachable because the engine
//! has no Rage or Uproar state: Rage clearing and the Uproar part of the nap
//! check.

use assets::{AbilityId, MoveId, MoveTarget, SpeciesId};

use crate::badge_boosts::BadgeBoosts;
use crate::damage::BattleRng;
use crate::pokemon::{BattlePokemon, MAX_MON_MOVES};
use crate::status1::Status1;

/// Game-text string terminator (`EOS`).
pub const TEXT_EOS: u8 = 0xFF;
/// Length of the player-name buffer, terminator included
/// (`PLAYER_NAME_LENGTH + 1`).
pub const PLAYER_NAME_BUF_LEN: usize = 8;

/// `ABILITY_INSOMNIA` and `ABILITY_VITAL_SPIRIT` block the nap outcome.
/// `SPECIES_MEW` and `SPECIES_DEOXYS`.
const MEW: SpeciesId = SpeciesId(151);
const DEOXYS: SpeciesId = SpeciesId(410);
const INSOMNIA: AbilityId = AbilityId(15);
const VITAL_SPIRIT: AbilityId = AbilityId(72);

/// The player's identity and badge-derived obedience limit, supplied by the
/// flow at battle start (`gSaveBlock2Ptr->playerTrainerId`/`playerName` and
/// `FLAG_BADGE02/04/06/08_GET`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerObedience {
    trainer_id: u32,
    trainer_name: [u8; PLAYER_NAME_BUF_LEN],
    /// `None` once badge 8 is held: every Pokémon obeys.
    limit: Option<u8>,
    stat_badges: BadgeBoosts,
}

impl PlayerObedience {
    /// `badges` is `[badge 2, badge 4, badge 6, badge 8]`; badges 1, 3, 5 and
    /// 7 do not affect obedience (`battle_util.c:3943`-`:3955`).
    #[must_use]
    pub const fn new(
        trainer_id: u32,
        trainer_name: [u8; PLAYER_NAME_BUF_LEN],
        badges: [bool; 4],
    ) -> Self {
        let limit = if badges[3] {
            None
        } else if badges[2] {
            Some(70)
        } else if badges[1] {
            Some(50)
        } else if badges[0] {
            Some(30)
        } else {
            Some(10)
        };
        Self {
            trainer_id,
            trainer_name,
            limit,
            stat_badges: BadgeBoosts::NONE,
        }
    }

    /// Adds the stat badges ([`crate::Battle::with_player_obedience`] applies
    /// them); they are not obedience limits.
    #[must_use]
    pub const fn with_stat_badges(mut self, stat_badges: BadgeBoosts) -> Self {
        self.stat_badges = stat_badges;
        self
    }

    /// The stat badges this context hands to the player's side.
    #[must_use]
    pub const fn stat_badges(&self) -> BadgeBoosts {
        self.stat_badges
    }

    /// The level `mon` obeys up to, or `None` when it obeys unconditionally.
    ///
    /// Only a fateful battler reaches the ownership and badge exemptions and
    /// the badge limit (`battle_util.c:3934`-`:3955`). A Mew or Deoxys without
    /// the bit skips them all and runs the draws with a limit of zero: `calc <
    /// 0` can then never obey and never take the alternate-move branch, so it
    /// always ends in the nap, self-hit or loaf of the third draw.
    fn limit_for(&self, mon: &BattlePokemon) -> Option<u32> {
        if !is_fateful_encounter(mon) {
            return Some(0);
        }
        if !self.is_other_trainer(mon) {
            return None;
        }
        self.limit.map(u32::from)
    }

    /// Whether the gate's draws can end in `mon` using another of its moves.
    pub(crate) fn may_use_another_move(&self, mon: &BattlePokemon) -> bool {
        self.limit_for(mon)
            .is_some_and(|limit| limit > 0 && u32::from(mon.level()) > limit)
    }

    /// `IsOtherTrainer` (`pokemon.c:6611`-`:6626`): the full id, then the
    /// name bytes up to the Pokémon's terminator.
    fn is_other_trainer(&self, mon: &BattlePokemon) -> bool {
        if mon.original_trainer_id() != self.trainer_id {
            return true;
        }
        // An unrecorded OT name is compared by id alone.
        let Some(name) = mon.original_trainer_name() else {
            return false;
        };
        for (index, byte) in name.iter().enumerate() {
            if *byte == TEXT_EOS {
                return false;
            }
            if *byte != self.trainer_name[index] {
                return true;
            }
        }
        false
    }
}

/// The text a loafing Pokémon prints (`sATypeMessages`-style table at
/// `battle_message.c:1176`-`:1182`; the draw picks among the first four).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoafMessage {
    /// "is loafing around!"
    Loafing,
    /// "won't obey!"
    WontObey,
    /// "turned away!"
    TurnedAway,
    /// "pretended not to notice!"
    PretendedNotToNotice,
}

impl LoafMessage {
    const fn from_roll(roll: u16) -> Self {
        match roll % 4 {
            0 => Self::Loafing,
            1 => Self::WontObey,
            2 => Self::TurnedAway,
            _ => Self::PretendedNotToNotice,
        }
    }
}

/// What the gate decided for one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Obedience {
    Obeys,
    Loafs(LoafMessage),
    /// `BattleScript_IgnoresAndUsesRandomMove`: the move in `slot` runs in
    /// place of the chosen one, with `HITMARKER_OBEYS` already set.
    UsesInstead {
        slot: usize,
    },
    /// `BattleScript_IgnoresAndFallsAsleep`: the sleep itself is applied by
    /// the caller, whose `SetMoveEffect` draw follows this gate's draws.
    Naps,
    HurtsItself,
    /// `BattleScript_IgnoresWhileAsleep`: a sleeping battler's Snore or Sleep
    /// Talk is refused after the first draw alone, with no alternate move.
    IgnoresWhileAsleep,
}

/// `gBitTable[slot]` over `MAX_MON_MOVES` slots; `ALL_MOVES_MASK` is every
/// bit set.
const ALL_MOVES_MASK: u8 = 0b1111;

/// `CheckMoveLimitations(battler, gBitTable[chosenSlot], MOVE_LIMITATIONS_ALL)`
/// (`battle_util.c:1082`-`:1123`) over the limitations the engine has state
/// for: the chosen slot itself, an empty slot (`MOVE_LIMITATION_ZEROMOVE`)
/// and a slot with no PP (`MOVE_LIMITATION_PP`). Disable, Torment, Taunt,
/// Imprison and Encore are unmodelled volatiles and Choice Band is refused
/// at admission, so none of them can mark a slot here. `chosen_slot` is
/// `None` for a forced Struggle, which has no slot of its own.
fn unusable_slots(mon: &BattlePokemon, chosen_slot: Option<usize>) -> u8 {
    let mut mask = chosen_slot.map_or(0, |slot| 1 << slot);
    for slot in 0..MAX_MON_MOVES {
        if mon.moves().get(slot).is_none_or(|known| known.pp == 0) {
            mask |= 1 << slot;
        }
    }
    mask
}

/// `GetMoveTarget(move, NO_TARGET_OVERRIDE)` for the player's battler in a
/// single battle (`battle_util.c:3836`-`:3910`). Only `MOVE_TARGET_SELECTED`
/// draws (`:3851`-`:3853`); Follow Me is unmodelled and the Lightning Rod
/// redirect (`:3854`-`:3861`) cannot flip in singles.
pub(crate) fn draw_move_target(target: MoveTarget, rng: &mut impl BattleRng) {
    if target != MoveTarget::SELECTED {
        return;
    }
    while rng.next_u16() % BATTLERS_IN_SINGLES == PLAYER_BATTLER_INDEX {}
}

/// `MAX_MON_MOVES` as the modulus of the slot draw.
const MAX_MON_MOVES_DRAW: u16 = 4;
/// `gBattlersCount` in a single battle.
const BATTLERS_IN_SINGLES: u16 = 2;
/// `gBattlerAttacker` for the player's battler.
const PLAYER_BATTLER_INDEX: u16 = 0;

/// Upstream's `IsBattlerModernFatefulEncounter` for the player's battler
/// (`battle_util.c:3913`-`:3921`): every species but Mew and Deoxys counts as
/// fateful, those two only with the stored bit.
fn is_fateful_encounter(mon: &BattlePokemon) -> bool {
    !matches!(mon.species(), MEW | DEOXYS) || mon.is_modern_fateful_encounter()
}

/// Runs `IsMonDisobedient` for the player's active Pokémon, whose chosen
/// action sits in `chosen_slot` (`gCurrMovePos`; `None` for a forced
/// Struggle).
pub(crate) fn check(
    player: &PlayerObedience,
    mon: &BattlePokemon,
    current_move: MoveId,
    chosen_slot: Option<usize>,
    rng: &mut impl BattleRng,
) -> Obedience {
    let Some(limit) = player.limit_for(mon) else {
        return Obedience::Obeys;
    };
    let level = u32::from(mon.level());
    if level <= limit {
        return Obedience::Obeys;
    }
    let first = u32::from(rng.next_u16() & 255);
    if ((level + limit) * first) >> 8 < limit {
        return Obedience::Obeys;
    }
    if mon.status1().is_asleep() && matches!(current_move, MoveId::SNORE | MoveId::SLEEP_TALK) {
        return Obedience::IgnoresWhileAsleep;
    }
    let second = u32::from(rng.next_u16() & 255);
    if ((level + limit) * second) >> 8 < limit {
        // `battle_util.c:3975`-`:3998`.
        let unusable = unusable_slots(mon, chosen_slot);
        if unusable == ALL_MOVES_MASK {
            return Obedience::Loafs(LoafMessage::from_roll(rng.next_u16()));
        }
        let slot = loop {
            let slot = usize::from(rng.next_u16() % MAX_MON_MOVES_DRAW);
            if unusable & (1 << slot) == 0 {
                break slot;
            }
        };
        return Obedience::UsesInstead { slot };
    }
    let excess = level - limit;
    let third = u32::from(rng.next_u16() & 255);
    // The Uproar scan (`battle_util.c:4009`-`:4013`) finds nothing: the
    // engine has no Uproar state, so a nap is never blocked by it.
    if third < excess
        && mon.status1() == Status1::Healthy
        && mon.ability() != INSOMNIA
        && mon.ability() != VITAL_SPIRIT
    {
        return Obedience::Naps;
    }
    // Signed in upstream: a nap blocked by status or ability goes negative
    // and so falls into the self-hit.
    if i64::from(third) - i64::from(excess) < i64::from(excess) {
        return Obedience::HurtsItself;
    }
    Obedience::Loafs(LoafMessage::from_roll(rng.next_u16()))
}
