//! Which battle table animations still play for a battler behind a Substitute.
//!
//! `TryHandleLaunchBattleTableAnimation`
//! (`pokeemerald/src/battle_gfx_sfx_util.c:458-470`) skips a general-table
//! animation for a battler behind a Substitute unless
//! `ShouldAnimBeDoneRegardlessOfSubstitute` (`:505-519`) names its ID. The
//! constants below are those names, with the values of
//! `include/constants/battle_anim.h:357-374`. Launching the animation and the
//! other checks around it are not ported.

/// The Substitute doll fading out.
pub const B_ANIM_SUBSTITUTE_FADE: u8 = 2;
/// Rain that is still falling.
pub const B_ANIM_RAIN_CONTINUES: u8 = 10;
/// Sunlight that is still strong.
pub const B_ANIM_SUN_CONTINUES: u8 = 11;
/// A sandstorm that is still raging.
pub const B_ANIM_SANDSTORM_CONTINUES: u8 = 12;
/// Hail that is still falling.
pub const B_ANIM_HAIL_CONTINUES: u8 = 13;
/// Snatch taking another battler's move.
pub const B_ANIM_SNATCH_MOVE: u8 = 17;

/// Whether the general-table animation `anim_id` plays even though the battler
/// is behind a Substitute.
#[must_use]
pub fn plays_behind_substitute(anim_id: u8) -> bool {
    matches!(
        anim_id,
        B_ANIM_SUBSTITUTE_FADE
            | B_ANIM_RAIN_CONTINUES
            | B_ANIM_SUN_CONTINUES
            | B_ANIM_SANDSTORM_CONTINUES
            | B_ANIM_HAIL_CONTINUES
            | B_ANIM_SNATCH_MOVE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_six_of_all_table_animation_ids_play_behind_a_substitute() {
        let playing: Vec<u8> = (0..=u8::MAX)
            .filter(|&anim_id| plays_behind_substitute(anim_id))
            .collect();

        assert_eq!(playing, [2, 10, 11, 12, 13, 17]);
    }

    #[test]
    fn each_named_id_has_its_upstream_value() {
        assert_eq!(B_ANIM_SUBSTITUTE_FADE, 2);
        assert_eq!(B_ANIM_RAIN_CONTINUES, 10);
        assert_eq!(B_ANIM_SUN_CONTINUES, 11);
        assert_eq!(B_ANIM_SANDSTORM_CONTINUES, 12);
        assert_eq!(B_ANIM_HAIL_CONTINUES, 13);
        assert_eq!(B_ANIM_SNATCH_MOVE, 17);
    }
}
