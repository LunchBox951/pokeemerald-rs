//! Turn-engine integration tests (S-6), split by behavior family while
//! exercising only the public `battle` API. Shared scripted-RNG and
//! deterministic-mon fixtures live in `common/mod.rs`.

mod common;

#[path = "turn_engine/absorbing_abilities.rs"]
mod absorbing_abilities;
#[path = "turn_engine/accuracy_down_hit.rs"]
mod accuracy_down_hit;
#[path = "turn_engine/all_stats_up_hit.rs"]
mod all_stats_up_hit;
#[path = "turn_engine/announcement.rs"]
mod announcement;
#[path = "turn_engine/attack_down_hit.rs"]
mod attack_down_hit;
#[path = "turn_engine/attract/mod.rs"]
mod attract;
#[path = "turn_engine/bad_poison.rs"]
mod bad_poison;
#[path = "turn_engine/badge_boosts.rs"]
mod badge_boosts;
#[path = "turn_engine/burn.rs"]
mod burn;
#[path = "turn_engine/burn_move.rs"]
mod burn_move;
#[path = "turn_engine/camouflage.rs"]
mod camouflage;
#[path = "turn_engine/color_change.rs"]
mod color_change;
#[path = "turn_engine/confusion.rs"]
mod confusion;
#[path = "turn_engine/confusion_explosion.rs"]
mod confusion_explosion;
#[path = "turn_engine/cute_charm_contact/mod.rs"]
mod cute_charm_contact;
#[path = "turn_engine/defense_down_hit.rs"]
mod defense_down_hit;
#[path = "turn_engine/defense_up_hit.rs"]
mod defense_up_hit;
#[path = "turn_engine/direct_sleep.rs"]
mod direct_sleep;
#[path = "turn_engine/double_hit.rs"]
mod double_hit;
#[path = "turn_engine/effect_spore_contact/mod.rs"]
mod effect_spore_contact;
#[path = "turn_engine/endeavor.rs"]
mod endeavor;
#[path = "turn_engine/environment.rs"]
mod environment;
#[path = "turn_engine/eruption.rs"]
mod eruption;
#[path = "turn_engine/escape.rs"]
mod escape;
#[path = "turn_engine/fake_out.rs"]
mod fake_out;
#[path = "turn_engine/false_swipe.rs"]
mod false_swipe;
#[path = "turn_engine/first_battle.rs"]
mod first_battle;
#[path = "turn_engine/flail.rs"]
mod flail;
#[path = "turn_engine/flame_body_contact.rs"]
mod flame_body_contact;
#[path = "turn_engine/flinch.rs"]
mod flinch;
#[path = "turn_engine/foresight.rs"]
mod foresight;
#[path = "turn_engine/freeze.rs"]
mod freeze;
#[path = "turn_engine/haze.rs"]
mod haze;
#[path = "turn_engine/leech_seed/mod.rs"]
mod leech_seed;
#[path = "turn_engine/lifecycle.rs"]
mod lifecycle;
#[path = "turn_engine/move_resolution.rs"]
mod move_resolution;
#[path = "turn_engine/move_selection.rs"]
mod move_selection;
#[path = "turn_engine/mud_sport.rs"]
mod mud_sport;
#[path = "turn_engine/obedience.rs"]
mod obedience;
#[path = "turn_engine/oran_berry.rs"]
mod oran_berry;
#[path = "turn_engine/overheat.rs"]
mod overheat;
#[path = "turn_engine/pain_split.rs"]
mod pain_split;
#[path = "turn_engine/paralysis.rs"]
mod paralysis;
#[path = "turn_engine/paralyze_hit.rs"]
mod paralyze_hit;
#[path = "turn_engine/participant_admission.rs"]
mod participant_admission;
#[path = "turn_engine/pipelines.rs"]
mod pipelines;
#[path = "turn_engine/poison_move.rs"]
mod poison_move;
#[path = "turn_engine/poison_player_reserve_admission.rs"]
mod poison_player_reserve_admission;
#[path = "turn_engine/poison_point_contact.rs"]
mod poison_point_contact;
#[path = "turn_engine/poison_residual_ordering.rs"]
mod poison_residual_ordering;
#[path = "turn_engine/poison_status_stats.rs"]
mod poison_status_stats;
#[path = "turn_engine/poison_support.rs"]
mod poison_support;
#[path = "turn_engine/poison_synchronize.rs"]
mod poison_synchronize;
#[path = "turn_engine/poison_tail.rs"]
mod poison_tail;
#[path = "turn_engine/poison_trainer_aftermath.rs"]
mod poison_trainer_aftermath;
#[path = "turn_engine/pressure.rs"]
mod pressure;
#[path = "turn_engine/psych_up.rs"]
mod psych_up;
#[path = "turn_engine/recoil.rs"]
mod recoil;
#[path = "turn_engine/refresh.rs"]
mod refresh;
#[path = "turn_engine/restore_hp.rs"]
mod restore_hp;
#[path = "turn_engine/rollout/mod.rs"]
mod rollout;
#[path = "turn_engine/rough_skin_contact.rs"]
mod rough_skin_contact;
#[path = "turn_engine/shed_skin.rs"]
mod shed_skin;
#[path = "turn_engine/sleep.rs"]
mod sleep;
#[path = "turn_engine/smellingsalt.rs"]
mod smellingsalt;
#[path = "turn_engine/snore.rs"]
mod snore;
#[path = "turn_engine/special_attack_down_hit.rs"]
mod special_attack_down_hit;
#[path = "turn_engine/speed_boost.rs"]
mod speed_boost;
#[path = "turn_engine/speed_down_hit.rs"]
mod speed_down_hit;
#[path = "turn_engine/spite.rs"]
mod spite;
#[path = "turn_engine/stat_changes.rs"]
mod stat_changes;
#[path = "turn_engine/static_contact.rs"]
mod static_contact;
#[path = "turn_engine/status_ability_matrix.rs"]
mod status_ability_matrix;
#[path = "turn_engine/superpower.rs"]
mod superpower;
#[path = "turn_engine/thaw_hit.rs"]
mod thaw_hit;
#[path = "turn_engine/tickle.rs"]
mod tickle;
#[path = "turn_engine/trace.rs"]
mod trace;
#[path = "turn_engine/traded_recipient_exp.rs"]
mod traded_recipient_exp;
#[path = "turn_engine/trainer_battle.rs"]
mod trainer_battle;
#[path = "turn_engine/truant.rs"]
mod truant;
#[path = "turn_engine/turn_order.rs"]
mod turn_order;
#[path = "turn_engine/twineedle.rs"]
mod twineedle;
#[path = "turn_engine/yawn.rs"]
mod yawn;
