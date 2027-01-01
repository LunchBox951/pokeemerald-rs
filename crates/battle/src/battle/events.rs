//! Ordered, caller-visible results from battle turns and move-learning decisions.

use std::error::Error;
use std::fmt;

use assets::items::ItemId;
use assets::{AbilityId, Effectiveness, MoveId, SpeciesId, Type};

use crate::error::BattleError;
use crate::stat_change::ChangedStat;
use crate::stat_stage::StatStage;
use crate::status1::Status1;

use super::BattleOutcome;

/// An observable battle result.
///
/// Events are returned in occurrence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BattleEvent {
    /// The player attempted to leave a wild battle.
    ///
    /// This is the first event for a run action. Success is immediately followed
    /// by [`BattleEvent::Ended`] with [`BattleOutcome::PlayerRan`]; after failure,
    /// the opponent may act.
    RunAttempt {
        /// Whether the player made the attempt. Currently always `true`.
        by_player: bool,
        /// Whether the attempt ended the battle.
        success: bool,
    },
    /// A move missed its target.
    Missed {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that missed.
        move_id: MoveId,
    },
    /// A selected move could not execute because its slot had no PP; the turn continues.
    FailedNoPp {
        /// Whether the player selected the move. Currently always `false`.
        by_player: bool,
        /// The move with no PP remaining.
        move_id: MoveId,
    },
    /// A sleeping battler's remaining duration survived this action's
    /// decrement, cancelling its chosen move before any PP was spent
    /// (`CANCELER_ASLEEP`, `src/battle_util.c:2015`-`:2057`).
    ///
    /// This precedes the Truant, confusion and paralysis cancellers, which do
    /// not run for the action. A Snore whose user is still asleep is exempt
    /// (`:2038`): it reports the same message from its script
    /// (`BattleScript_SnoreIsAsleep`) after those cancellers and the obedience
    /// gate, immediately before its [`BattleEvent::UsedMove`], and then runs.
    FastAsleep {
        /// Whether the player's battler is asleep.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// A Truant holder loafed on its off turn, cancelling its chosen move
    /// before any PP was spent (`CANCELER_TRUANT`,
    /// `src/battle_util.c:2086`-`:2097`).
    ///
    /// Sleep is checked first; the confusion and paralysis cancellers and
    /// every later draw do not run for the action.
    LoafingAround {
        /// Whether the player's battler loafed.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// A flinched battler lost its action: `CANCELER_FLINCH` consumed the
    /// flag and cancelled the chosen move before any PP was spent
    /// (`BattleScript_MoveUsedFlinched`, `src/battle_util.c:2110`-`:2121`;
    /// `STRINGID_PKMNFLINCHED`).
    ///
    /// Sleep, freeze and Truant are checked first; the confusion and
    /// paralysis cancellers and every later draw do not run for the action.
    /// `by_player` names the cancelled battler and `move_id` its cancelled
    /// move, not the move that caused the flinch.
    Flinched {
        /// Whether the player's battler flinched.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// A sleeping battler's duration reached zero this action, so it woke
    /// and its chosen move proceeds through the remaining cancellers
    /// (`BattleScript_MoveUsedWokeUp`, `src/battle_util.c:2045`-`:2053`).
    WokeUp {
        /// Whether the player's battler woke.
        by_player: bool,
    },
    /// A frozen battler's canceller draw kept it frozen and its chosen move
    /// is not a thaw-hit move, so the move was cancelled before any PP was
    /// spent (`BattleScript_MoveUsedIsFrozen`,
    /// `src/battle_util.c:2059`-`:2083`).
    ///
    /// This follows the sleep canceller and precedes the confusion and
    /// paralysis cancellers, which do not run for the action.
    FrozenSolid {
        /// Whether the player's battler is frozen.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// A frozen battler thawed on its canceller draw
    /// (`BattleScript_MoveUsedUnfroze`, `src/battle_util.c:2073`-`:2079`),
    /// and its chosen move proceeds through the remaining cancellers.
    Thawed {
        /// Whether the player's battler thawed.
        by_player: bool,
    },
    /// A frozen battler's thaw-hit move thawed it after the confusion and
    /// paralysis cancellers let the move proceed, without a second draw
    /// (`CANCELER_THAW`, `src/battle_util.c:2250`-`:2262`).
    ThawedByMove {
        /// Whether the player's battler thawed.
        by_player: bool,
        /// The thaw-hit move that thawed it.
        move_id: MoveId,
    },
    /// A confused battler's duration reached zero this action, ending
    /// confusion before the paralysis draw and PP handling run
    /// (`CANCELER_CONFUSED`, `src/battle_util.c:2157`-`:2187`).
    ///
    /// This precedes [`BattleEvent::FullyParalyzed`] when both fire for the
    /// same action.
    SnappedOutOfConfusion {
        /// Whether the player's battler snapped out.
        by_player: bool,
    },
    /// A confusion duration that remained active after this action's
    /// decrement was announced, ahead of the coin draw that decides between
    /// a self-hit and the chosen move (`CANCELER_CONFUSED`'s still-active
    /// branch, `src/battle_util.c:2157`-`:2187`).
    ///
    /// This precedes either [`BattleEvent::ConfusionSelfHit`] or, when the
    /// chosen move proceeds instead, the same action's paralysis draw and PP
    /// handling.
    Confused {
        /// Whether the player's battler is confused.
        by_player: bool,
    },
    /// Confusion's coin draw cancelled the chosen move for a self-hit, after
    /// [`BattleEvent::Confused`] and before any resulting
    /// [`BattleEvent::Fainted`]. No PP is spent, and the paralysis draw does
    /// not run for this action.
    ConfusionSelfHit {
        /// Whether the player's battler hurt itself.
        by_player: bool,
        /// HP removed from that battler, capped at its HP before the hit.
        damage: u32,
    },
    /// A traded Pokémon above its obedience limit ignored the order and
    /// loafed (`IsMonDisobedient`, `src/battle_util.c:4030`-`:4035`). No PP
    /// is spent.
    Disobeyed {
        /// The loaf text drawn.
        message: crate::obedience::LoafMessage,
    },
    /// A traded Pokémon above its obedience limit ignored the order and is
    /// about to use another of its moves instead (`src/battle_util.c:3985`-
    /// `:3997`; `BattleScript_IgnoresAndUsesRandomMove`). The
    /// [`BattleEvent::UsedMove`] that follows names that move, whose PP is
    /// spent in place of the chosen move's.
    IgnoredOrders,
    /// A traded Pokémon above its obedience limit, asleep, ignored an order to
    /// use Snore or Sleep Talk (`src/battle_util.c:3967`-`:3971`;
    /// `BattleScript_IgnoresWhileAsleep`). The action ends there: no PP is
    /// spent and no other move runs.
    IgnoredOrdersWhileAsleep,
    /// A traded Pokémon above its obedience limit ignored the order and fell
    /// asleep for the ordinary two-to-five turn duration
    /// (`src/battle_util.c:4004`-`:4016`; `BattleScript_IgnoresAndFallsAsleep`).
    /// No PP is spent.
    DisobedientNap,
    /// A disobedient player Pokémon hurt itself instead of acting
    /// (`src/battle_util.c:4020`-`:4027`). No PP is spent.
    DisobedientSelfHit {
        /// Whether the player's battler hurt itself.
        by_player: bool,
        /// HP removed from that battler, capped at its HP before the hit.
        damage: u32,
    },
    /// A paralysed battler's full-paralysis draw cancelled its chosen move
    /// before any PP was spent.
    FullyParalyzed {
        /// Whether the player's battler was cancelled.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// An infatuated battler's action reached `CANCELER_IN_LOVE`
    /// (`BattleScript_MoveUsedIsInLove`, `data/battle_scripts_1.s:3840`-
    /// `:3844`), which announces the infatuation on either coin outcome. The
    /// battler is in love with the opposing battler, the only one that can
    /// have attracted it in singles. It is followed by
    /// [`BattleEvent::ImmobilizedByLove`] or the move's own events, and
    /// precedes the thaw and PP handling.
    InLove {
        /// Whether the player's battler is infatuated and acting.
        by_player: bool,
    },
    /// The infatuation coin cancelled the chosen move before any PP was
    /// spent (`BattleScript_MoveUsedIsInLoveCantAttack`,
    /// `data/battle_scripts_1.s:3846`-`:3849`). It follows
    /// [`BattleEvent::InLove`].
    ImmobilizedByLove {
        /// Whether the player's battler was cancelled.
        by_player: bool,
        /// The move that was never attempted.
        move_id: MoveId,
    },
    /// Attract infatuated its target (`STRINGID_PKMNFELLINLOVE`,
    /// `BattleScript_EffectAttract`, `data/battle_scripts_1.s:1653`). A miss
    /// reports [`BattleEvent::Missed`], a gender or reapplication failure
    /// [`BattleEvent::ButItFailed`], and an Oblivious target
    /// [`BattleEvent::ObliviousPreventsAttraction`], instead.
    Infatuated {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that infatuated the target.
        move_id: MoveId,
    },
    /// Attract's target prevented the attraction with Oblivious
    /// (`BattleScript_ObliviousPreventsAttraction`,
    /// `data/battle_scripts_1.s:4140`-`:4144`).
    ObliviousPreventsAttraction {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that was prevented.
        move_id: MoveId,
    },
    /// A move connected, but the target's typing made it ineffective. An
    /// absorbing ability already at full HP reports
    /// [`BattleEvent::AbsorbMadeMoveUseless`] instead.
    NoEffect {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that had no effect.
        move_id: MoveId,
    },
    /// `Cmd_typecalc`'s Levitate branch (`battle_script_commands.c:1375-1383`).
    LevitateBlocked {
        /// Whether the player used the move.
        by_player: bool,
        /// The Ground move Levitate blocked.
        move_id: MoveId,
    },
    /// `Cmd_typecalc`'s Wonder Guard branch (`battle_script_commands.c:1409-1418`):
    /// a powered move that was not strictly super effective was blocked.
    WonderGuardBlocked {
        /// Whether the player used the move.
        by_player: bool,
        /// The move Wonder Guard blocked.
        move_id: MoveId,
    },
    /// Volt Absorb or Water Absorb healed the target instead of the move
    /// hitting (`BattleScript_MoveHPDrain`).
    AbilityHealed {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability absorbed.
        move_id: MoveId,
        /// HP the target actually regained.
        healed: u32,
        /// The target's absorbing ability (`gLastUsedAbility`).
        ability: AbilityId,
    },
    /// Flash Fire absorbed a Fire move (`BattleScript_FlashFireBoost`).
    FlashFireAbsorbed {
        /// Whether the player used the move.
        by_player: bool,
        /// The Fire move Flash Fire absorbed.
        move_id: MoveId,
        /// Whether this activation latched the boost; later ones cancel the
        /// move without boosting (`B_MSG_FLASH_FIRE_NO_BOOST`).
        boosted: bool,
    },
    /// A move connected. A False Swipe that connects with a target at one HP
    /// removes none (`damage` is zero).
    Hit {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that dealt damage.
        move_id: MoveId,
        /// HP removed from the target, capped at its HP before the hit (and at
        /// one HP fewer for False Swipe).
        damage: u32,
        /// Whether the hit was critical.
        is_critical: bool,
    },
    /// The certain recoil of Struggle, Take Down, Submission (a quarter of the
    /// HP lost, `MOVE_EFFECT_RECOIL_25`), Double-Edge or Volt Tackle (a third,
    /// `MOVE_EFFECT_RECOIL_33`), after its [`BattleEvent::Hit`] and before
    /// either battler's [`BattleEvent::Fainted`]
    /// (`data/battle_scripts_1.s:897-901`, `:2567-2569`, `:3938-3949`). A Rock
    /// Head user emits none except for Struggle. A disobedient battler's
    /// replacement move inherits the recoil of the Take Down, Submission,
    /// Double-Edge or Volt Tackle it replaced unless it prepares an effect of
    /// its own, and then emits this event for the replacement move.
    Recoil {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that executed and dealt the damage the recoil is taken
        /// from: Struggle, Take Down, Submission, Double-Edge or Volt Tackle,
        /// or any damaging move that replaced one of the last four under
        /// disobedience.
        move_id: MoveId,
        /// HP removed from the user, capped at its HP before the recoil.
        damage: u32,
    },
    /// A battler's HP reached zero, after the event that caused it.
    Fainted {
        /// Whether the player's battler fainted.
        by_player: bool,
    },
    /// A draining move reported its drain result after its [`BattleEvent::Hit`].
    Drained {
        /// Whether the player used the move.
        by_player: bool,
        /// The draining move.
        move_id: MoveId,
        /// HP restored to the user, capped by its maximum HP and zero at full HP.
        healed: u32,
    },
    /// Liquid Ooze damaged the battler that would have gained drained HP: a
    /// draining move's user after its [`BattleEvent::Hit`], or the seeder
    /// after a [`BattleEvent::SappedByLeechSeed`].
    ///
    /// This replaces [`BattleEvent::Drained`] or
    /// [`BattleEvent::LeechSeedHealed`] and precedes any resulting
    /// [`BattleEvent::Fainted`] event.
    LiquidOoze {
        /// Whether the player's battler took the damage.
        by_player: bool,
        /// The draining move, [`MoveId::LEECH_SEED`] for a seed.
        move_id: MoveId,
        /// HP removed from that battler, capped at its HP before the damage.
        damage: u32,
    },
    /// The number of hits completed by a multi-hit move.
    ///
    /// This follows the move's per-hit [`BattleEvent::Hit`] events and is absent
    /// when the move had no effect.
    MultiHit {
        /// Whether the player used the move.
        by_player: bool,
        /// The multi-hit move.
        move_id: MoveId,
        /// Hits that landed before the loop completed or the target fainted.
        hits: u8,
    },
    /// A move completed with the "nothing happened" result.
    NothingHappened {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that produced the result.
        move_id: MoveId,
    },
    /// A move gave its user the Focus Energy effect.
    GettingPumped {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that applied the effect.
        move_id: MoveId,
    },
    /// A move failed without applying its effect.
    ButItFailed {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that failed.
        move_id: MoveId,
    },
    /// Yawn left its target drowsy (`STRINGID_PKMNWASMADEDROWSY`,
    /// `BattleScript_EffectYawn`, `data/battle_scripts_1.s:2451`-`:2473`).
    /// Sleep follows at the end of the target's second turn tick unless a
    /// status or sleep-preventing ability intervenes, with no further event.
    MadeDrowsy {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that applied the effect.
        move_id: MoveId,
    },
    /// A restore-HP or Soft-Boiled move healed its user (`STRINGID_PKMNREGAINEDHEALTH`,
    /// `BattleScript_EffectRestoreHp`, `data/battle_scripts_1.s:672`-`:684`;
    /// `BattleScript_EffectSoftboiled`, `:2027`-`:2040`).
    RegainedHealth {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that healed.
        move_id: MoveId,
        /// HP the user actually regained, after the cap at maximum HP.
        healed: u32,
    },
    /// A restore-HP or Soft-Boiled move found its user at maximum HP and healed nothing
    /// (`STRINGID_PKMNHPFULL`, `BattleScript_AlreadyAtFullHp`,
    /// `data/battle_scripts_1.s:2042`-`:2046`). The move still spent its PP.
    HpAlreadyFull {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that failed to heal.
        move_id: MoveId,
    },
    /// Haze reset both battlers' stages (`STRINGID_STATCHANGESGONE`,
    /// `data/battle_scripts_1.s:562`-`:571`), even when none had changed.
    StatChangesEliminated {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that reset the stages.
        move_id: MoveId,
    },
    /// Refresh cleared its user's burn, paralysis, poison or bad poison
    /// (`STRINGID_PKMNSTATUSNORMAL`, `BattleScript_EffectRefresh`,
    /// `data/battle_scripts_1.s:2520`-`:2530`). Any other primary status fails
    /// with [`BattleEvent::ButItFailed`] instead.
    StatusNormal {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that cured the status.
        move_id: MoveId,
    },
    /// Psych Up copied the target's stat stages onto its user
    /// (`STRINGID_PKMNCOPIEDSTATCHANGES`, `BattleScript_EffectPsychUp`,
    /// `data/battle_scripts_1.s:1790`-`:1799`; `Cmd_copyfoestats`,
    /// `src/battle_script_commands.c:8809`-`:8819`). One event covers all
    /// seven stats; the move never fails and prints no per-stat message.
    CopiedStatChanges {
        /// Whether the player used the move; the user is the one that copied.
        by_player: bool,
        /// The move that copied the stages.
        move_id: MoveId,
    },
    /// Spite took PP from the slot of the target's last chosen move
    /// (`STRINGID_PKMNREDUCEDPP`, `BattleScript_EffectSpite`,
    /// `data/battle_scripts_1.s:1349`-`:1359`; `Cmd_tryspiteppreduce`,
    /// `src/battle_script_commands.c:8318`-`:8368`). A miss reports
    /// [`BattleEvent::Missed`], and a target with no usable history or PP
    /// [`BattleEvent::ButItFailed`], instead.
    PpReduced {
        /// Whether the player used the move; the target is the other side.
        by_player: bool,
        /// The move that reduced the PP.
        move_id: MoveId,
        /// The target's move that lost PP.
        reduced_move: MoveId,
        /// The PP actually removed, after the cap by what the slot held.
        amount: u8,
    },
    /// One battler's HP after Pain Split (`BattleScript_EffectPainSplit`,
    /// `data/battle_scripts_1.s:1239`-`:1255`; `Cmd_painsplitdmgcalc`,
    /// `src/battle_script_commands.c:8049`-`:8071`). The move reports two of
    /// these in script order, the user's first, even when an HP is unchanged;
    /// `STRINGID_SHAREDPAIN` follows the second. The change is not move
    /// damage, so no hit, contact-ability or Color Change event accompanies it.
    PainSplitHpChanged {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that split the HP.
        move_id: MoveId,
        /// Whether the player's battler is the one whose HP this reports.
        battler_is_player: bool,
        /// That battler's HP before the exchange.
        hp_before: u32,
        /// That battler's HP after its own maximum capped the shared value.
        hp_after: u32,
    },
    /// The target's Insomnia or Vital Spirit made Yawn ineffective
    /// (`STRINGID_PKMNSXMADEITINEFFECTIVE`,
    /// `BattleScript_PrintBankAbilityMadeIneffective`,
    /// `data/battle_scripts_1.s:2455`-`:2456`, `:2467`-`:2473`). The script
    /// checks the ability before any status, so it wins over an existing
    /// status or drowsiness, which fail with [`BattleEvent::ButItFailed`].
    YawnAbilityProtected {
        /// Whether the player used the move; the ability belongs to the other
        /// side.
        by_player: bool,
        /// The move that was made ineffective.
        move_id: MoveId,
        /// The target's ability that prevented the drowsiness.
        ability: AbilityId,
    },
    /// Yawn's drowsiness expired and the battler fell asleep
    /// (`STRINGID_PKMNFELLASLEEP`, `BattleScript_YawnMakesAsleep`,
    /// `data/battle_scripts_1.s:3878`-`:3885`; `ENDTURN_YAWN`,
    /// `src/battle_util.c:1753`-`:1771`). Refused expiry emits nothing.
    FellAsleepFromYawn {
        /// Whether the player's battler fell asleep.
        by_player: bool,
    },
    /// A direct sleep move put its target to sleep (`BattleScript_EffectSleep`,
    /// `data/battle_scripts_1.s:284`-`:298`; `STRINGID_PKMNFELLASLEEP`).
    SleepInflicted {
        /// Whether the player used the move; the target is the other side.
        by_player: bool,
        /// The sleep move.
        move_id: MoveId,
    },
    /// A direct sleep move's target was already asleep, so no accuracy or
    /// duration draw occurred (`BattleScript_AlreadyAsleep`,
    /// `data/battle_scripts_1.s:300`-`:306`; `STRINGID_PKMNALREADYASLEEP`).
    AlreadyAsleep {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the sleeping battler.
        move_id: MoveId,
    },
    /// The target's Insomnia or Vital Spirit stayed it awake against a direct
    /// sleep move (`Cmd_jumpifcantmakeasleep`,
    /// `src/battle_script_commands.c:6837`-`:6841`;
    /// `BattleScript_CantMakeAsleep`, `STRINGID_PKMNSTAYEDAWAKEUSING`). It is
    /// checked after an existing sleep and before any other primary status,
    /// and draws nothing.
    SleepAbilityProtected {
        /// Whether the player used the move; the ability belongs to the other
        /// side.
        by_player: bool,
        /// The move that was made ineffective.
        move_id: MoveId,
        /// The target's ability that kept it awake.
        ability: AbilityId,
    },
    /// Foresight or Odor Sleuth identified its target
    /// (`BattleScript_EffectForesight`, `data/battle_scripts_1.s:1555`-`:1565`;
    /// `STRINGID_PKMNIDENTIFIED`). Printed on every landed use, including a
    /// repeat on an already identified target.
    Identified {
        /// Whether the player used the move; the target is the other side.
        by_player: bool,
        /// The identifying move.
        move_id: MoveId,
    },
    /// A move started or refreshed its user's Charge effect.
    ChargingPower {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that applied the effect.
        move_id: MoveId,
    },
    /// Mud Sport set its user's flag: Electric moves are now weakened while
    /// either active battler carries it (`gSportsUsedStringIds`,
    /// `src/battle_message.c:1126`-`:1129`). A repeat by the same user is
    /// [`BattleEvent::ButItFailed`] instead.
    ElectricityWeakened {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that set the flag.
        move_id: MoveId,
    },
    /// The wild opponent fled, immediately before the battle ends.
    WildFled,
    /// A move lowered its target's stat stage.
    StatFell {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that lowered the stat.
        move_id: MoveId,
        /// The target stat.
        stat: ChangedStat,
        /// The target's resulting stage.
        new_stage: StatStage,
        /// The requested drop, which may exceed the actual clamped change.
        magnitude: u8,
    },
    /// A move lowered its own user's stat stage, as Overheat and Psycho Boost
    /// do with `BattleScript_SAtkDown2` (`data/battle_scripts_1.s:3698`-`:3707`).
    ///
    /// Distinct from [`BattleEvent::StatFell`], which names the move's
    /// target. A user already at its minimum stage reports nothing, because
    /// the script skips its message there.
    UserStatFell {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that lowered the stat.
        move_id: MoveId,
        /// The user's affected stat.
        stat: ChangedStat,
        /// The user's resulting stage.
        new_stage: StatStage,
        /// The requested drop, which may exceed the actual clamped change.
        magnitude: u8,
    },
    /// A move could not lower a target stat already at its minimum stage.
    StatWontGoLower {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the stat.
        move_id: MoveId,
        /// The target stat.
        stat: ChangedStat,
    },
    /// A target's ability prevented a move from lowering its stat stage.
    StatLossPrevented {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the stat.
        move_id: MoveId,
        /// The target stat.
        stat: ChangedStat,
        /// The ability that prevented the change.
        ability: AbilityId,
    },
    /// A sound move exited through `BattleScript_SoundproofProtected`
    /// (`data/battle_scripts_1.s:4158`-`:4164`): the target's
    /// [`AbilityId::SOUNDPROOF`] blocked the move itself, not a named stat
    /// drop.
    SoundproofProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move Soundproof blocked.
        move_id: MoveId,
    },
    /// A move raised its user's stat stage.
    StatRose {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that raised the stat.
        move_id: MoveId,
        /// The user's affected stat.
        stat: ChangedStat,
        /// The user's resulting stage.
        new_stage: StatStage,
        /// The requested rise, which may exceed the actual clamped change.
        magnitude: u8,
    },
    /// A move could not raise a user stat already at its maximum stage.
    ///
    /// Ancient Power's and Silver Wind's secondary reports it for each maxed
    /// stat, in stat order among that proc's other rises.
    StatWontGoHigher {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the stat.
        move_id: MoveId,
        /// The user's affected stat.
        stat: ChangedStat,
    },
    /// A move inflicted [`crate::status1::Status1::Paralysed`] on its target.
    Paralyzed {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that inflicted paralysis.
        move_id: MoveId,
    },
    /// A move's target already carried [`crate::status1::Status1::Paralysed`],
    /// so no accuracy draw occurred.
    AlreadyParalyzed {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the already-paralysed battler.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::LIMBER`] blocked a paralysis. A primary
    /// paralysis move exits through `BattleScript_LimberProtected`
    /// (`data/battle_scripts_1.s:1034`-`:1038`) before `typecalc` or the
    /// accuracy draw. A certain paralysis secondary (Zap Cannon, or a doubled
    /// chance of 100 or more) reports the same prevention after its hit
    /// landed and dealt damage, and only for a target that survived it
    /// (`src/battle_script_commands.c:2395`-`:2412`).
    LimberProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability blocked.
        move_id: MoveId,
    },
    /// A [`BattleEvent::Paralyzed`] target's Synchronize reflected the status
    /// at move end, and the original attacker's [`AbilityId::LIMBER`] blocked
    /// the reflection
    /// (`src/battle_util.c:2971`-`:2984`, `src/battle_script_commands.c:2395`-`:2415`).
    ///
    /// This follows the [`BattleEvent::Paralyzed`] event it reflects.
    SynchronizeLimberProtected {
        /// Whether the player used the paralysing move.
        by_player: bool,
        /// The move whose paralysis was reflected.
        move_id: MoveId,
    },
    /// A direct poison move's target already carried either poison, so no
    /// accuracy draw occurred (`BattleScript_AlreadyPoisoned`,
    /// `data/battle_scripts_1.s:707-712`; `STRINGID_PKMNALREADYPOISONED`).
    AlreadyPoisoned {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the already-poisoned battler.
        move_id: MoveId,
    },
    /// A direct poison move exited through its Immunity guard
    /// (`BattleScript_ImmunityProtected`, `data/battle_scripts_1.s:713-718`;
    /// `STRINGID_PKMNPREVENTSPOISONINGWITH`): the target's
    /// [`AbilityId::IMMUNITY`] blocked the move before the accuracy draw.
    ImmunityProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability blocked.
        move_id: MoveId,
    },
    /// A certain flinch (Fake Out) was refused by the surviving target's
    /// [`AbilityId::INNER_FOCUS`] (`BattleScript_FlinchPrevention`,
    /// `data/battle_scripts_1.s:4146`-`:4150`; `STRINGID_PKMNSXPREVENTSFLINCHING`).
    ///
    /// A chance-based flinch never reports it: without `primary` or `certain`
    /// `SetMoveEffect` skips the effect silently
    /// (`src/battle_script_commands.c:2547`-`:2559`).
    InnerFocusProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move whose flinch the ability refused.
        move_id: MoveId,
    },
    /// A [`BattleEvent::Paralyzed`] target's Synchronize reflected the status
    /// back onto the original attacker at move end
    /// (`MOVEEND_SYNCHRONIZE_TARGET`, `src/battle_util.c:2971`-`:2984`).
    ///
    /// This follows the [`BattleEvent::Paralyzed`] event it reflects and
    /// consumes no RNG: the reflection re-enters `SetMoveEffect` without
    /// `typecalc` or `accuracycheck`.
    ParalyzedBySynchronize {
        /// Whether the player used the paralysing move.
        by_player: bool,
        /// The move whose paralysis was reflected.
        move_id: MoveId,
    },
    /// `STRINGID_PKMNWASPOISONED` (`data/battle_scripts_1.s:319-321`).
    Poisoned {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that inflicted poison.
        move_id: MoveId,
    },
    /// A direct burn move's target was already burned, so no accuracy draw
    /// occurred (`BattleScript_AlreadyBurned`, `data/battle_scripts_1.s:2197`-
    /// `:2202`; `STRINGID_PKMNALREADYHASBURN`).
    AlreadyBurned {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the already-burned battler.
        move_id: MoveId,
    },
    /// A direct burn move exited through its Water Veil guard
    /// (`BattleScript_WaterVeilPrevents`, `data/battle_scripts_1.s:2191`-
    /// `:2195`; `STRINGID_PKMNSXPREVENTSBURNS`): the target's
    /// [`AbilityId::WATER_VEIL`] blocked the move before the accuracy draw.
    WaterVeilProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability blocked.
        move_id: MoveId,
    },
    /// A burn a direct burn move put on a Synchronize holder was reflected
    /// onto the original attacker (`MOVEEND_SYNCHRONIZE_TARGET`,
    /// `battle_util.c:2971`-`:2986`). It follows the [`BattleEvent::Burned`]
    /// event it reflects and consumes no RNG.
    BurnedBySynchronize {
        /// Whether the player used the burn move and so was burned.
        by_player: bool,
        /// The burn move.
        move_id: MoveId,
    },
    /// A reflected burn (see [`BattleEvent::BurnedBySynchronize`]) was blocked
    /// by the original attacker's Water Veil
    /// (`BattleScript_BRNPrevention`, `battle_script_commands.c:2341`-`:2360`).
    SynchronizeWaterVeilProtected {
        /// Whether the player used the burn move and so was protected.
        by_player: bool,
        /// The burn move.
        move_id: MoveId,
    },
    /// A reflected burn (see [`BattleEvent::BurnedBySynchronize`]) was blocked
    /// by the original attacker's Fire typing
    /// (`battle_script_commands.c:2361`-`:2370`).
    SynchronizeFireTypeProtected {
        /// Whether the player used the burn move and so was protected.
        by_player: bool,
        /// The burn move.
        move_id: MoveId,
    },
    /// A burn inflicted [`crate::status1::Status1::Burned`]: a burn secondary
    /// (`BattleScript_MoveEffectBurn`, `data/battle_scripts_1.s:3893`-`:3897`)
    /// or a direct burn move (`BattleScript_EffectWillOWisp`,
    /// `data/battle_scripts_1.s:2174`-`:2189`); `STRINGID_PKMNWASBURNED`
    /// through `gGotBurnedStringIds`.
    Burned {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that inflicted the burn.
        move_id: MoveId,
    },
    /// A Fire move thawed a frozen target that survived its damage
    /// (`MOVEEND_DEFROST`, `battle_script_commands.c:4257`-`:4272`;
    /// `BattleScript_DefrostedViaFireMove`, `data/battle_scripts_1.s:3767`-`:3771`,
    /// `STRINGID_PKMNWASDEFROSTED`). It consumes no RNG and precedes the
    /// target's Synchronize and contact abilities.
    TargetDefrosted {
        /// Whether the player used the Fire move; the thawed battler is its
        /// target.
        by_player: bool,
        /// The Fire move that thawed the target.
        move_id: MoveId,
    },
    /// `SmellingSalt` cured a paralysed target that survived the hit
    /// (`MOVE_EFFECT_REMOVE_PARALYSIS`, `battle_script_commands.c:2822`-`:2838`;
    /// `BattleScript_TargetPRLZHeal`, `data/battle_scripts_1.s:3863`-`:3867`,
    /// `STRINGID_PKMNHEALEDPARALYSIS`). It follows the move's
    /// [`BattleEvent::Hit`] and any [`BattleEvent::TypeEffectiveness`], precedes
    /// the target's faint check, and consumes no RNG.
    TargetParalysisCured {
        /// Whether the player used `SmellingSalt`; the cured battler is its
        /// target.
        by_player: bool,
        /// The move that cured the target.
        move_id: MoveId,
    },
    /// A [`BattleEvent::Poisoned`] target's Synchronize reflected the status
    /// back onto the original attacker after the target's own faint settlement
    /// (`MOVEEND_SYNCHRONIZE_TARGET`, `battle_util.c:2971`-`:2986`;
    /// `data/battle_scripts_1.s:265`-`:267`).
    ///
    /// This follows the [`BattleEvent::Poisoned`] event it reflects and
    /// consumes no RNG: the reflection re-enters `SetMoveEffect` without
    /// `typecalc` or `accuracycheck`.
    PoisonedBySynchronize {
        /// Whether the player used the poisoning move.
        by_player: bool,
        /// The move whose poison was reflected.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::STATIC`] paralysed the attacker after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_STATIC`,
    /// `battle_util.c:2821`-`:2835`).
    ///
    /// The roll is one `Random() % 3` draw taken after the target's faint
    /// settlement, whether or not the holder survived the hit; only a zero
    /// roll on a healthy attacker emits this event.
    ParalyzedByStatic {
        /// Whether the player used the contact move and so was paralysed.
        by_player: bool,
        /// The contact move that triggered Static.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::ROUGH_SKIN`] hurt the attacker after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_ROUGH_SKIN`,
    /// `battle_util.c:2767`-`:2780`; `BattleScript_RoughSkinActivates`,
    /// `data/battle_scripts_1.s:4184`).
    ///
    /// The damage is a sixteenth of the attacker's maximum HP, at least one and
    /// at most its remaining HP, whether or not the holder survived the hit.
    /// No RNG is consumed. A [`BattleEvent::Fainted`] for the attacker follows
    /// when the damage knocks it out.
    RoughSkinDamage {
        /// Whether the player used the contact move and so lost the HP.
        by_player: bool,
        /// The contact move that triggered Rough Skin.
        move_id: MoveId,
        /// HP the attacker actually lost.
        damage: u32,
    },
    /// A contact ability's paralysis on the attacker (a
    /// [`BattleEvent::ParalyzedByStatic`] or [`BattleEvent::ParalyzedByEffectSpore`])
    /// was reflected by the attacker's own Synchronize onto the surviving
    /// holder (`MOVEEND_SYNCHRONIZE_ATTACKER`, `battle_script_commands.c:4291`-
    /// `:4294`; `ABILITYEFFECT_ATK_SYNCHRONIZE`, `battle_util.c:2987`-`:3001`).
    ///
    /// This follows the contact ability's own paralysis event and consumes no RNG.
    ParalyzedByAttackerSynchronize {
        /// Whether the player used the contact move; the opposing holder is
        /// the battler paralysed.
        by_player: bool,
        /// The contact move that triggered the holder's ability.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::EFFECT_SPORE`] put the attacker to sleep after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_EFFECT_SPORE`,
    /// `battle_util.c:2782`-`:2804`; `STATUS1_SLEEP`,
    /// `battle_script_commands.c:2273`-`:2298`, `:2480`-`:2487`).
    ///
    /// Spent draws, in order: the `Random() % 10` chance, each `Random() & 3`
    /// selector until a nonzero one picks sleep, then the sleep duration;
    /// only an attacker with no primary status and neither Insomnia nor Vital
    /// Spirit reaches the duration draw and this event. A holder that
    /// fainted to the hit still triggers it, after its [`BattleEvent::Fainted`].
    AsleepByEffectSpore {
        /// Whether the player used the contact move and so fell asleep.
        by_player: bool,
        /// The contact move that triggered Effect Spore.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::EFFECT_SPORE`] poisoned the attacker after a
    /// damaging contact hit (`ABILITY_EFFECT_SPORE`, `battle_util.c:2782`-
    /// `:2804`; `STATUS1_POISON`, `battle_script_commands.c:2299`-`:2340`).
    ///
    /// Spent draws, in order: the `Random() % 10` chance, then each
    /// `Random() & 3` selector until a nonzero one picks poison. A Poison or
    /// Steel type, an existing primary status and Immunity keep the attacker
    /// unchanged and emit nothing.
    PoisonedByEffectSpore {
        /// Whether the player used the contact move and so was poisoned.
        by_player: bool,
        /// The contact move that triggered Effect Spore.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::EFFECT_SPORE`] paralysed the attacker after a
    /// damaging contact hit (`ABILITY_EFFECT_SPORE`, `battle_util.c:2782`-
    /// `:2804`; `STATUS1_PARALYSIS`, `battle_script_commands.c:2395`-`:2424`).
    ///
    /// Spent draws, in order: the `Random() % 10` chance, then each
    /// `Random() & 3` selector until a nonzero one picks the burn effect
    /// upstream replaces with paralysis. Limber and an existing primary
    /// status keep the attacker unchanged and emit nothing.
    ParalyzedByEffectSpore {
        /// Whether the player used the contact move and so was paralysed.
        by_player: bool,
        /// The contact move that triggered Effect Spore.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::CUTE_CHARM`] infatuated the attacker after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_CUTE_CHARM`,
    /// `battle_util.c:2851`-`:2870`; `BattleScript_CuteCharmActivates`,
    /// `data/battle_scripts_1.s:4193`-`:4197`).
    ///
    /// The roll is one `Random() % 3` draw spent only when both battlers
    /// survived the hit; only a zero roll on an opposite-gender pair, an
    /// attacker without Oblivious and one not already infatuated emits this
    /// event. The attacker then carries the holder's slot as its
    /// infatuation, exactly as after Attract.
    InfatuatedByCuteCharm {
        /// Whether the player used the contact move and so was infatuated.
        by_player: bool,
        /// The contact move that triggered Cute Charm.
        move_id: MoveId,
    },
    /// The target's [`AbilityId::FLAME_BODY`] burned the attacker after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_FLAME_BODY`,
    /// `battle_util.c:2836`-`:2850`; `STATUS1_BURN`,
    /// `battle_script_commands.c:2341`-`:2379`).
    ///
    /// The roll is one `Random() % 3` draw taken after the target's faint
    /// settlement, whether or not the holder survived the hit; only a zero
    /// roll on an attacker that the burn guards allow emits this event. A
    /// Fire type, Water Veil and an existing primary status keep the attacker
    /// unchanged and emit nothing.
    BurnedByFlameBody {
        /// Whether the player used the contact move and so was burned.
        by_player: bool,
        /// The contact move that triggered Flame Body.
        move_id: MoveId,
    },
    /// A [`BattleEvent::BurnedByFlameBody`] burn on the attacker was reflected
    /// by the attacker's own Synchronize onto the surviving holder
    /// (`MOVEEND_SYNCHRONIZE_ATTACKER`, `battle_script_commands.c:4291`-
    /// `:4294`; `ABILITYEFFECT_ATK_SYNCHRONIZE`, `battle_util.c:2987`-`:3001`).
    ///
    /// This follows the burn event it reflects and consumes no RNG.
    BurnedByAttackerSynchronize {
        /// Whether the player used the contact move; the opposing holder is
        /// the battler burned.
        by_player: bool,
        /// The contact move that triggered Flame Body.
        move_id: MoveId,
    },
    /// An attacker's Synchronize reflected a Flame Body burn (see
    /// [`BattleEvent::BurnedByAttackerSynchronize`]), and the holder's own
    /// Fire typing protected it (`BattleScript_BRNPrevention`,
    /// `battle_script_commands.c:2361`-`:2370`).
    ///
    /// This follows the burn event it reflects.
    AttackerSynchronizeFireTypeProtected {
        /// Whether the player used the contact move; the opposing holder was
        /// the protected battler.
        by_player: bool,
        /// The contact move that triggered Flame Body.
        move_id: MoveId,
    },
    /// The holder's [`AbilityId::COLOR_CHANGE`] changed both of its types to
    /// the type of the damaging move that just hit it and left it standing
    /// (`BattleScript_ColorChangeActivates`, `data/battle_scripts_1.s:4179`-
    /// `:4182`; `battle_util.c:2749`-`:2766`).
    ///
    /// It follows the [`BattleEvent::Hit`] that caused it, so a multi-hit move
    /// emits it between the strikes it affects, and it is absent when the
    /// holder already had that type. No `Random()` call is made.
    TypeChanged {
        /// Whether the player used the damaging move; the holder is the
        /// other side.
        by_player: bool,
        /// The damaging move whose type the holder took.
        move_id: MoveId,
        /// The holder's new type in both slots.
        new_type: Type,
    },
    /// The target's [`AbilityId::POISON_POINT`] poisoned the attacker after a
    /// damaging contact hit (`MOVEEND_ON_DAMAGE_ABILITIES`,
    /// `battle_script_commands.c:4280`; `ABILITY_POISON_POINT`,
    /// `battle_util.c:2806`-`:2818`).
    ///
    /// The roll is one `Random() % 3` draw taken after the target's faint
    /// settlement, whether or not the holder survived the hit; only a zero
    /// roll on an attacker that the poison guards allow emits this event.
    PoisonedByPoisonPoint {
        /// Whether the player used the contact move and so was poisoned.
        by_player: bool,
        /// The contact move that triggered Poison Point.
        move_id: MoveId,
    },
    /// A contact ability's poison on the attacker (a
    /// [`BattleEvent::PoisonedByPoisonPoint`] or [`BattleEvent::PoisonedByEffectSpore`])
    /// was reflected by the attacker's own Synchronize onto the surviving
    /// holder (`MOVEEND_SYNCHRONIZE_ATTACKER`, `battle_script_commands.c:4291`-
    /// `:4294`; `ABILITYEFFECT_ATK_SYNCHRONIZE`, `battle_util.c:2987`-`:3001`).
    ///
    /// This follows the contact ability's own poison event and consumes no RNG.
    PoisonedByAttackerSynchronize {
        /// Whether the player used the contact move; the opposing holder is
        /// the battler poisoned.
        by_player: bool,
        /// The contact move that triggered the holder's ability.
        move_id: MoveId,
    },
    /// An attacker's Synchronize reflected a contact ability's poison (see
    /// [`BattleEvent::PoisonedByAttackerSynchronize`]), and the holder's own
    /// Poison or Steel typing protected it (`BattleScript_PSNPrevention`,
    /// `battle_script_commands.c:2320`-`:2329`).
    ///
    /// This follows the contact ability's own poison event.
    AttackerSynchronizePoisonOrSteelTypeProtected {
        /// Whether the player used the contact move; the opposing holder was
        /// the protected battler.
        by_player: bool,
        /// The contact move that triggered Poison Point.
        move_id: MoveId,
    },
    /// A poison reflection's original attacker was protected by its own
    /// [`AbilityId::IMMUNITY`] (`BattleScript_PSNPrevention`,
    /// `battle_script_commands.c:2300`-`:2319`).
    ///
    /// This follows the [`BattleEvent::Poisoned`] event it reflects.
    SynchronizeImmunityProtected {
        /// Whether the player used the poisoning move.
        by_player: bool,
        /// The move whose poison was reflected.
        move_id: MoveId,
    },
    /// A poison reflection's original attacker was protected by its own
    /// Poison or Steel typing (`BattleScript_PSNPrevention`,
    /// `battle_script_commands.c:2320`-`:2329`).
    ///
    /// This follows the [`BattleEvent::Poisoned`] event it reflects.
    SynchronizePoisonOrSteelTypeProtected {
        /// Whether the player used the poisoning move.
        by_player: bool,
        /// The move whose poison was reflected.
        move_id: MoveId,
    },
    /// A move inflicted a fresh confusion volatile on its target, whether
    /// directly (`BattleScript_EffectConfuse`'s own `seteffectprimary`,
    /// `data/battle_scripts_1.s:918-922`) or through a damaging hit's
    /// trailing chance draw (`EFFECT_CONFUSE_HIT`'s trampoline into the same
    /// `SetMoveEffect` `MOVE_EFFECT_CONFUSION` case,
    /// `src/battle_script_commands.c:2528`-`:2544`).
    ///
    /// This is distinct from [`BattleEvent::Confused`], which announces an
    /// *already*-active duration ahead of that action's own coin draw rather
    /// than a fresh application.
    ConfusionInflicted {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that inflicted confusion.
        move_id: MoveId,
    },
    /// A direct confuse move's target already carried an active confusion
    /// volatile, so no accuracy draw occurred
    /// (`BattleScript_AlreadyConfused`, `data/battle_scripts_1.s:918`-`:922`).
    ///
    /// An on-hit trampoline's own already-confused defender instead lands
    /// silently: the hit still connects, but nothing beyond its own
    /// [`BattleEvent::Hit`] is reported, matching an already-poisoned
    /// defender's identical silent no-land.
    AlreadyConfused {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that targeted the already-confused battler.
        move_id: MoveId,
    },
    /// A direct confuse move exited through `BattleScript_OwnTempoPrevents`
    /// (`data/battle_scripts_1.s:4152`-`:4156`): the target's
    /// [`AbilityId::OWN_TEMPO`] blocked the move before the accuracy draw.
    ///
    /// An on-hit trampoline's own Own-Tempo defender instead lands silently,
    /// the same way an already-confused trampoline target does; see
    /// [`BattleEvent::AlreadyConfused`]'s docs.
    OwnTempoProtected {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability blocked.
        move_id: MoveId,
    },
    /// `STRINGID_PKMNHURTBYPOISON` (`data/battle_scripts_1.s:3736-3737`): the
    /// `ENDTURN_POISON` tick and the `ENDTURN_BAD_POISON` tick, which share
    /// `BattleScript_PoisonTurnDmg`.
    HurtByPoison {
        /// Whether the player's battler was hurt.
        by_player: bool,
        /// HP removed, capped at the battler's HP before the tick.
        damage: u32,
    },
    /// `STRINGID_PKMNHURTBYBURN` (`data/battle_scripts_1.s:3750`-`:3753`): a
    /// burned battler's `ENDTURN_BURN` tick, which follows its
    /// [`BattleEvent::HurtByPoison`] slot (`pokeemerald/src/battle_util.c:1550`-
    /// `:1560`).
    HurtByBurn {
        /// Whether the player's battler was hurt.
        by_player: bool,
        /// HP removed, capped at the battler's HP before the tick.
        damage: u32,
    },
    /// Leech Seed took hold of its target (`STRINGID_PKMNSEEDED`,
    /// `Cmd_setseeded`, `src/battle_script_commands.c:6731`-`:6735`). A miss
    /// or an already-seeded target reports [`BattleEvent::LeechSeedEvaded`],
    /// and a Grass-type target [`BattleEvent::NoEffect`], instead
    /// (`gLeechSeedStringIds`, `src/battle_message.c:960`-`:967`).
    Seeded {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that planted the seed.
        move_id: MoveId,
    },
    /// Leech Seed missed its accuracy check or found its target already
    /// seeded (`B_MSG_LEECH_SEED_MISS`, `Cmd_setseeded`,
    /// `src/battle_script_commands.c:6720`-`:6724`). Unlike
    /// [`BattleEvent::Missed`], this names the target:
    /// `BattleScript_EffectLeechSeed`'s `accuracycheck` jumps to
    /// `BattleScript_DoLeechSeed` on a miss too (`data/battle_scripts_1.s:1163`),
    /// so both failures print `gLeechSeedStringIds`' `STRINGID_PKMNEVADEDATTACK`
    /// (`src/battle_message.c:963`). Marks `MOVE_RESULT_MISSED` like a miss.
    LeechSeedEvaded {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that failed.
        move_id: MoveId,
    },
    /// `STRINGID_PKMNSAPPEDBYLEECHSEED` (`data/battle_scripts_1.s:3265`-
    /// `:3284`): the seeded battler's `ENDTURN_LEECH_SEED` loss, which
    /// precedes its [`BattleEvent::HurtByPoison`] slot
    /// (`pokeemerald/src/battle_util.c:1509`-`:1523`). Always followed by the
    /// seeder's [`BattleEvent::LeechSeedHealed`], or by
    /// [`BattleEvent::LiquidOoze`] when the seeded battler has that ability.
    SappedByLeechSeed {
        /// Whether the player's battler was drained.
        by_player: bool,
        /// HP removed, capped at the battler's HP before the drain.
        damage: u32,
    },
    /// The seeder's share of a [`BattleEvent::SappedByLeechSeed`]: it regains
    /// exactly the HP the seeded battler lost (`copyword gBattleMoveDamage,
    /// gHpDealt`, `data/battle_scripts_1.s:3270`), capped at its maximum HP.
    LeechSeedHealed {
        /// Whether the player's battler was healed.
        by_player: bool,
        /// HP actually gained, zero for a full-HP seeder.
        healed: u32,
    },
    /// `STRINGID_PKMNSITEMRESTOREDHEALTH`,
    /// `BattleScript_ItemHealHP_RemoveItem` (`data/battle_scripts_1.s:4356`-
    /// `:4364`): a living holder at or below half HP regained its item's HP
    /// in the end-turn item pass and consumed the item
    /// (`ItemBattleEffects`' `ITEMEFFECT_NORMAL`,
    /// `pokeemerald/src/battle_util.c:3331`-`:3346`). That pass precedes the
    /// battler's [`BattleEvent::SappedByLeechSeed`] slot
    /// (`:1442`-`:1461`).
    ItemRestoredHealth {
        /// Whether the player's battler was healed.
        by_player: bool,
        /// The item consumed.
        item: ItemId,
        /// HP actually gained, capped at the holder's maximum HP.
        healed: u32,
    },
    /// `STRINGID_PKMNSXCUREDYPROBLEM`, `BattleScript_ShedSkinActivates`
    /// (`data/battle_scripts_1.s:3993-3997`): a living, statused Shed Skin
    /// holder's end-turn draw cured its primary status, before that
    /// battler's own [`BattleEvent::HurtByPoison`] or
    /// [`BattleEvent::HurtByBurn`] tick would otherwise run
    /// (`ABILITYEFFECT_ENDTURN` precedes `ENDTURN_POISON` and `ENDTURN_BURN`,
    /// `pokeemerald/src/battle_util.c:1494`-`:1560`).
    ShedSkinCured {
        /// Whether the player's battler was cured.
        by_player: bool,
        /// The primary status Shed Skin cured.
        status: Status1,
    },
    /// `STRINGID_PKMNRAISEDSPEED`, `BattleScript_SpeedBoostActivates`
    /// (`data/battle_scripts_1.s:3965-3969`): a living Speed Boost holder
    /// below +6 raised its own Speed stage by one at its `ENDTURN_ABILITIES`
    /// position, with no RNG draw (`pokeemerald/src/battle_util.c:2642-2652`).
    /// Nothing is reported for a holder already at +6 or one whose first-turn
    /// counter still suppresses the ability.
    SpeedBoostActivated {
        /// Whether the player's battler is the holder.
        by_player: bool,
        /// The holder's Speed stage after the boost.
        new_stage: StatStage,
    },
    /// A trainer sent out a party member: the forced replacement after a
    /// faint, or a prechosen voluntary switch.
    TrainerSentOut {
        /// The replacement's species.
        species: SpeciesId,
        /// The replacement's original trainer-party slot, which names the
        /// member where two share a species.
        party_slot: usize,
        /// Non-fainted party members behind the replacement.
        bench_remaining: usize,
    },
    /// The player sent out the first non-fainted reserve after an active
    /// faint, under the headless party-order policy (no player choice, no
    /// party-screen UI). Reported for a wild or trainer battle alike.
    PlayerSentOut {
        /// The replacement's species.
        species: SpeciesId,
        /// Usable (non-fainted) reserves remaining after the replacement.
        reserves_remaining: usize,
    },
    /// A queued Trace holder copied the opposing battler's ability:
    /// `BattleScript_TraceActivates` (`data/battle_scripts_1.s:3971`-`:3975`),
    /// whose `STRINGID_PKMNTRACED` names the copied-from battler and ability
    /// (`src/battle_util.c:3017`-`:3069`).
    ///
    /// This follows the entry that queued the activation: the battle's first
    /// turn events for the initial entrants, or the replacement's send-out
    /// event after a faint. The copy draws no RNG.
    TracedAbility {
        /// Whether the player's battler is the Trace holder. The copied-from
        /// battler is the other side.
        by_player: bool,
        /// The ability the holder now has.
        ability: AbilityId,
    },
    /// The full experience award after the opposing battler fainted.
    ///
    /// Application begins before this event. If the award pauses at a
    /// move-learning decision, a following [`BattleEvent::MoveLearnPrompt`]
    /// identifies it; the unconsumed remainder is applied when learning resumes.
    ExpGained {
        /// The award after every multiplier, as `Cmd_getexp` prints it.
        amount: u32,
        /// Whether the traded-recipient 150% applied, which selects
        /// `STRINGID_ABOOSTED` over `STRINGID_EMPTYSTRING4` for the message's
        /// second buffer (`src/battle_script_commands.c:3381`-`:3397`).
        boosted: bool,
    },
    /// The experience award raised a player-side Pokémon by one level.
    ///
    /// One event per level, in the order the level-up walk reached them, ahead
    /// of that level's [`BattleEvent::MoveLearned`] and
    /// [`BattleEvent::MoveLearnPrompt`] events
    /// (`data/battle_scripts_1.s:3155`-`:3160`). An award resumed after a
    /// move-learning answer reports only the levels it newly reaches.
    LevelGained {
        /// The recipient's [`super::Battle::player_position`] at the award: its
        /// position in [`super::Battle::player_members`].
        party_slot: usize,
        /// The level reached.
        new_level: u8,
    },
    /// A level-up move took a free slot without asking the player.
    ///
    /// One event per learned move, in the order the level-up walk reached
    /// them. Each follows its level's [`BattleEvent::LevelGained`] and
    /// precedes any [`BattleEvent::MoveLearnPrompt`] the same award opens.
    MoveLearned {
        /// The newly learned move.
        move_id: MoveId,
    },
    /// Move learning paused experience application and faint resolution.
    ///
    /// This follows the prompting level's [`BattleEvent::LevelGained`], a
    /// [`BattleEvent::MoveLearned`], or a previous move-learning answer
    /// and blocks further turns until the player answers it.
    MoveLearnPrompt {
        /// The move offered to the player.
        move_id: MoveId,
    },
    /// The first event returned after the player replaces a known move.
    MoveReplaced {
        /// The newly learned move.
        learned: MoveId,
        /// The move removed from the moveset.
        forgotten: MoveId,
        /// The moveset slot that was replaced.
        slot: usize,
    },
    /// The first event returned after the player declines an offered move.
    MoveLearnDeclined {
        /// The declined move.
        move_id: MoveId,
    },
    /// Prize money owed to the caller after a trainer victory.
    ///
    /// [`super::Battle`] does not apply this amount to save data. This event
    /// immediately precedes [`BattleEvent::Ended`] with
    /// [`BattleOutcome::PlayerWon`].
    MoneyGained(u32),
    /// The battle reached its terminal outcome and accepts no further turns.
    ///
    /// This is the final event returned for the battle.
    Ended(BattleOutcome),
    /// A selected move reached `attackstring`, the announcement that precedes
    /// its result (`STRINGID_USEDMOVE`, `src/battle_message.c:2155`-`:2166`;
    /// `data/battle_scripts_1.s:3556`-`:3559`, `:4158`-`:4163`).
    ///
    /// It follows the action's confusion and full-paralysis draws, so an action
    /// cancelled by either never announces its move. It precedes the move's
    /// no-PP, Soundproof, miss, and hit results.
    UsedMove {
        /// Whether the player used the move.
        by_player: bool,
        /// The move that was announced.
        move_id: MoveId,
    },
    /// A damaging move's type matchup was not neutral
    /// (`STRINGID_SUPEREFFECTIVE`, `STRINGID_NOTVERYEFFECTIVE`).
    ///
    /// This follows the move's [`BattleEvent::Hit`] (after the last hit of a
    /// multi-hit move, before its [`BattleEvent::MultiHit`]) and is absent for
    /// neutral matchups and for Struggle.
    TypeEffectiveness {
        /// Whether the player used the move.
        by_player: bool,
        /// [`Effectiveness::SuperEffective`] or [`Effectiveness::NotVeryEffective`].
        effectiveness: Effectiveness,
    },
    /// A Volt Absorb or Water Absorb target at full HP made the move useless
    /// (`BattleScript_MonMadeMoveUseless`, `STRINGID_PKMNSXMADEYUSELESS`),
    /// where a typing immunity reports [`BattleEvent::NoEffect`].
    AbsorbMadeMoveUseless {
        /// Whether the player used the move.
        by_player: bool,
        /// The move the ability made useless.
        move_id: MoveId,
        /// The target's absorbing ability (`gLastUsedAbility`).
        ability: AbilityId,
    },
}

/// A turn failure together with the observable events committed before it.
///
/// [`Battle::take_turn`](super::Battle::take_turn) returns it, and so does
/// [`Battle::resolve_move_learn`](super::Battle::resolve_move_learn), which
/// finishes the turn a move-learn prompt held back.
///
/// Battle state and randomness are not rolled back. [`TurnError::events`]
/// retains events in occurrence order. An empty slice usually identifies a
/// call rejected before the turn began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnError {
    pub(super) events: Vec<BattleEvent>,
    pub(super) error: BattleError,
}

impl TurnError {
    /// Returns the error that stopped the turn.
    #[must_use]
    pub const fn error(&self) -> BattleError {
        self.error
    }

    /// Borrows the events committed before the turn stopped, in occurrence order.
    ///
    /// An empty slice does not prove that battle state or randomness is unchanged.
    #[must_use]
    pub fn events(&self) -> &[BattleEvent] {
        &self.events
    }

    /// Returns the committed events, consuming the turn error.
    #[must_use]
    pub fn into_events(self) -> Vec<BattleEvent> {
        self.events
    }
}

impl From<BattleError> for TurnError {
    fn from(error: BattleError) -> Self {
        Self {
            events: Vec::new(),
            error,
        }
    }
}

impl fmt::Display for TurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (after {} event(s))", self.error, self.events.len())
    }
}

impl Error for TurnError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}
