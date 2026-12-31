//! Sepia palette tint (S-2), modelling `TintPalette_SepiaTone`
//! (`pokeemerald/src/palette.c:887-909`).

use crate::palette::Bgr555;

// Upstream's 8.8 fixed-point factors, each truncated rather than rounded
// (`pokeemerald/include/global.h:61`).
const RED_WEIGHT: u16 = 76;
const GREEN_WEIGHT: u16 = 151;
const BLUE_WEIGHT: u16 = 29;
const RED_TONE: u16 = 307;
const GREEN_TONE: u16 = 256;
const BLUE_TONE: u16 = 240;

const CHANNEL_MAX: u16 = 31;

/// Replaces each colour in `palette` with its sepia tone, leaving bit 15 clear.
pub fn tint_palette_sepia_tone(palette: &mut [Bgr555]) {
    for color in palette {
        *color = sepia(*color);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "red is clamped to 31, and green and blue cannot exceed it"
)]
fn sepia(color: Bgr555) -> Bgr555 {
    let gray = (RED_WEIGHT * u16::from(color.r5())
        + GREEN_WEIGHT * u16::from(color.g5())
        + BLUE_WEIGHT * u16::from(color.b5()))
        >> 8;
    let toned = |tone: u16| (tone * gray) >> 8;

    Bgr555::from_channels(
        toned(RED_TONE).min(CHANNEL_MAX) as u8,
        toned(GREEN_TONE) as u8,
        toned(BLUE_TONE) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::tint_palette_sepia_tone;
    use crate::palette::Bgr555;

    fn oracle(raw: u16) -> u16 {
        let word = u32::from(raw);
        let (red, green, blue) = (word % 32, word / 32 % 32, word / 1024 % 32);
        let gray = (76 * red + 151 * green + 29 * blue) / 256;
        let toned_red = (307 * gray / 256).min(31);
        let toned_green = 256 * gray / 256;
        let toned_blue = 240 * gray / 256;
        u16::try_from(toned_red + 32 * toned_green + 1024 * toned_blue).unwrap()
    }

    fn tint_one_colour_slice(r: u8, g: u8, b: u8) -> Bgr555 {
        let mut palette = [Bgr555::from_channels(r, g, b)];
        tint_palette_sepia_tone(&mut palette);
        palette[0]
    }

    fn varied_colors<const N: usize>() -> [Bgr555; N] {
        let mut raw = 0x1234_u16;
        std::array::from_fn(|_| {
            raw = raw.wrapping_mul(25173).wrapping_add(13849);
            Bgr555::from_raw(raw)
        })
    }

    #[test]
    fn every_colour_matches_the_integer_oracle() {
        for raw in 0..=0x7FFF_u16 {
            let mut palette = [Bgr555::from_raw(raw)];
            tint_palette_sepia_tone(&mut palette);
            assert_eq!(palette[0].raw(), oracle(raw), "input {raw:#06x}");
        }
    }

    #[test]
    fn red_clamps_from_gray_27_but_not_at_gray_26() {
        assert_eq!(
            tint_one_colour_slice(26, 26, 26),
            Bgr555::from_channels(31, 26, 24)
        );
        assert_eq!(
            tint_one_colour_slice(27, 27, 27),
            Bgr555::from_channels(31, 27, 25)
        );
    }

    #[test]
    fn black_white_and_primaries_take_their_sepia_tones() {
        assert_eq!(
            tint_one_colour_slice(0, 0, 0),
            Bgr555::from_channels(0, 0, 0)
        );
        assert_eq!(
            tint_one_colour_slice(31, 31, 31),
            Bgr555::from_channels(31, 31, 29)
        );
        assert_eq!(
            tint_one_colour_slice(31, 0, 0),
            Bgr555::from_channels(10, 9, 8)
        );
        assert_eq!(
            tint_one_colour_slice(0, 31, 0),
            Bgr555::from_channels(21, 18, 16)
        );
        assert_eq!(
            tint_one_colour_slice(0, 0, 31),
            Bgr555::from_channels(3, 3, 2)
        );
    }

    #[test]
    fn an_empty_run_is_accepted() {
        let mut palette: [Bgr555; 0] = [];
        tint_palette_sepia_tone(&mut palette);
        assert_eq!(palette, []);
    }

    #[test]
    fn only_the_selected_96_colour_run_changes() {
        let original: [Bgr555; 128] = varied_colors();
        let mut palette = original;
        let run = 8..104;

        tint_palette_sepia_tone(&mut palette[run.clone()]);

        assert_eq!(palette[..run.start], original[..run.start]);
        assert_eq!(palette[run.end..], original[run.end..]);
        for index in run {
            assert_eq!(
                palette[index].raw(),
                oracle(original[index].raw()),
                "index {index}"
            );
        }
    }
}
