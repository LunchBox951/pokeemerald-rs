//! Messages for a battle's run attempts, send-outs, experience, level-ups,
//! move learning, and outcome.

use assets::AbilityId;
use battle::{BattleEvent, BattleOutcome};

use super::context::{BattleBuffer, Battler, BufferOp, Side};
use super::names::NarrationNames;
use super::narrator::{side_index, Narrator};
use super::string_ids as id;
use super::{NarrationError, NarrationRequest, TemplateId};
use crate::music::FanfareId;

fn table(template: u16, context: super::NarrationContext) -> NarrationRequest {
    NarrationRequest {
        template: TemplateId::Table(template),
        context,
    }
}

/// The fanfare that starts as `template`'s print does:
/// `BattleScript_LevelUp` plays the level-up one just ahead of its line
/// (`data/battle_scripts_1.s:3156`-`:3157`).
pub(super) fn fanfare(template: TemplateId) -> Option<FanfareId> {
    (template == TemplateId::Table(id::PKMNGREWTOLV)).then_some(FanfareId::LevelUp)
}

fn mon_nick(name: &str) -> BattleBuffer {
    BattleBuffer::Program(vec![BufferOp::MonNick(name.to_owned())])
}

/// The player's send-out wording for the opponent's remaining health
/// (`STRINGID_SWITCHINMON`, `src/battle_message.c:2095`-`:2107`).
const fn player_switch_in(hp_scale: u8) -> &'static str {
    match hp_scale {
        0 => "sText_GoPkmn2",
        1 => "sText_DoItPkmn",
        2 => "sText_GoForItPkmn",
        _ => "sText_YourFoesWeakGetEmPkmn",
    }
}

/// Makes the staged replacement for `side` (or, absent one, a battler named
/// after `species`) the active battler and returns its name.
fn send_out(
    narrator: &mut Narrator,
    names: &impl NarrationNames,
    side: Side,
    species: assets::SpeciesId,
) -> Result<String, NarrationError> {
    let incoming = match narrator.staged[side_index(side)].take() {
        Some(battler) => battler,
        None => Battler {
            name: names
                .species_name(species)
                .ok_or(NarrationError::UnknownName("species"))?,
            ability: None,
        },
    };
    let name = incoming.name.clone();
    match side {
        Side::Player => narrator.scene.player = incoming,
        Side::Opponent => narrator.scene.opponent = incoming,
    }
    Ok(name)
}

/// The requests for `event` that are not a move's own result.
pub(super) fn requests(
    narrator: &mut Narrator,
    names: &impl NarrationNames,
    event: &BattleEvent,
) -> Result<Vec<NarrationRequest>, NarrationError> {
    if let Some(requests) = battle_flow(narrator, event) {
        return Ok(requests);
    }
    if let Some(request) = experience(narrator, event) {
        return Ok(vec![request]);
    }
    party(narrator, names, event)
}

/// Run attempts, a fleeing wild Pokémon, and how the battle ends.
fn battle_flow(narrator: &Narrator, event: &BattleEvent) -> Option<Vec<NarrationRequest>> {
    let requests = match *event {
        BattleEvent::RunAttempt {
            by_player, success, ..
        } => {
            let runner = Side::user(by_player);
            let runs_away = narrator
                .context()
                .battler(runner)
                .is_some_and(|battler| battler.ability == Some(AbilityId::RUN_AWAY));
            let (template, context) = if success && runs_away {
                // `BattleScript_RanAwayUsingMonAbility` names the fleeing
                // battler and its ability.
                let context = narrator.context().user_vs_target(runner);
                (id::PKMNFLEDUSING, context)
            } else if success {
                (id::GOTAWAYSAFELY, narrator.context())
            } else {
                (id::CANTESCAPE, narrator.context())
            };
            vec![table(template, context)]
        }
        BattleEvent::WildFled => {
            let name = narrator.scene().opponent.name.clone();
            let context = narrator.context().with_buffer(0, BattleBuffer::Text(name));
            vec![table(id::WILDPKMNFLED, context)]
        }
        BattleEvent::MoneyGained(amount) => {
            let context = narrator.context().with_buffer(
                0,
                BattleBuffer::Program(vec![BufferOp::Number {
                    value: amount,
                    width: 5,
                }]),
            );
            vec![
                table(id::PLAYERDEFEATEDTRAINER1, narrator.context()),
                table(id::TRAINER1LOSETEXT, narrator.context()),
                table(id::PLAYERGOTMONEY, context),
            ]
        }
        BattleEvent::Ended(BattleOutcome::PlayerLost) => vec![
            table(id::PLAYERWHITEOUT, narrator.context()),
            table(id::PLAYERWHITEOUT2, narrator.context()),
        ],
        BattleEvent::Ended(
            BattleOutcome::PlayerWon | BattleOutcome::PlayerRan | BattleOutcome::WildFled,
        ) => Vec::new(),
        _ => return None,
    };
    Some(requests)
}

/// `BattleScript_TraceActivates` prints `STRINGID_PKMNTRACED` for the holder,
/// naming the copied-from battler (`gActiveBattler`) in buffer 1 and the
/// ability in buffer 2 (`src/battle_util.c:3053`-`:3069`). The holder keeps
/// the copied ability for the messages that follow.
fn trace_copy(narrator: &mut Narrator, by_player: bool, ability: AbilityId) -> NarrationRequest {
    let holder = Side::user(by_player);
    let source = holder.other();
    let (holder_battler, source_battler) = match holder {
        Side::Player => (&mut narrator.scene.player, &narrator.scene.opponent),
        Side::Opponent => (&mut narrator.scene.opponent, &narrator.scene.player),
    };
    let source_name = source_battler.name.clone();
    holder_battler.ability = Some(ability);
    let mut context = narrator
        .context()
        .with_buffer(
            0,
            BattleBuffer::Program(vec![BufferOp::MonNickWithPrefix {
                side: source,
                name: source_name,
            }]),
        )
        .with_buffer(1, BattleBuffer::Program(vec![BufferOp::Ability(ability)]));
    context.scripting = Some(holder);
    context.active = Some(source);
    table(id::PKMNTRACED, context)
}

/// The experience award and the level-ups it brings. The recipient is the
/// Pokémon on the field.
fn experience(narrator: &Narrator, event: &BattleEvent) -> Option<NarrationRequest> {
    let context = narrator
        .context()
        .with_buffer(0, mon_nick(&narrator.scene().player.name));
    let number = |value, width| BattleBuffer::Program(vec![BufferOp::Number { value, width }]);
    match *event {
        BattleEvent::ExpGained { amount, boosted } => {
            // `Cmd_getexp` buffers " a boosted" for a traded recipient's award
            // and an empty string otherwise (`src/battle_script_commands.c:3381`-`:3397`).
            let gained = if boosted {
                id::ABOOSTED
            } else {
                id::EMPTYSTRING4
            };
            let context = context
                .with_buffer(1, BattleBuffer::Program(vec![BufferOp::String(gained)]))
                .with_buffer(2, number(amount, 5));
            Some(table(id::PKMNGAINEDEXP, context))
        }
        BattleEvent::LevelGained { new_level, .. } => {
            // `Cmd_getexp` buffers the recipient's nickname and the new level
            // in three digits (`src/battle_script_commands.c:3450`-`:3463`).
            let context = context.with_buffer(1, number(u32::from(new_level), 3));
            Some(table(id::PKMNGREWTOLV, context))
        }
        _ => None,
    }
}

/// Send-outs and move learning.
fn party(
    narrator: &mut Narrator,
    names: &impl NarrationNames,
    event: &BattleEvent,
) -> Result<Vec<NarrationRequest>, NarrationError> {
    let player_nick = narrator.scene().player.name.clone();
    match *event {
        BattleEvent::TrainerSentOut { species, .. } => {
            let name = send_out(narrator, names, Side::Opponent, species)?;
            let mut context = narrator.context().with_buffer(0, mon_nick(&name));
            context.scripting = Some(Side::Opponent);
            Ok(vec![NarrationRequest {
                template: TemplateId::Special("sText_Trainer1SentOutPkmn2"),
                context,
            }])
        }
        BattleEvent::PlayerSentOut { species, .. } => {
            let name = send_out(narrator, names, Side::Player, species)?;
            let mut context = narrator.context().with_buffer(0, mon_nick(&name));
            context.scripting = Some(Side::Player);
            Ok(vec![NarrationRequest {
                template: TemplateId::Special(player_switch_in(narrator.scene().hp_scale)),
                context,
            }])
        }
        BattleEvent::TracedAbility { by_player, ability } => {
            Ok(vec![trace_copy(narrator, by_player, ability)])
        }
        BattleEvent::MoveLearned { move_id } => {
            // A free slot takes the move without a question: the script goes
            // straight to `BattleScript_LearnedNewMove`'s PKMNLEARNEDMOVE
            // print (`data/battle_scripts_1.s:3182`-`:3188`).
            let context = narrator
                .context()
                .with_buffer(0, mon_nick(&player_nick))
                .with_buffer(1, BattleBuffer::Program(vec![BufferOp::Move(move_id)]));
            Ok(vec![table(id::PKMNLEARNEDMOVE, context)])
        }
        BattleEvent::MoveLearnPrompt { move_id } => {
            let context = narrator
                .context()
                .with_buffer(0, mon_nick(&player_nick))
                .with_buffer(1, BattleBuffer::Program(vec![BufferOp::Move(move_id)]));
            Ok([
                id::TRYTOLEARNMOVE1,
                id::TRYTOLEARNMOVE2,
                id::TRYTOLEARNMOVE3,
            ]
            .map(|template| table(template, context.clone()))
            .to_vec())
        }
        BattleEvent::MoveReplaced {
            learned, forgotten, ..
        } => {
            let with_move = |move_id| {
                narrator
                    .context()
                    .with_buffer(0, mon_nick(&player_nick))
                    .with_buffer(1, BattleBuffer::Program(vec![BufferOp::Move(move_id)]))
            };
            Ok(vec![
                table(id::POOF123, narrator.context()),
                table(id::PKMNFORGOTMOVE, with_move(forgotten)),
                table(id::ANDELLIPSIS, narrator.context()),
                table(id::PKMNLEARNEDMOVE, with_move(learned)),
            ])
        }
        BattleEvent::MoveLearnDeclined { move_id } => {
            let context = narrator
                .context()
                .with_buffer(0, mon_nick(&player_nick))
                .with_buffer(1, BattleBuffer::Program(vec![BufferOp::Move(move_id)]));
            // `BattleScript_AskToLearnMove` asks STOPLEARNINGMOVE after a "no"
            // and prints DIDNOTLEARNMOVE once that is confirmed, both reading
            // the move from buffer 2 (`data/battle_scripts_1.s:3172`-`:3176`).
            Ok(vec![
                table(id::STOPLEARNINGMOVE, context.clone()),
                table(id::DIDNOTLEARNMOVE, context),
            ])
        }
        _ => Err(NarrationError::UnmappedEvent),
    }
}
