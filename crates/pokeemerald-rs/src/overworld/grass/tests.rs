//! The effect's animation, lifetime, and depth, apart from any scene.

use super::*;
use engine::overworld::metatile_behavior::{MB_LONG_GRASS, MB_NORMAL, MB_TALL_GRASS};
use engine::overworld::Direction;

const TILE: TilePos = (5, 4);
const ELEVATION: u8 = 3;

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature `advance` takes for a behaviour lookup"
)]
fn grass_everywhere(_: TilePos) -> Option<u8> {
    Some(MB_TALL_GRASS)
}

/// A player resting on `TILE`, so the effect's owner has not left it.
fn owner_on_tile() -> PlayerState {
    PlayerState::new(TILE, ELEVATION, Direction::East)
}

/// A player resting one tile east of `TILE`, so the owner has left it.
fn owner_gone() -> PlayerState {
    PlayerState::new((TILE.0 + 1, TILE.1), ELEVATION, Direction::East)
}

/// The tiles of `owner` as the effects' owner lookup reports them, for the
/// player's effects only.
fn tiles_of(owner: &PlayerState) -> impl Fn(Owner) -> Option<OwnerTiles> {
    let tiles = (owner.position(), owner.previous_position());
    move |effect_owner| (effect_owner == Owner::Player).then_some(tiles)
}

fn image_after_each_update(mut effects: TallGrassEffects, owner: &PlayerState) -> Vec<u16> {
    (0..60)
        .map(|_| {
            effects.advance(tiles_of(owner), grass_everywhere);
            effects
                .effects
                .first()
                .map_or(u16::MAX, |e| e.animation.image())
        })
        .collect()
}

#[test]
fn a_stepped_on_effect_shows_images_one_to_four_then_the_settled_cell_ten_frames_each() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_step(Owner::Player, TILE, ELEVATION);
    let images = image_after_each_update(effects, &owner_on_tile());
    // `sAnim_TallGrass`: images 1, 2, 3, 4, 0, each for ten updates, the last
    // one held after the animation ends.
    for (update, image) in images.iter().enumerate() {
        let expected = match update {
            0..=9 => 1,
            10..=19 => 2,
            20..=29 => 3,
            30..=39 => 4,
            _ => 0,
        };
        assert_eq!(*image, expected, "after update {}", update + 1);
    }
}

#[test]
fn a_placed_effect_starts_on_the_settled_cell() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_placement(Owner::Player, TILE, ELEVATION);
    assert!(image_after_each_update(effects, &owner_on_tile())
        .iter()
        .all(|&image| image == 0));
}

#[test]
fn the_animation_ends_after_fifty_one_updates_and_a_placed_one_after_eleven() {
    let mut stepped = Animation::fresh();
    let mut placed = Animation::settled();
    let ended_after = |animation: &mut Animation| {
        (1..=60)
            .find(|_| {
                animation.update();
                animation.ended
            })
            .expect("the animation ends")
    };
    assert_eq!(ended_after(&mut stepped), 51);
    assert_eq!(ended_after(&mut placed), 11);
}

#[test]
fn an_effect_whose_owner_left_early_is_removed_on_the_update_after_the_animation_ends() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_step(Owner::Player, TILE, ELEVATION);
    let owner = owner_gone();
    for update in 1..=51 {
        effects.advance(tiles_of(&owner), grass_everywhere);
        assert_eq!(effects.len(), 1, "update {update}");
    }
    effects.advance(tiles_of(&owner), grass_everywhere);
    assert_eq!(effects.len(), 0, "update 52");
}

#[test]
fn an_owner_that_stays_keeps_the_effect_indefinitely() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_step(Owner::Player, TILE, ELEVATION);
    for _ in 0..500 {
        effects.advance(tiles_of(&owner_on_tile()), grass_everywhere);
    }
    assert_eq!(effects.len(), 1);
}

#[test]
fn an_effect_on_a_tile_that_is_no_longer_tall_grass_is_removed_at_once() {
    for behavior in [Some(MB_NORMAL), Some(MB_LONG_GRASS), None] {
        let mut effects = TallGrassEffects::new();
        effects.spawn_step(Owner::Player, TILE, ELEVATION);
        effects.advance(tiles_of(&owner_on_tile()), |_| behavior);
        assert_eq!(effects.len(), 0, "{behavior:?}");
    }
}

fn effect(elevation: u8, on_first_command: bool) -> TallGrassEffect {
    TallGrassEffect {
        serial: 0,
        owner: Owner::Player,
        tile: TILE,
        elevation,
        animation: Animation::fresh(),
        owner_moved: false,
        on_first_command,
        strip_behavior: None,
    }
}

#[test]
fn subpriority_is_the_elevation_base_plus_a_first_command_bias() {
    // Elevation 3 draws from base 115; an effect whose top is row 72 has its
    // bottom at 88, so `(16 - ((88 + 8) >> 4)) * 2 = 20`.
    assert_eq!(effect(3, true).subpriority(112, 72, &[]), 115 + 20 + 4);
    assert_eq!(effect(3, false).subpriority(112, 72, &[]), 115 + 20);
}

/// A 16x32 object, the size of the player and of most people.
fn object(left: i32, top: i32, subpriority: u16) -> DepthObject {
    sized_object(left, top, (16, 32), subpriority)
}

fn sized_object(left: i32, top: i32, (width, height): (i32, i32), subpriority: u16) -> DepthObject {
    DepthObject {
        left,
        top,
        width,
        height,
        subpriority,
    }
}

#[test]
fn a_resting_player_does_not_overlap_the_effect_under_its_feet() {
    // The player's 16x32 top is 56 and its subpriority 136: its body ends at
    // the effect's top edge, and the bounds are strict.
    let player = object(112, 56, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[player]), 135);
}

#[test]
fn an_object_whose_body_overlaps_the_effect_pulls_it_two_behind() {
    let overlapping = object(112, 60, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[overlapping]), 138);
    // One row lower, the object's top reaches the effect's bottom edge.
    let below = object(112, 88, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[below]), 135);
}

#[test]
fn only_an_object_at_or_behind_the_effect_pulls_it() {
    let in_front = object(112, 60, 134);
    assert_eq!(effect(3, false).subpriority(112, 72, &[in_front]), 135);
    let tied = object(112, 60, 135);
    assert_eq!(effect(3, false).subpriority(112, 72, &[tied]), 137);
}

#[test]
fn an_object_must_be_centred_over_the_effect_to_pull_it() {
    // The object's centre is `left + 8`, strictly inside the effect's span.
    let left_edge = object(104, 60, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[left_edge]), 135);
    let right_edge = object(120, 60, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[right_edge]), 135);
    let inside = object(105, 60, 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[inside]), 138);
}

#[test]
fn an_effect_wholly_off_screen_is_not_drawn() {
    assert!(on_screen(112, 72));
    assert!(!on_screen(256, 72));
    assert!(!on_screen(112, 176));
    assert!(!on_screen(-21, 72));
    assert!(on_screen(-20, 72));
}

#[test]
fn an_effect_whose_owner_cannot_be_found_is_removed_at_once() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_placement(Owner::Object(2), TILE, ELEVATION);
    effects.spawn_placement(Owner::Player, TILE, ELEVATION);
    // Only the player answers: the object's slot has no sprite any more.
    effects.advance(tiles_of(&owner_on_tile()), grass_everywhere);
    assert_eq!(effects.len(), 1);
    assert_eq!(effects.effects[0].owner, Owner::Player);
}

#[test]
fn each_effect_is_judged_against_its_own_owners_tiles() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_step(Owner::Object(0), TILE, ELEVATION);
    effects.spawn_step(Owner::Object(1), TILE, ELEVATION);
    // Object 0 stays on the tile; object 1 stands one tile east of it.
    let lookup = |owner| match owner {
        Owner::Object(0) => Some((TILE, TILE)),
        Owner::Object(1) => Some(((TILE.0 + 1, TILE.1), (TILE.0 + 1, TILE.1))),
        _ => None,
    };
    for _ in 0..52 {
        effects.advance(lookup, grass_everywhere);
    }
    assert_eq!(
        effects.len(),
        1,
        "only the owner that left loses its effect"
    );
    assert_eq!(effects.effects[0].owner, Owner::Object(0));
}

/// The effects' OBJs, tagged by palette bank with their creation rank, in the
/// order `order` draws them. Each is tied in every depth key with the others.
fn drawn_ranks(effects: &TallGrassEffects, order: &mut npc::SpriteOrder) -> Vec<u8> {
    let sprites: Vec<npc::DepthSprite> = effects
        .oam_entries(&owner_on_tile(), 0, &[])
        .into_iter()
        .map(|(entry, subpriority, id)| {
            let npc::SpriteId::Effect(serial) = id else {
                panic!("an effect names itself by serial");
            };
            let tagged = SheetSprite::new(
                OamEntry::new(
                    entry.x().unsigned_abs(),
                    entry.y(),
                    0,
                    u8::try_from(serial).unwrap(),
                    BitDepth::Bpp4,
                    false,
                    false,
                    OBJ_SHAPE,
                    OBJ_SIZE,
                    OBJ_PRIORITY,
                    true,
                ),
                0,
            );
            npc::DepthSprite::with_subpriority(tagged, subpriority).with_id(id)
        })
        .collect();
    order
        .order(&sprites)
        .iter()
        .map(|sprite| sprite.palette_bank())
        .collect()
}

/// An effect keeps the draw-order identity it was created with: when an older
/// effect on the same tile expires, a survivor is not renumbered into the
/// expired one's history slot, so it does not jump ahead of a tied effect.
#[test]
fn an_older_effect_expiring_keeps_a_younger_tied_effects_place() {
    let mut effects = TallGrassEffects::new();
    effects.spawn_placement(Owner::Player, TILE, ELEVATION);
    effects.spawn_placement(Owner::Object(7), TILE, ELEVATION);
    effects.spawn_placement(Owner::Player, TILE, ELEVATION);
    let mut order = npc::SpriteOrder::default();
    assert_eq!(drawn_ranks(&effects, &mut order), [0, 1, 2]);

    // The first effect expires, as `advance` drops an ended effect.
    effects.effects.remove(0);
    assert_eq!(
        drawn_ranks(&effects, &mut order),
        [1, 2],
        "the younger player effect stays behind the other owner's"
    );
}

/// The screen x of every effect OBJ `scene` draws for `player`, in draw order.
fn effect_lefts(
    scene: &OverworldScene,
    objects: &ObjectEventCollection,
    player: &PlayerState,
) -> Vec<i16> {
    scene
        .sprites
        .live_entries(objects, player, &EventData::new(), &scene.grass)
        .iter()
        .filter(|sprite| sprite.palette_bank() == GENERAL_1_BANK)
        .map(|sprite| sprite.x())
        .collect()
}

/// A crossing that drops an effect leaves its serial in the carried order
/// history, so the entered scene's next effect must not take that serial: it
/// would inherit the dropped effect's rank on an exact tie instead of starting
/// behind every effect that existed.
#[test]
fn a_dropped_effects_serial_is_not_reused_by_a_crossing_frame_spawn() {
    // The player stands on tile (5, 5), so tile (5 + dx, 5) draws at x = 112 + 16 * dx.
    let player = PlayerState::new((5, 5), ELEVATION, Direction::South);
    let objects = ObjectEventCollection::from_templates(&[]);
    let mut departed =
        crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(20, 20, &[]);
    // Serials 0 and 1 rustle on the player's row, left of it, tied in every
    // depth key; serial 2 belongs to an object the crossing does not keep and
    // is one row lower, so it sorts ahead of both.
    departed
        .grass
        .spawn_placement(Owner::Player, (3, 5), ELEVATION);
    departed
        .grass
        .spawn_placement(Owner::Player, (4, 5), ELEVATION);
    departed
        .grass
        .spawn_placement(Owner::Object(9), (2, 6), ELEVATION);
    assert_eq!(effect_lefts(&departed, &objects, &player), [64, 80, 96]);

    let mut entered =
        crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(20, 20, &[]);
    entered.carry_tall_grass_from(&departed, (0, 0), &objects);
    entered.carry_sprite_order_from(&departed);
    assert_eq!(entered.grass.len(), 2, "the dropped owner's effect is gone");

    // A third effect on the survivors' row, to the player's right.
    entered
        .grass
        .spawn_placement(Owner::Player, (6, 5), ELEVATION);
    assert_eq!(
        effect_lefts(&entered, &objects, &player),
        [80, 96, 128],
        "the new effect draws behind the tied survivors"
    );
}

#[test]
fn a_colocated_16x16_object_does_not_pull_the_effect() {
    // A 16x16 object (e.g. OBJ_EVENT_GFX_ITEM_BALL) standing on the effect's
    // tile: sprite top-left (112, 72), bottom 88, subpriority 115 + 20 + 1.
    // Upstream (`field_effect_helpers.c:1676-1687`): linked centre y = 80,
    // centerToCornerVecY = -8, so yhi = 88 - 8 = 80 and `80 > 80` is false;
    // the effect keeps its own 135.
    let item_ball = sized_object(112, 72, (16, 16), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[item_ball]), 135);
}

#[test]
fn a_16x16_object_pulls_the_effect_only_once_its_centre_passes_the_effects_midline() {
    // `var > yhi` with var = top + 8 and yhi = 80: top 73 is the first row.
    let just_below = sized_object(112, 73, (16, 16), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[just_below]), 138);
    // The 16x32 formula would already have pulled at top 72 and above.
    let above = sized_object(112, 60, (16, 16), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[above]), 135);
    // `lyhi < ylo`: a top at the effect's bottom edge never overlaps.
    let at_bottom = sized_object(112, 88, (16, 16), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[at_bottom]), 135);
}

#[test]
fn an_objects_centre_follows_its_width() {
    // A 32-wide object's centre is `left + 16`: left 96 puts it on the
    // effect's left edge (112, excluded) and left 97 just inside it.
    let on_edge = sized_object(96, 60, (32, 32), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[on_edge]), 135);
    let inside = sized_object(97, 60, (32, 32), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[inside]), 138);
    // A 16-wide object at left 97 has its centre at 105, outside the effect.
    let narrow = sized_object(97, 60, (16, 32), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[narrow]), 135);
}

#[test]
fn a_taller_object_reaches_the_effect_from_further_above() {
    // A 48x48 truck: centre row top + 24 must pass 88 - 24 = 64.
    let reaching = sized_object(96, 41, (48, 48), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[reaching]), 138);
    let short = sized_object(96, 40, (48, 48), 136);
    assert_eq!(effect(3, false).subpriority(112, 72, &[short]), 135);
}

/// What the effect's overlap scan sees when two objects both pull it, in the
/// two orders a collection can hold them in.
mod overlap_scan_order {
    use super::*;
    use crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites_and_events as scene_with_events;
    use assets::{MapEvents, MapId, MovementType, ObjectEvent, TrainerType};

    const PLAYER_AT: TilePos = (5, 5);
    /// The row one above the objects' tile, whose effect is the one they overlap: a 16x32 object
    /// pulls the effect on the tile directly above its own.
    const EFFECT_AT: TilePos = (5, 3);
    const OBJECTS_AT: (i16, i16) = (5, 4);
    /// Elevation 13 has subpriority base 0, so both objects sit at or behind the effect and
    /// qualify; the objects' own elevations then set two different subpriorities.
    const EFFECT_ELEVATION: u8 = 13;
    /// Subpriority base 115, OBJ priority 2.
    const FRONT_ELEVATION: u8 = 3;
    /// Subpriority base 83, OBJ priority 1, so a different subpriority and a draw position
    /// that always leads the effect's.
    const BACK_ELEVATION: u8 = 4;
    const ELEVATED_GFX: &str = "OBJ_EVENT_GFX_TWIN";

    fn template(local_id: u8, elevation: u8) -> ObjectEvent {
        ObjectEvent {
            local_id,
            graphics_id: ELEVATED_GFX,
            x: OBJECTS_AT.0,
            y: OBJECTS_AT.1,
            elevation,
            movement_type: MovementType::FaceDown,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: TrainerType::None,
            trainer_sight_or_berry_tree_id: "0",
            script: None,
            flag: "0",
        }
    }

    fn events(templates: Vec<ObjectEvent>) -> &'static MapEvents {
        Box::leak(Box::new(MapEvents {
            id: MapId("MAP_ROUTE122"),
            shared_events_map: None,
            object_events: Box::leak(templates.into_boxed_slice()),
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
        }))
    }

    fn scene(events: &'static MapEvents) -> OverworldScene {
        scene_with_effect_at(events, EFFECT_AT)
    }

    fn scene_with_effect_at(events: &'static MapEvents, effect_at: TilePos) -> OverworldScene {
        let mut scene = scene_with_events(20, 20, &[], events, &["twin"]);
        scene
            .grass
            .spawn_placement(Owner::Player, effect_at, EFFECT_ELEVATION);
        scene
    }

    fn player() -> PlayerState {
        PlayerState::new(PLAYER_AT, ELEVATION, Direction::South)
    }

    /// `templates` admitted as map load admits them, then restored with the object slots
    /// `slot_of` gives each local id: the state a late admission or a slot reuse leaves.
    fn collection_with_slots(
        events: &'static MapEvents,
        slot_of: impl Fn(u8) -> usize,
    ) -> ObjectEventCollection {
        let mut admitted = ObjectEventCollection::from_templates(events.object_events);
        assert!(admitted.admit_on_map_load(PLAYER_AT, &EventData::new()));
        let mut saved = admitted.saved_objects();
        for object in &mut saved {
            object.object_slot = slot_of(object.local_id);
        }
        let mut objects = ObjectEventCollection::from_templates(events.object_events);
        assert_eq!(
            objects.restore_saved(&saved, PLAYER_AT, |_, _| None),
            saved.len()
        );
        objects
    }

    /// The effect's index in the draw order, and how many OBJs are drawn.
    fn effect_draw_position(
        scene: &OverworldScene,
        objects: &ObjectEventCollection,
    ) -> (usize, usize) {
        let drawn = scene
            .sprites
            .live_entries(objects, &player(), &EventData::new(), &scene.grass);
        let effect = drawn
            .iter()
            .position(|sprite| sprite.palette_bank() == GENERAL_1_BANK)
            .expect("the effect is on screen and drawn");
        (effect, drawn.len())
    }

    #[test]
    fn the_lower_slot_pulls_the_effect_though_it_is_declared_later() {
        // Local id 1 (front, subpriority 134) is declared first and takes slot 2; local id 2
        // (back, subpriority 102) takes slot 1. Upstream's scan reaches slot 1 first, so the
        // effect copies 102 + 2 and draws ahead of the front object, behind the back one.
        let events = events(vec![
            template(1, FRONT_ELEVATION),
            template(2, BACK_ELEVATION),
        ]);
        let scene = scene(events);
        let objects = collection_with_slots(events, |local_id| if local_id == 1 { 2 } else { 1 });
        assert_eq!(objects.get(1).unwrap().object_slot(), Some(2));
        assert_eq!(objects.get(2).unwrap().object_slot(), Some(1));
        assert_eq!(
            effect_draw_position(&scene, &objects),
            (1, 4),
            "behind the back object, ahead of the player and the front object"
        );
    }

    #[test]
    fn declaration_order_agreeing_with_slot_order_gives_the_same_pull() {
        let events = events(vec![
            template(1, FRONT_ELEVATION),
            template(2, BACK_ELEVATION),
        ]);
        let scene = scene(events);
        // Slots follow declaration: the front object is reached first and the effect copies 134 + 2.
        let objects = collection_with_slots(events, |local_id| usize::from(local_id));
        assert_eq!(
            effect_draw_position(&scene, &objects),
            (3, 4),
            "behind every other sprite"
        );
    }

    #[test]
    fn a_carried_object_in_the_lower_slot_pulls_the_effect_ahead_of_the_entered_maps_template() {
        // After a crossing the entered map's templates are declared first and the carried
        // objects follow, whatever slots they hold. The carried back object keeps slot 1; the
        // entered map's front object is admitted into slot 2 and is listed ahead of it.
        const DEPARTED: MapId = MapId("MAP_ROUTE101");
        let carried_template: &'static ObjectEvent =
            Box::leak(Box::new(template(7, BACK_ELEVATION)));
        let events = events(vec![template(1, FRONT_ELEVATION)]);
        let scene = scene(events);
        let mut admitted = ObjectEventCollection::from_templates(events.object_events);
        assert!(admitted.admit_on_map_load(PLAYER_AT, &EventData::new()));
        let mut saved = admitted.saved_objects();
        assert_eq!(saved.len(), 1);
        saved[0].object_slot = 2;
        let mut carried = saved[0];
        carried.origin = Some(DEPARTED);
        carried.local_id = 7;
        carried.object_slot = 1;
        carried.state.elevation = BACK_ELEVATION;
        carried.state.previous_elevation = BACK_ELEVATION;
        saved.push(carried);
        let mut objects = ObjectEventCollection::from_templates(events.object_events);
        assert_eq!(
            objects.restore_saved(&saved, PLAYER_AT, |map, local_id| {
                (map == DEPARTED && local_id == 7).then_some(carried_template)
            }),
            2
        );
        let slots: Vec<Option<usize>> = objects.iter().map(|live| live.object_slot()).collect();
        assert_eq!(
            slots,
            [Some(2), Some(1)],
            "declared front first, carried back in slot 1"
        );
        assert_eq!(effect_draw_position(&scene, &objects), (1, 4));
    }

    #[test]
    fn the_player_at_slot_zero_pulls_the_effect_before_any_object() {
        // The effect one tile above the player is overlapped by the player (subpriority 136) and
        // by a back object (102) on the player's tile, which holds slot 1. The player's slot is
        // the lower, so the effect copies 136 + 2 and draws behind both.
        let events = events(vec![ObjectEvent {
            y: OBJECTS_AT.1 + 1,
            ..template(1, BACK_ELEVATION)
        }]);
        let scene = scene_with_effect_at(events, (PLAYER_AT.0, PLAYER_AT.1 - 1));
        let objects = collection_with_slots(events, |_| 1);
        assert_eq!(effect_draw_position(&scene, &objects), (2, 3));
    }

    #[test]
    fn an_effect_nothing_overlaps_keeps_its_own_subpriority() {
        let events = events(vec![]);
        let scene = scene(events);
        let objects = ObjectEventCollection::from_templates(events.object_events);
        assert_eq!(effect_draw_position(&scene, &objects), (0, 2));
    }
}
