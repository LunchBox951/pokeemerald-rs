//! Test-only arithmetic on the **shared** phase stream (`OverworldPhase::rng`), for scenarios
//! whose pinned state depends on how many frames were presented first.
//!
//! Upstream advances the shared RNG once per presented frame, after that frame's callbacks
//! (`src/main.c:360-366`, with `PlayTimeCounter_Update` ahead of the wait at `:131-167`). The
//! port's per-frame draw count is [`FRAME_DRAWS`]; a scenario states its frames through
//! [`FrameDraws`] instead of baking the count into a seed, so the one constant moves every
//! scenario at once.
//!
//! This is not the private object-event stream some fixtures park an NPC on
//! (`object_event_stream_state`, `park_an_npc_mid_delay`): that stream never sees these draws, so
//! it must not appear in a schedule.

use engine::rng::iso_randomize1;

/// Shared-stream draws per presented field frame. Zero until the production draw lands (#4428);
/// every scenario written through this module follows it.
pub(super) const FRAME_DRAWS: usize = 0;

/// `iso_randomize1`'s multiplier, `1_103_515_245`, inverted modulo 2^32.
const MULTIPLIER_INVERSE: u32 = 0xEEB9_EB65;
/// `iso_randomize1`'s additive term.
const INCREMENT: u32 = 24_691;

/// One presented frame: the draws its callbacks make on the shared stream, then whether the frame
/// ends with the per-frame draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameDraws {
    /// Draws made by this frame's callbacks (encounter roll, party construction, a random
    /// facing...), all before the frame's own draw.
    pub callbacks: usize,
    /// Whether the frame draws once it is over. False for a frame that hands the field to a
    /// battle or back (#4429 owns those) and for a call that presents nothing.
    pub field_frame: bool,
}

impl FrameDraws {
    /// An ordinary field frame whose callbacks draw `callbacks` times.
    pub(super) const fn field(callbacks: usize) -> Self {
        Self {
            callbacks,
            field_frame: true,
        }
    }

    /// A frame that never gets the per-frame draw, its callbacks drawing `callbacks` times.
    pub(super) const fn unowned(callbacks: usize) -> Self {
        Self {
            callbacks,
            field_frame: false,
        }
    }
}

/// `count` ordinary field frames whose callbacks draw nothing.
pub(super) fn quiet_field_frames(count: usize) -> Vec<FrameDraws> {
    vec![FrameDraws::field(0); count]
}

/// `state` after `draws` draws on the stream.
pub(super) fn advance_draws(state: u32, draws: usize) -> u32 {
    (0..draws).fold(state, |state, _| iso_randomize1(state))
}

/// The state that `draws` draws on the stream leave as `state`; the inverse of
/// [`advance_draws`]. The generator is a bijection on 32 bits, so every state has one.
pub(super) fn rewind_draws(state: u32, draws: usize) -> u32 {
    (0..draws).fold(state, |state, _| {
        state
            .wrapping_sub(INCREMENT)
            .wrapping_mul(MULTIPLIER_INVERSE)
    })
}

/// The draws `frames` make in total at `frame_draws` per field frame.
pub(super) fn total_draws(frame_draws: usize, frames: &[FrameDraws]) -> usize {
    frames
        .iter()
        .map(|frame| frame.callbacks + if frame.field_frame { frame_draws } else { 0 })
        .sum()
}

/// The stream state after presenting `frames` from `start`: each frame's callbacks draw first,
/// then the frame's own `frame_draws`.
pub(super) fn state_after_frames(start: u32, frame_draws: usize, frames: &[FrameDraws]) -> u32 {
    advance_draws(start, total_draws(frame_draws, frames))
}

/// The seed a scenario must start from so that presenting `frames` reaches `target`. A callback
/// draw that sits between two frames belongs to the frame after it, as callbacks run before the
/// frame draw.
pub(super) fn seed_before_frames(target: u32, frame_draws: usize, frames: &[FrameDraws]) -> u32 {
    rewind_draws(target, total_draws(frame_draws, frames))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::rng::Rng;

    const SEEDS: [u32; 5] = [0, 1, 17, 0x8F3F_CCB1, u32::MAX];

    #[test]
    fn the_inverse_multiplier_undoes_the_generators_multiplier() {
        assert_eq!(MULTIPLIER_INVERSE.wrapping_mul(1_103_515_245), 1);
    }

    #[test]
    fn advancing_follows_the_known_stream_from_seed_zero() {
        // The `Rng` tests in `engine/src/rng.rs` pin the returned halves; these are the states.
        let known = [
            0,
            0x6073,
            0xE97E_7B6A,
            0x5271_3895,
            0x31B0_DDE4,
            0x8E42_5287,
        ];
        for (draws, state) in known.into_iter().enumerate() {
            assert_eq!(advance_draws(0, draws), state, "{draws} draws from zero");
        }
        let mut rng = Rng::new(0);
        for (draws, state) in known.into_iter().enumerate().skip(1) {
            rng.next_u16();
            assert_eq!(rng.state(), state, "the generator after {draws} draws");
        }
    }

    #[test]
    fn rewinding_follows_the_known_stream_back_to_seed_zero() {
        assert_eq!(rewind_draws(0x6073, 1), 0);
        assert_eq!(rewind_draws(0x5271_3895, 3), 0);
        assert_eq!(rewind_draws(0x8E42_5287, 5), 0);
        // Seed zero's own pre-image is a different state that draws into zero.
        assert_ne!(rewind_draws(0, 1), 0);
        assert_eq!(advance_draws(rewind_draws(0, 1), 1), 0);
    }

    #[test]
    fn advance_then_rewind_round_trips_for_every_draw_count() {
        for seed in SEEDS {
            for draws in [0, 1, 2, 3, 15, 100, 2176] {
                assert_eq!(rewind_draws(advance_draws(seed, draws), draws), seed);
                assert_eq!(advance_draws(rewind_draws(seed, draws), draws), seed);
            }
        }
    }

    #[test]
    fn zero_draws_leave_the_state_alone_both_ways() {
        for seed in SEEDS {
            assert_eq!(advance_draws(seed, 0), seed);
            assert_eq!(rewind_draws(seed, 0), seed);
        }
    }

    #[test]
    fn a_draw_count_splits_across_calls_in_either_direction() {
        for seed in SEEDS {
            assert_eq!(
                advance_draws(advance_draws(seed, 4), 3),
                advance_draws(seed, 7)
            );
            assert_eq!(
                rewind_draws(rewind_draws(seed, 4), 3),
                rewind_draws(seed, 7)
            );
        }
    }

    #[test]
    fn a_constant_of_zero_leaves_only_the_callbacks_drawing() {
        let frames = [
            FrameDraws::field(2),
            FrameDraws::field(0),
            FrameDraws::field(1),
        ];
        assert_eq!(total_draws(0, &frames), 3);
        assert_eq!(state_after_frames(0, 0, &frames), 0x5271_3895);
        assert_eq!(state_after_frames(0, 0, &quiet_field_frames(200)), 0);
        assert_eq!(state_after_frames(0, 0, &[]), 0);
    }

    #[test]
    fn a_constant_of_one_adds_one_draw_per_field_frame_after_its_callbacks() {
        let frames = [
            FrameDraws::field(2),
            FrameDraws::field(0),
            FrameDraws::field(1),
        ];
        assert_eq!(total_draws(1, &frames), 6);
        assert_eq!(state_after_frames(0, 1, &frames), advance_draws(0, 6));
        assert_eq!(
            state_after_frames(0, 1, &quiet_field_frames(3)),
            0x5271_3895
        );
        // 200 idle frames advance the stream exactly 200 times, the #4413 probe.
        assert_eq!(
            state_after_frames(0, 1, &quiet_field_frames(200)),
            advance_draws(0, 200)
        );
    }

    #[test]
    fn a_frame_that_is_not_a_field_frame_never_gets_the_frame_draw() {
        let frames = [
            FrameDraws::field(0),
            FrameDraws::unowned(4),
            FrameDraws::field(0),
        ];
        assert_eq!(total_draws(0, &frames), 4);
        assert_eq!(total_draws(1, &frames), 6);
        assert_eq!(total_draws(1, &[FrameDraws::unowned(0)]), 0);
    }

    #[test]
    fn the_seed_for_a_target_state_runs_forward_to_it_at_both_constants() {
        let frames = [
            FrameDraws::field(0),
            FrameDraws::field(3),
            FrameDraws::unowned(2),
            FrameDraws::field(0),
        ];
        for frame_draws in [0, 1] {
            for target in SEEDS {
                let seed = seed_before_frames(target, frame_draws, &frames);
                assert_eq!(state_after_frames(seed, frame_draws, &frames), target);
                let mut rng = Rng::new(seed);
                for _ in 0..total_draws(frame_draws, &frames) {
                    rng.next_u16();
                }
                assert_eq!(rng.state(), target);
            }
        }
    }

    #[test]
    fn the_seed_for_a_target_state_differs_between_the_two_constants() {
        let frames = quiet_field_frames(84);
        assert_eq!(seed_before_frames(17, 0, &frames), 17);
        assert_eq!(seed_before_frames(17, 1, &frames), rewind_draws(17, 84),);
        assert_ne!(seed_before_frames(17, 1, &frames), 17);
    }

    #[test]
    fn a_callback_draw_between_frames_moves_the_seed_by_exactly_that_draw() {
        let quiet = quiet_field_frames(2);
        let with_callback = [FrameDraws::field(0), FrameDraws::field(1)];
        for frame_draws in [0, 1] {
            assert_eq!(
                rewind_draws(seed_before_frames(17, frame_draws, &quiet), 1),
                seed_before_frames(17, frame_draws, &with_callback)
            );
        }
    }
}
