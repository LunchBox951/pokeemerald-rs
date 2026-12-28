//! Which messages upstream prints for each [`BattleEvent`], and with which
//! battlers, abilities, and buffers.
//!
//! In every arm `user` is the side that used the move and `target` the other.
//! Roles follow the script that prints the string: a stat drop names the
//! target (`STRINGID_DEFENDERSSTATFELL`), a stat rise the user
//! (`STRINGID_ATTACKERSSTATROSE`), a drop the user inflicts on itself
//! (`STRINGID_ATTACKERSSTATFELL`), and an ability that acts at move end
//! (`SetMoveEffect`'s synchronize and contact cases) names its holder as the
//! scripting battler and the afflicted battler as the effect battler.

use assets::{AbilityId, Effectiveness, MoveId};
use battle::{BattleEvent, ChangedStat, LoafMessage, Status1};

use super::attract;
use super::context::{BattleBuffer, BufferOp, NarrationContext, Side, StatusName};
use super::lifecycle;
use super::names::NarrationNames;
use super::narrator::Narrator;
use super::string_ids as id;
use super::{NarrationError, NarrationRequest, TemplateId};

pub(super) fn table(template: u16, context: NarrationContext) -> NarrationRequest {
    NarrationRequest {
        template: TemplateId::Table(template),
        context,
    }
}

/// `gBattleStats` order in `gStatNamesTable`.
const fn stat_index(stat: ChangedStat) -> u8 {
    match stat {
        ChangedStat::Attack => 1,
        ChangedStat::Defense => 2,
        ChangedStat::Speed => 3,
        ChangedStat::SpAttack => 4,
        ChangedStat::SpDefense => 5,
        ChangedStat::Accuracy => 6,
        ChangedStat::Evasion => 7,
    }
}

fn stat_buffer(stat: ChangedStat) -> BattleBuffer {
    BattleBuffer::Program(vec![BufferOp::Stat(stat_index(stat))])
}

/// `ChangeStatBuffs`: a change of two stages prefixes `harshly` or `sharply`
/// (`src/battle_script_commands.c:6993`-`:7054`).
fn stat_change_buffer(rose: bool, magnitude: u8) -> BattleBuffer {
    let (strongly, plain) = if rose {
        (id::STATSHARPLY, id::STATROSE)
    } else {
        (id::STATHARSHLY, id::STATFELL)
    };
    let mut ops = Vec::new();
    if magnitude == 2 {
        ops.push(BufferOp::String(strongly));
    }
    ops.push(BufferOp::String(plain));
    BattleBuffer::Program(ops)
}

fn status_buffer(status: Status1) -> Result<BattleBuffer, NarrationError> {
    match status {
        Status1::Poisoned | Status1::BadPoisoned { .. } => {
            Ok(BattleBuffer::Status(StatusName::Poison))
        }
        Status1::Burned => Ok(BattleBuffer::Status(StatusName::Burn)),
        Status1::Paralysed => Ok(BattleBuffer::Status(StatusName::Paralysis)),
        Status1::Asleep { .. } => Ok(BattleBuffer::Status(StatusName::Sleep)),
        Status1::Frozen => Ok(BattleBuffer::Status(StatusName::Ice)),
        Status1::Healthy => Err(NarrationError::MissingContext("cured status")),
    }
}

/// The requests for `event`, updating `narrator`'s active battlers first.
pub(super) fn requests(
    narrator: &mut Narrator,
    names: &impl NarrationNames,
    event: &BattleEvent,
) -> Result<Vec<NarrationRequest>, NarrationError> {
    if let Some(requests) = announcements(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = setseeded_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = attract::requests(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = sleep_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = disobedience_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = ability_results(narrator, event)? {
        return Ok(requests);
    }
    if let BattleEvent::TypeChanged {
        by_player,
        new_type,
        ..
    } = *event
    {
        return Ok(vec![type_changed_request(
            narrator.context(),
            by_player,
            new_type,
        )]);
    }
    if let BattleEvent::UserTypeChanged {
        by_player,
        new_type,
        ..
    } = *event
    {
        return Ok(vec![user_type_changed_request(
            narrator.context(),
            by_player,
            new_type,
        )]);
    }
    if let Some(requests) = yawn_protection_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = direct_sleep_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = identified_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = restore_hp_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = refresh_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = direct_poison_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = direct_burn_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = flinch_prevention_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = psych_up_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = spite_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = pain_split_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = status_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = target_cure_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = flame_body_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = end_turn_and_spore_results(narrator, event) {
        return Ok(requests);
    }
    if let Some(requests) = stat_results(narrator, event) {
        return Ok(requests);
    }
    lifecycle::requests(narrator, names, event)
}

/// `BattleScript_DoLeechSeed`'s `printfromtable gLeechSeedStringIds`
/// (`data/battle_scripts_1.s:1164`-`:1170`), with the user as attacker and
/// the seeded or evading battler as target: the set entry, and the miss
/// entry that both an accuracy miss (`accuracycheck` jumps to
/// `BattleScript_DoLeechSeed`, `:1163`) and a reseed select, which names the
/// target (`src/battle_message.c:962`-`:963`) where a generic miss names the
/// attacker.
fn setseeded_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let (template, by_player) = match *event {
        BattleEvent::Seeded { by_player, .. } => (id::PKMNSEEDED, by_player),
        BattleEvent::LeechSeedEvaded { by_player, .. } => (id::PKMNEVADEDATTACK, by_player),
        _ => return None,
    };
    let context = narrator.context().user_vs_target(Side::user(by_player));
    Some(vec![table(template, context)])
}

/// The sleep, freeze and Truant cancellers' messages, in the user's own
/// name: `BattleScript_MoveUsedIsAsleep` and `BattleScript_MoveUsedIsFrozen`
/// print in place of the move announcement, `BattleScript_MoveUsedWokeUp`
/// and `BattleScript_MoveUsedUnfroze` ahead of it
/// (`data/battle_scripts_1.s:3717`-`:3728`, `:3755`-`:3765`); the thaw table
/// `gGotDefrostedStringIds` names the thaw-hit move for `B_MSG_DEFROSTED_BY_MOVE`
/// (`src/battle_message.c:1102`-`:1106`). `BattleScript_MoveUsedLoafingAround`
/// prints `gInobedientStringIds`'s `B_MSG_LOAFING` entry in place of the
/// announcement (`:4232`-`:4240`). `BattleScript_MoveUsedFlinched` likewise
/// prints `STRINGID_PKMNFLINCHED` in the cancelled battler's name
/// (`:3780`-`:3783`).
fn sleep_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let (template, by_player, current_move) = match *event {
        BattleEvent::FastAsleep { by_player, .. } => (id::PKMNFASTASLEEP, by_player, None),
        BattleEvent::WokeUp { by_player } => (id::PKMNWOKEUP, by_player, None),
        BattleEvent::FrozenSolid { by_player, .. } => (id::PKMNISFROZEN, by_player, None),
        BattleEvent::Thawed { by_player } => (id::PKMNWASDEFROSTED2, by_player, None),
        BattleEvent::ThawedByMove { by_player, move_id } => {
            (id::PKMNWASDEFROSTEDBY, by_player, Some(move_id))
        }
        BattleEvent::LoafingAround { by_player, .. } => (id::PKMNLOAFING, by_player, None),
        BattleEvent::Flinched { by_player, .. } => (id::PKMNFLINCHED, by_player, None),
        _ => return None,
    };
    let mut context = narrator.context().user_vs_target(Side::user(by_player));
    if let Some(move_id) = current_move {
        context = context.with_move(move_id);
    }
    Some(vec![table(template, context)])
}

/// `IsMonDisobedient`'s outcomes, in the user's own name and with no move
/// announcement of the chosen move: a loaf prints the drawn
/// `gInobedientStringIds` entry (`BattleScript_MoveUsedLoafingAround`,
/// `data/battle_scripts_1.s:4232`-`:4242`; `src/battle_message.c:1176`-
/// `:1182`); the alternate move prints `STRINGID_PKMNIGNOREDORDERS` before
/// the move's own announcement (`BattleScript_IgnoresAndUsesRandomMove`,
/// `:4227`-`:4230`); a sleeping Snore or Sleep Talk prints
/// `STRINGID_PKMNIGNORESASLEEP` alone (`BattleScript_IgnoresWhileAsleep`,
/// `:4221`-`:4225`); the nap prints `STRINGID_PKMNBEGANTONAP` and then
/// `SetMoveEffect`'s `gFellAsleepStringIds` entry for the user as
/// `gEffectBattler` (`BattleScript_IgnoresAndFallsAsleep`, `:4244`-`:4250`;
/// `BattleScript_MoveEffectSleep`, `:3869`-`:3872`); the self-hit prints
/// `STRINGID_PKMNWONTOBEY` before `BattleScript_DoSelfConfusionDmg`'s
/// `STRINGID_ITHURTCONFUSION` (`:4252`-`:4255`, `:3801`-`:3804`). Only the
/// player's battler is gated, so the fieldless events name the player's side.
fn disobedience_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    match event {
        BattleEvent::IgnoredOrders => Some(vec![table(
            id::PKMNIGNOREDORDERS,
            narrator.context().user_vs_target(Side::user(true)),
        )]),
        BattleEvent::IgnoredOrdersWhileAsleep => Some(vec![table(
            id::PKMNIGNORESASLEEP,
            narrator.context().user_vs_target(Side::user(true)),
        )]),
        BattleEvent::DisobedientNap => {
            let user = Side::user(true);
            let mut asleep = narrator.context().user_vs_target(user);
            asleep.effect = Some(user);
            Some(vec![
                table(id::PKMNBEGANTONAP, narrator.context().user_vs_target(user)),
                table(id::PKMNFELLASLEEP, asleep),
            ])
        }
        BattleEvent::Disobeyed { message } => {
            let template = match message {
                LoafMessage::Loafing => id::PKMNLOAFING,
                LoafMessage::WontObey => id::PKMNWONTOBEY,
                LoafMessage::TurnedAway => id::PKMNTURNEDAWAY,
                LoafMessage::PretendedNotToNotice => id::PKMNPRETENDNOTNOTICE,
            };
            Some(vec![table(
                template,
                narrator.context().user_vs_target(Side::user(true)),
            )])
        }
        BattleEvent::DisobedientSelfHit { by_player, .. } => Some(vec![
            table(
                id::PKMNWONTOBEY,
                narrator.context().user_vs_target(Side::user(*by_player)),
            ),
            table(id::ITHURTCONFUSION, narrator.context()),
        ]),
        _ => None,
    }
}

/// The line for a failed move: Tickle's both-stats-at-minimum failure names
/// the target's stats (`BattleScript_CantLowerMultipleStats`,
/// `data/battle_scripts_1.s:2679`-`:2684`), every other failure is the generic
/// line.
fn failure(base: NarrationContext, by_player: bool, move_id: MoveId) -> NarrationRequest {
    if move_id == MoveId::TICKLE {
        table(
            id::STATSWONTDECREASE2,
            base.user_vs_target(Side::user(by_player)),
        )
    } else {
        table(id::BUTITFAILED, base)
    }
}

/// Announcements and failures printed in the user's own name.
fn announcements(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::UsedMove { by_player, move_id } => {
            let context = base
                .user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_buffer(
                    1,
                    BattleBuffer::Program(vec![
                        BufferOp::Move(move_id),
                        BufferOp::Special("sText_ExclamationMark"),
                    ]),
                );
            NarrationRequest {
                template: TemplateId::Special("sText_AttackerUsedX"),
                context,
            }
        }
        BattleEvent::Missed { by_player, .. } => {
            table(id::ATTACKMISSED, base.user_vs_target(Side::user(by_player)))
        }
        BattleEvent::FailedNoPp { .. } => table(id::BUTNOPPLEFT, base),
        BattleEvent::SnappedOutOfConfusion { by_player } => table(
            id::PKMNHEALEDCONFUSION,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::Confused { by_player } => table(
            id::PKMNISCONFUSED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::ConfusionSelfHit { .. } => table(id::ITHURTCONFUSION, base),
        BattleEvent::FullyParalyzed { by_player, .. } => table(
            id::PKMNISPARALYZED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::NoEffect { by_player, .. } => table(
            id::ITDOESNTAFFECT,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::Recoil { by_player, .. } => table(
            id::PKMNHITWITHRECOIL,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::Fainted { by_player } => {
            let mut context = base;
            context.defender = Some(Side::user(by_player));
            table(id::TARGETFAINTED, context)
        }
        BattleEvent::Drained { by_player, .. } => table(
            id::PKMNENERGYDRAINED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::LiquidOoze { .. } => table(id::ITSUCKEDLIQUIDOOZE, base),
        BattleEvent::NothingHappened { .. } => table(id::BUTNOTHINGHAPPENED, base),
        BattleEvent::ButItFailed { by_player, move_id } => failure(base, by_player, move_id),
        BattleEvent::MadeDrowsy { by_player, .. } => table(
            id::PKMNWASMADEDROWSY,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::GettingPumped { by_player, .. } => table(
            id::PKMNGETTINGPUMPED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::ChargingPower { by_player, .. } => table(
            id::PKMNCHARGINGPOWER,
            base.user_vs_target(Side::user(by_player)),
        ),
        // `gSportsUsedStringIds[B_MSG_WEAKEN_ELECTRIC]`
        // (`src/battle_message.c:1126`-`:1128`) prints a field line that names
        // no battler.
        BattleEvent::ElectricityWeakened { .. } => table(id::ELECTRICITYWEAKENED, base),
        BattleEvent::Hit {
            is_critical: true, ..
        } => table(id::CRITICALHIT, base),
        BattleEvent::Hit { .. } => return Some(Vec::new()),
        BattleEvent::TypeEffectiveness { effectiveness, .. } => match effectiveness {
            Effectiveness::SuperEffective => table(id::SUPEREFFECTIVE, base),
            Effectiveness::NotVeryEffective => table(id::NOTVERYEFFECTIVE, base),
            Effectiveness::NoEffect | Effectiveness::Normal => return Some(Vec::new()),
        },
        BattleEvent::AbsorbMadeMoveUseless {
            by_player,
            move_id,
            ability,
        } => table(
            id::PKMNSXMADEYUSELESS,
            base.user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_ability(Side::user(by_player).other(), ability),
        ),
        BattleEvent::MultiHit { hits, .. } => table(
            id::HITXTIMES,
            base.with_buffer(
                0,
                BattleBuffer::Program(vec![BufferOp::Number {
                    value: u32::from(hits),
                    width: 1,
                }]),
            ),
        ),
        _ => return None,
    };
    Some(vec![request])
}

/// `BattleScript_ColorChangeActivates`' `STRINGID_PKMNCHANGEDTYPEWITH`: the
/// holder, on the side opposite the damaging move's user, names its ability and
/// the type it took (`B_BUFF1`, a `gTypeNames` index).
fn type_changed_request(
    base: NarrationContext,
    by_player: bool,
    new_type: assets::Type,
) -> NarrationRequest {
    table(
        id::PKMNCHANGEDTYPEWITH,
        base.user_vs_target(Side::user(by_player))
            .with_ability(Side::user(by_player).other(), AbilityId::COLOR_CHANGE)
            .with_buffer(0, type_name(new_type)),
    )
}

/// `BattleScript_EffectCamouflage`'s `STRINGID_PKMNCHANGEDTYPE`: the user names
/// itself and the type it took.
fn user_type_changed_request(
    base: NarrationContext,
    by_player: bool,
    new_type: assets::Type,
) -> NarrationRequest {
    table(
        id::PKMNCHANGEDTYPE,
        base.user_vs_target(Side::user(by_player))
            .with_buffer(0, type_name(new_type)),
    )
}

fn type_name(new_type: assets::Type) -> BattleBuffer {
    BattleBuffer::Program(vec![BufferOp::Type(new_type.id())])
}

/// Results that name an ability, and the stat changes it prevents.
fn ability_results(
    narrator: &Narrator,
    event: &BattleEvent,
) -> Result<Option<Vec<NarrationRequest>>, NarrationError> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::LevitateBlocked { by_player, move_id } => table(
            id::PKMNMAKESGROUNDMISS,
            base.user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_ability(Side::user(by_player).other(), AbilityId::LEVITATE),
        ),
        BattleEvent::WonderGuardBlocked { by_player, move_id } => table(
            id::AVOIDEDDAMAGE,
            base.user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_ability(Side::user(by_player).other(), AbilityId::WONDER_GUARD),
        ),
        BattleEvent::AbilityHealed {
            by_player,
            move_id,
            ability,
            ..
        } => table(
            id::PKMNRESTOREDHPUSING,
            base.user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_ability(Side::user(by_player).other(), ability),
        ),
        BattleEvent::FlashFireAbsorbed {
            by_player,
            move_id,
            boosted,
        } => {
            let template = if boosted {
                id::PKMNRAISEDFIREPOWERWITH
            } else {
                id::PKMNSXMADEYINEFFECTIVE
            };
            table(
                template,
                base.user_vs_target(Side::user(by_player))
                    .with_move(move_id)
                    .with_ability(Side::user(by_player).other(), AbilityId::FLASH_FIRE),
            )
        }
        BattleEvent::SoundproofProtected { by_player, move_id } => table(
            id::PKMNSXBLOCKSY,
            base.user_vs_target(Side::user(by_player))
                .with_move(move_id)
                .with_ability(Side::user(by_player).other(), AbilityId::SOUNDPROOF),
        ),
        BattleEvent::LimberProtected { by_player, .. } => table(
            id::PKMNPREVENTSPARALYSISWITH,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), AbilityId::LIMBER),
        ),
        BattleEvent::OwnTempoProtected { by_player, .. } => table(
            id::PKMNPREVENTSCONFUSIONWITH,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), AbilityId::OWN_TEMPO),
        ),
        BattleEvent::StatLossPrevented {
            by_player,
            stat,
            ability,
            ..
        } => {
            let holder = Side::user(by_player).other();
            let template = if ability == AbilityId::HYPER_CUTTER || ability == AbilityId::KEEN_EYE {
                id::PKMNSXPREVENTSYLOSS
            } else {
                id::PKMNPREVENTSSTATLOSSWITH
            };
            let mut context = base
                .user_vs_target(Side::user(by_player))
                .with_ability(holder, ability)
                .with_buffer(0, stat_buffer(stat));
            context.scripting = Some(holder);
            table(template, context)
        }
        BattleEvent::ShedSkinCured { by_player, status } => {
            let side = Side::user(by_player);
            let mut context = base
                .with_ability(side, AbilityId::SHED_SKIN)
                .with_buffer(0, status_buffer(status)?);
            context.scripting = Some(side);
            table(id::PKMNSXCUREDYPROBLEM, context)
        }
        BattleEvent::SpeedBoostActivated { by_player, .. } => {
            let side = Side::user(by_player);
            let mut context = base.with_ability(side, AbilityId::SPEED_BOOST);
            context.scripting = Some(side);
            table(id::PKMNRAISEDSPEED, context)
        }
        BattleEvent::RoughSkinDamage { by_player, .. } => table(
            id::PKMNHURTSWITH,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), AbilityId::ROUGH_SKIN),
        ),
        _ => return Ok(None),
    };
    Ok(Some(vec![request]))
}

/// `BattleScript_EffectYawn`'s Insomnia and Vital Spirit jump, which names the
/// target's ability with its holder as the scripting battler
/// (`BattleScript_PrintBankAbilityMadeIneffective`,
/// `data/battle_scripts_1.s:2451`-`:2473`).
fn yawn_protection_results(
    narrator: &Narrator,
    event: &BattleEvent,
) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::YawnAbilityProtected {
        by_player, ability, ..
    } = *event
    else {
        return None;
    };
    let holder = Side::user(by_player).other();
    let mut context = narrator
        .context()
        .user_vs_target(Side::user(by_player))
        .with_ability(holder, ability);
    context.scripting = Some(holder);
    Some(vec![table(id::PKMNSXMADEITINEFFECTIVE, context)])
}

/// `BattleScript_EffectSleep`'s three named outcomes
/// (`data/battle_scripts_1.s:284`-`:317`), all naming the target: the new
/// sleep prints `STRINGID_PKMNFELLASLEEP` with the target as the effect
/// battler, `BattleScript_AlreadyAsleep` prints `STRINGID_PKMNALREADYASLEEP`,
/// and `BattleScript_CantMakeAsleep` prints `STRINGID_PKMNSTAYEDAWAKEUSING`
/// with the target's ability.
fn direct_sleep_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::SleepInflicted { by_player, .. } => {
            let mut context = base.user_vs_target(Side::user(by_player));
            context.effect = Some(Side::user(by_player).other());
            table(id::PKMNFELLASLEEP, context)
        }
        BattleEvent::AlreadyAsleep { by_player, .. } => table(
            id::PKMNALREADYASLEEP,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::SleepAbilityProtected {
            by_player, ability, ..
        } => table(
            id::PKMNSTAYEDAWAKEUSING,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), ability),
        ),
        _ => return None,
    };
    Some(vec![request])
}

/// `BattleScript_EffectForesight`'s success line
/// (`data/battle_scripts_1.s:1555`-`:1565`), `STRINGID_PKMNIDENTIFIED`, which
/// names the user and the target.
fn identified_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::Identified { by_player, .. } = *event else {
        return None;
    };
    Some(vec![table(
        id::PKMNIDENTIFIED,
        narrator.context().user_vs_target(Side::user(by_player)),
    )])
}

/// `BattleScript_EffectRestoreHp`'s heal and `BattleScript_AlreadyAtFullHp`
/// (`data/battle_scripts_1.s:672`-`:684`, `:2042`-`:2046`): both print the
/// user's name, because `Cmd_tryhealhalfhealth` makes the user the target
/// (`src/battle_script_commands.c:6619`-`:6620`).
fn restore_hp_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let (by_player, string) = match *event {
        BattleEvent::RegainedHealth { by_player, .. } => (by_player, id::PKMNREGAINEDHEALTH),
        BattleEvent::HpAlreadyFull { by_player, .. } => (by_player, id::PKMNHPFULL),
        _ => return None,
    };
    let mut context = narrator.context();
    context.defender = Some(Side::user(by_player));
    Some(vec![table(string, context)])
}

/// `BattleScript_EffectRefresh`'s cure (`data/battle_scripts_1.s:2520`-
/// `:2530`): one table string naming the user. Its failure is the generic
/// `BattleScript_ButItFailed` line.
fn refresh_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::StatusNormal { by_player, .. } = *event else {
        return None;
    };
    Some(vec![table(
        id::PKMNSTATUSNORMAL,
        narrator.context().user_vs_target(Side::user(by_player)),
    )])
}

/// `BattleScript_EffectPoison`'s two named guard exits
/// (`BattleScript_AlreadyPoisoned` / `_ImmunityProtected`,
/// `data/battle_scripts_1.s:707-718`), both naming the target.
fn direct_poison_results(
    narrator: &Narrator,
    event: &BattleEvent,
) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::AlreadyPoisoned { by_player, .. } => table(
            id::PKMNALREADYPOISONED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::ImmunityProtected { by_player, .. } => table(
            id::PKMNPREVENTSPOISONINGWITH,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), AbilityId::IMMUNITY),
        ),
        _ => return None,
    };
    Some(vec![request])
}

/// `BattleScript_EffectWillOWisp`'s two named guard exits
/// (`BattleScript_AlreadyBurned` / `_WaterVeilPrevents`,
/// `data/battle_scripts_1.s:2191-2202`), both naming the target, and the
/// reflection of its burn through the target's Synchronize
/// (`battle_util.c:2971-2986`).
fn direct_burn_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::AlreadyBurned { by_player, .. } => table(
            id::PKMNALREADYHASBURN,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::WaterVeilProtected { by_player, .. } => table(
            id::PKMNSXPREVENTSBURNS,
            base.user_vs_target(Side::user(by_player))
                .with_ability(Side::user(by_player).other(), AbilityId::WATER_VEIL),
        ),
        BattleEvent::BurnedBySynchronize { by_player, .. } => reflected(
            id::PKMNBURNEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::Target,
        ),
        BattleEvent::SynchronizeFireTypeProtected { by_player, .. } => reflected(
            id::PKMNSXHADNOEFFECTONY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::Target,
        ),
        BattleEvent::SynchronizeWaterVeilProtected { by_player, .. } => {
            blocked_reflection(base, Side::user(by_player), AbilityId::WATER_VEIL)
        }
        _ => return None,
    };
    Some(vec![request])
}

/// `BattleScript_EffectPsychUp`'s one message (`data/battle_scripts_1.s:1790`-
/// `:1799`): `STRINGID_PKMNCOPIEDSTATCHANGES` names the user as attacker and
/// the copied target as defender. The script prints no per-stat message and
/// has no failure string, because `Cmd_copyfoestats` never fails.
fn psych_up_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::CopiedStatChanges { by_player, .. } = *event else {
        return None;
    };
    Some(vec![table(
        id::PKMNCOPIEDSTATCHANGES,
        narrator.context().user_vs_target(Side::user(by_player)),
    )])
}

/// `BattleScript_FlinchPrevention` (`data/battle_scripts_1.s:4146`-`:4150`),
/// naming the target and its Inner Focus.
fn flinch_prevention_results(
    narrator: &Narrator,
    event: &BattleEvent,
) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::InnerFocusProtected { by_player, .. } = *event else {
        return None;
    };
    Some(vec![table(
        id::PKMNSXPREVENTSFLINCHING,
        narrator
            .context()
            .user_vs_target(Side::user(by_player))
            .with_ability(Side::user(by_player).other(), AbilityId::INNER_FOCUS),
    )])
}

/// `BattleScript_EffectSpite`'s success message (`data/battle_scripts_1.s:1349`-
/// `:1359`): `STRINGID_PKMNREDUCEDPP` names the target, the one that lost PP,
/// as defender, with the reduced move in buffer one and the PP actually
/// removed in buffer two as a one-digit number (`Cmd_tryspiteppreduce`,
/// `src/battle_script_commands.c:8346`-`:8350`). A miss and a failure take
/// the shared `Missed` and `ButItFailed` lines.
fn spite_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::PpReduced {
        by_player,
        reduced_move,
        amount,
        ..
    } = *event
    else {
        return None;
    };
    Some(vec![table(
        id::PKMNREDUCEDPP,
        narrator
            .context()
            .user_vs_target(Side::user(by_player))
            .with_buffer(0, BattleBuffer::Program(vec![BufferOp::Move(reduced_move)]))
            .with_buffer(
                1,
                BattleBuffer::Program(vec![BufferOp::Number {
                    value: u32::from(amount),
                    width: 1,
                }]),
            ),
    )])
}

/// `BattleScript_EffectPainSplit` prints `STRINGID_SHAREDPAIN` once, after
/// both HP updates (`data/battle_scripts_1.s:1252`-`:1253`), so the user's
/// record prints nothing and the target's closes the move.
fn pain_split_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let BattleEvent::PainSplitHpChanged {
        by_player,
        battler_is_player,
        ..
    } = *event
    else {
        return None;
    };
    if by_player == battler_is_player {
        return Some(Vec::new());
    }
    Some(vec![table(id::SHAREDPAIN, narrator.context())])
}

/// Flame Body's contact burn and its Synchronize reflection
/// (`gGotBurnedStringIds[B_MSG_STATUSED_BY_ABILITY]`, `src/battle_message.c:1090`-
/// `:1094`), whose Fire-type protection shares the poison reflection's
/// `STRINGID_PKMNSXHADNOEFFECTONY` arm in [`status_results`].
fn flame_body_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::BurnedByFlameBody { by_player, .. } => reflected(
            id::PKMNBURNEDBY,
            base,
            Side::user(by_player),
            AbilityId::FLAME_BODY,
            Holder::Target,
        ),
        BattleEvent::BurnedByAttackerSynchronize { by_player, .. } => reflected(
            id::PKMNBURNEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::User,
        ),
        _ => return None,
    };
    Some(vec![request])
}

/// A move curing its surviving target: the defender is the battler named
/// (`STRINGID_PKMNWASDEFROSTED`, `STRINGID_PKMNHEALEDPARALYSIS`).
fn target_cure_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let (template, by_player) = match *event {
        BattleEvent::TargetDefrosted { by_player, .. } => (id::PKMNWASDEFROSTED, by_player),
        BattleEvent::TargetParalysisCured { by_player, .. } => (id::PKMNHEALEDPARALYSIS, by_player),
        _ => return None,
    };
    Some(vec![table(
        template,
        base.user_vs_target(Side::user(by_player)),
    )])
}

/// Status moves and the abilities that pass a status on.
fn status_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::Paralyzed { by_player, .. } => table(
            id::PKMNWASPARALYZED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::AlreadyParalyzed { by_player, .. } => table(
            id::PKMNISALREADYPARALYZED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::Poisoned { by_player, .. } => table(
            id::PKMNWASPOISONED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::Burned { by_player, .. } => table(
            id::PKMNWASBURNED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::ConfusionInflicted { by_player, .. } => table(
            id::PKMNWASCONFUSED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::AlreadyConfused { by_player, .. } => table(
            id::PKMNALREADYCONFUSED,
            base.user_vs_target(Side::user(by_player)),
        ),
        BattleEvent::ParalyzedBySynchronize { by_player, .. } => reflected(
            id::PKMNWASPARALYZEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::Target,
        ),
        BattleEvent::PoisonedBySynchronize { by_player, .. } => reflected(
            id::PKMNPOISONEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::Target,
        ),
        BattleEvent::ParalyzedByStatic { by_player, .. } => reflected(
            id::PKMNWASPARALYZEDBY,
            base,
            Side::user(by_player),
            AbilityId::STATIC,
            Holder::Target,
        ),
        BattleEvent::PoisonedByPoisonPoint { by_player, .. } => reflected(
            id::PKMNPOISONEDBY,
            base,
            Side::user(by_player),
            AbilityId::POISON_POINT,
            Holder::Target,
        ),
        BattleEvent::ParalyzedByAttackerSynchronize { by_player, .. } => reflected(
            id::PKMNWASPARALYZEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::User,
        ),
        BattleEvent::PoisonedByAttackerSynchronize { by_player, .. } => reflected(
            id::PKMNPOISONEDBY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::User,
        ),
        BattleEvent::SynchronizePoisonOrSteelTypeProtected { by_player, .. } => reflected(
            id::PKMNSXHADNOEFFECTONY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::Target,
        ),
        BattleEvent::AttackerSynchronizePoisonOrSteelTypeProtected { by_player, .. }
        | BattleEvent::AttackerSynchronizeFireTypeProtected { by_player, .. } => reflected(
            id::PKMNSXHADNOEFFECTONY,
            base,
            Side::user(by_player),
            AbilityId::SYNCHRONIZE,
            Holder::User,
        ),
        BattleEvent::SynchronizeLimberProtected { by_player, .. } => {
            blocked_reflection(base, Side::user(by_player), AbilityId::LIMBER)
        }
        BattleEvent::SynchronizeImmunityProtected { by_player, .. } => {
            blocked_reflection(base, Side::user(by_player), AbilityId::IMMUNITY)
        }
        _ => return None,
    };
    Some(vec![request])
}

/// End-turn residual damage, which names the battler hurt as the attacker
/// (`data/battle_scripts_1.s:3736`-`:3753`), and Effect Spore's statuses.
/// `ABILITY_EFFECT_SPORE` sets `HITMARKER_STATUS_ABILITY_EFFECT`, so
/// `SetMoveEffect` picks each status table's by-ability string with the holder
/// as the scripting battler (`src/battle_util.c:2782`-`:2804`,
/// `src/battle_script_commands.c:2491`-`:2499`).
fn end_turn_and_spore_results(
    narrator: &Narrator,
    event: &BattleEvent,
) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::HurtByPoison { by_player, .. } => {
            let mut context = base;
            context.attacker = Some(Side::user(by_player));
            table(id::PKMNHURTBYPOISON, context)
        }
        BattleEvent::HurtByBurn { by_player, .. } => {
            let mut context = base;
            context.attacker = Some(Side::user(by_player));
            table(id::PKMNHURTBYBURN, context)
        }
        // `BattleScript_LeechSeedTurnDrain` prints one `gLeechSeedStringIds`
        // entry, after both HP updates (`data/battle_scripts_1.s:3265`-`:3284`),
        // so the sap waits for the seeder's side to say which: a heal prints
        // the drain entry here, and a `LiquidOoze` prints its own line.
        BattleEvent::SappedByLeechSeed { .. } => return Some(Vec::new()),
        // The drain entry names the seeded battler, opposite the seeder, as
        // the attacker (`src/battle_util.c:1509`-`:1523`).
        BattleEvent::LeechSeedHealed { by_player, .. } => {
            let mut context = base;
            context.attacker = Some(Side::user(!by_player));
            table(id::PKMNSAPPEDBYLEECHSEED, context)
        }
        // `ItemBattleEffects` names the holder as both the attacker and the
        // scripting battler, with its item as the last used one, before
        // `BattleScript_ItemHealHP_RemoveItem` prints
        // (`src/battle_util.c:3266`, `:3331`-`:3346`, `:3603`-`:3606`).
        BattleEvent::ItemRestoredHealth {
            by_player, item, ..
        } => {
            let holder = Side::user(by_player);
            let mut context = base;
            context.attacker = Some(holder);
            context.scripting = Some(holder);
            context.last_item = Some(item);
            table(id::PKMNSITEMRESTOREDHEALTH, context)
        }
        BattleEvent::AsleepByEffectSpore { by_player, .. } => reflected(
            id::PKMNMADESLEEP,
            base,
            Side::user(by_player),
            AbilityId::EFFECT_SPORE,
            Holder::Target,
        ),
        BattleEvent::FellAsleepFromYawn { by_player } => {
            let mut context = base;
            context.effect = Some(Side::user(by_player));
            table(id::PKMNFELLASLEEP, context)
        }
        BattleEvent::PoisonedByEffectSpore { by_player, .. } => reflected(
            id::PKMNPOISONEDBY,
            base,
            Side::user(by_player),
            AbilityId::EFFECT_SPORE,
            Holder::Target,
        ),
        BattleEvent::ParalyzedByEffectSpore { by_player, .. } => reflected(
            id::PKMNWASPARALYZEDBY,
            base,
            Side::user(by_player),
            AbilityId::EFFECT_SPORE,
            Holder::Target,
        ),
        _ => return None,
    };
    Some(vec![request])
}

/// Which battler of a move holds the ability that acts at move end.
#[derive(Clone, Copy)]
enum Holder {
    /// The move's user.
    User,
    /// The move's target.
    Target,
}

/// An ability acting on the other battler: the holder is the scripting
/// battler and the afflicted battler the effect battler.
fn reflected(
    template: u16,
    base: NarrationContext,
    user: Side,
    ability: AbilityId,
    holder: Holder,
) -> NarrationRequest {
    let (holder, afflicted) = match holder {
        Holder::User => (user, user.other()),
        Holder::Target => (user.other(), user),
    };
    let mut context = base.user_vs_target(user).with_ability(holder, ability);
    context.scripting = Some(holder);
    context.effect = Some(afflicted);
    table(template, context)
}

/// `STRINGID_PKMNSXPREVENTSYSZ`: the original attacker's own `ability` stops
/// the target's Synchronize from working (`src/battle_script_commands.c:2395`-`:2410`);
/// attacker and target keep their roles from the move.
fn blocked_reflection(base: NarrationContext, user: Side, ability: AbilityId) -> NarrationRequest {
    let context = base
        .user_vs_target(user)
        .with_ability(user, ability)
        .with_ability(user.other(), AbilityId::SYNCHRONIZE);
    table(id::PKMNSXPREVENTSYSZ, context)
}

/// Stat changes and the abilities that stop them.
fn stat_results(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let base = narrator.context();
    let request = match *event {
        BattleEvent::StatFell {
            by_player,
            stat,
            magnitude,
            ..
        } => table(
            id::DEFENDERSSTATFELL,
            base.user_vs_target(Side::user(by_player))
                .with_buffer(0, stat_buffer(stat))
                .with_buffer(1, stat_change_buffer(false, magnitude)),
        ),
        BattleEvent::StatRose {
            by_player,
            stat,
            magnitude,
            ..
        } => table(
            id::ATTACKERSSTATROSE,
            base.user_vs_target(Side::user(by_player))
                .with_buffer(0, stat_buffer(stat))
                .with_buffer(1, stat_change_buffer(true, magnitude)),
        ),
        BattleEvent::UserStatFell {
            by_player,
            stat,
            magnitude,
            ..
        } => table(
            id::ATTACKERSSTATFELL,
            base.user_vs_target(Side::user(by_player))
                .with_buffer(0, stat_buffer(stat))
                .with_buffer(1, stat_change_buffer(false, magnitude)),
        ),
        BattleEvent::StatWontGoLower {
            by_player, stat, ..
        } => table(
            id::STATSWONTDECREASE,
            base.user_vs_target(Side::user(by_player))
                .with_buffer(0, stat_buffer(stat)),
        ),
        BattleEvent::StatWontGoHigher {
            by_player, stat, ..
        } => table(
            id::STATSWONTINCREASE,
            base.user_vs_target(Side::user(by_player))
                .with_buffer(0, stat_buffer(stat)),
        ),
        BattleEvent::StatChangesEliminated { .. } => table(id::STATCHANGESGONE, base),
        _ => return None,
    };
    Some(vec![request])
}
