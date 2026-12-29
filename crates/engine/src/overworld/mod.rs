//! On-foot movement, map and object queries, collision, warps, wild encounters, trainer sight, and background-event targets.

pub mod abandoned_ship_keys;
pub mod background_event;
pub mod braille_puzzles;
pub mod collision;
pub mod cycling_road;
pub mod dept_store_floor;
pub mod direction;
pub mod interaction;
pub mod last_warp;
pub mod lottery_corner;
pub mod map_runtime;
pub mod metatile_behavior;
pub mod metatile_interaction;
pub mod object_event;
#[cfg(test)]
pub(crate) mod object_event_harness;
pub mod player;
pub mod regice_puzzle;
pub mod rusturf_tunnel;
pub mod slot_machine_luck;
pub mod ss_tidal;
pub mod trainer_sight;
pub mod warp;
pub mod wild_encounter;

pub use background_event::{
    resolve_background_event, BackgroundEventTarget, HiddenItemContext, SecretBaseContext,
};
pub use collision::{
    directionally_impassable, elevation_mismatch, elevations_compatible, Collision,
    ELEVATION_MULTI_LEVEL, ELEVATION_TRANSITION,
};
pub use direction::Direction;
pub use interaction::{select_interaction_target, InteractionTarget, ObjectInteraction};
pub use map_runtime::{
    ConnectedMapData, ConnectionCrossing, MapRuntime, NoConnectedMaps, NUM_METATILES_IN_PRIMARY,
};
pub use metatile_interaction::{classify_metatile_interaction, MetatileInteractionTarget};
pub use object_event::{
    blocking_object_event_at, facing_object_event, initial_facing_direction,
    object_event_is_in_view, object_event_is_visible, trainer_facing_movement_type,
    visible_object_event_at, visible_object_events, ObjectEventState,
};
pub use player::{
    ForcedMat, PlayerState, StepOutcome, TilePos, BUMP_IN_PLACE_FRAMES, MAT_JUMP_FRAMES,
    RUN_FRAMES_PER_TILE, SLIDE_FRAMES_PER_TILE, TURN_IN_PLACE_FRAMES, WALK_FRAMES_PER_TILE,
    WALK_SLOW_FRAMES_PER_TILE,
};
pub use regice_puzzle::should_do_braille_regice_puzzle;
pub use trainer_sight::trainer_can_see_player;
pub use warp::{
    resolve_warp_event, trigger_animated_door_warp, trigger_arrow_warp, trigger_door_warp,
    trigger_escalator_warp, warp_destination_position, warp_in_facing, WarpTrigger,
};
pub use wild_encounter::{
    standard_wild_encounter, WildEncounter, WildEncounterState, WILD_ENCOUNTER_IMMUNITY_STEPS,
};
