//! `WAIT_SE` frame timing (`pokeemerald/src/text.c:943-961`, `:1023-1025`,
//! `:1211-1214`).
//!
//! The control ends its frame whether or not an effect is playing, the frame
//! that finds none playing ends too, and the reveal delay reloaded ahead of
//! the control is still owed afterwards.

use super::tests::{blank_sheet_pixels, decode_tokens, press_a, synthetic_sheet, ENCODED_A};
use super::*;
use assets::fonts::{FontId, OwnedFontGlyphSheet};

const EXT: u8 = crate::text::EXT_CTRL_CODE_BEGIN;
const WAIT_SE: u8 = crate::text::EXT_CTRL_CODE_WAIT_SE;
const PROMPT_CLEAR: u8 = crate::text::CHAR_PROMPT_CLEAR;
const EOS: u8 = crate::text::EOS;
const ORIGIN: PixelPos = (3, 1);

fn printer(bytes: &[u8], speed: TextSpeed) -> Printer<OwnedFontGlyphSheet> {
    let pixels = blank_sheet_pixels();
    let sheet = synthetic_sheet(&pixels, FontId::Normal).to_owned_sheet();
    Printer::new(decode_tokens(bytes), sheet, speed, ORIGIN)
}

fn mark(event: &TickEvent) -> char {
    match event {
        TickEvent::Idle => '.',
        TickEvent::Glyph(_) => 'G',
        TickEvent::AwaitingClear => 'c',
        TickEvent::Cleared => 'C',
        TickEvent::Finished => 'F',
        other => panic!("unexpected event {other:?}"),
    }
}

/// One mark per frame: `playing` frames with an effect playing, then `silent`
/// frames without.
fn frames(printer: &mut Printer<OwnedFontGlyphSheet>, playing: usize, silent: usize) -> String {
    (0..playing + silent)
        .map(|frame| mark(&printer.tick_with_sound_effect(PrinterInput::none(), frame < playing)))
        .collect()
}

#[test]
fn the_wait_holds_while_an_effect_plays_and_releases_when_it_ends() {
    let mut printer = printer(&[EXT, WAIT_SE, ENCODED_A, EOS], TextSpeed::Fast);

    assert_eq!(frames(&mut printer, 60, 0), ".".repeat(60));
    assert_eq!(printer.cursor(), ORIGIN);
    assert_eq!(frames(&mut printer, 0, 3), ".GF");
}

#[test]
fn a_wait_with_no_effect_playing_costs_its_entry_and_release_frames_only() {
    let stream = [EXT, WAIT_SE, ENCODED_A, EOS];
    for speed in [TextSpeed::Fast, TextSpeed::Instant] {
        assert_eq!(frames(&mut printer(&stream, speed), 0, 4), "..GF");

        let mut silent = printer(&stream, speed);
        let marks: String = (0..4)
            .map(|_| mark(&silent.tick(PrinterInput::none())))
            .collect();
        assert_eq!(marks, "..GF");
    }
}

#[test]
fn an_effect_starting_after_the_entry_frame_still_holds_the_printer() {
    let mut printer = printer(&[EXT, WAIT_SE, ENCODED_A, EOS], TextSpeed::Fast);

    let marks: String = [false, true, false, false, false]
        .into_iter()
        .map(|playing| mark(&printer.tick_with_sound_effect(PrinterInput::none(), playing)))
        .collect();

    assert_eq!(marks, "...GF");
}

#[test]
fn the_reveal_delay_reloaded_ahead_of_the_wait_is_still_owed_after_it() {
    let stream = [EXT, WAIT_SE, ENCODED_A, EOS];
    let cases = [
        (printer(&stream, TextSpeed::Mid), 3),
        (printer(&stream, TextSpeed::Slow), 7),
        (printer(&stream, TextSpeed::Mid).with_auto_scroll(), 3),
        (printer(&stream, TextSpeed::Slow).with_auto_scroll(), 3),
    ];

    for (mut printer, delay) in cases {
        let owed = ".".repeat(delay);
        assert_eq!(
            frames(&mut printer, 20, 2 * delay + 3),
            format!("{}.{owed}G{owed}F", ".".repeat(20))
        );
    }
}

#[test]
fn a_page_prompt_behind_the_wait_takes_no_press_made_during_it() {
    let mut printer = printer(
        &[ENCODED_A, EXT, WAIT_SE, PROMPT_CLEAR, EOS],
        TextSpeed::Fast,
    );
    assert_eq!(frames(&mut printer, 1, 0), "G");

    for playing in [true, true, false] {
        assert_eq!(
            printer.tick_with_sound_effect(press_a(), playing),
            TickEvent::Idle
        );
    }

    assert_eq!(frames(&mut printer, 0, 2), "cc");
    assert_eq!(printer.tick(press_a()), TickEvent::Cleared);
    assert_eq!(frames(&mut printer, 0, 1), "F");
}

#[test]
fn auto_scroll_neither_times_out_the_wait_nor_shortens_the_prompt_behind_it() {
    let mut printer = printer(
        &[EXT, WAIT_SE, PROMPT_CLEAR, ENCODED_A, EOS],
        TextSpeed::Fast,
    )
    .with_auto_scroll();

    assert_eq!(frames(&mut printer, 61, 1), ".".repeat(62));
    assert_eq!(
        frames(&mut printer, 0, 53),
        format!("{}CGF", "c".repeat(50))
    );
}

#[test]
fn a_press_during_the_wait_latches_no_speed_up() {
    let mut printer =
        printer(&[EXT, WAIT_SE, ENCODED_A, EOS], TextSpeed::Mid).with_ab_speed_up_print();
    let pressed = PrinterInput {
        a_held: true,
        ..press_a()
    };
    let held = PrinterInput {
        a_held: true,
        ..PrinterInput::none()
    };

    let marks: String = [true, true, false, false, false, false, false]
        .into_iter()
        .map(|playing| {
            let input = if playing { pressed } else { held };
            mark(&printer.tick_with_sound_effect(input, playing))
        })
        .collect();

    assert_eq!(marks, "......G");
}

#[test]
fn a_latched_speed_up_skips_the_delay_owed_but_not_the_wait() {
    let mut printer = printer(&[ENCODED_A, EXT, WAIT_SE, ENCODED_A, EOS], TextSpeed::Mid)
        .with_ab_speed_up_print();
    assert_eq!(frames(&mut printer, 0, 1), "G");
    let held = PrinterInput {
        a_held: true,
        ..press_a()
    };

    let marks: String = [true, true, true, false, false]
        .into_iter()
        .map(|playing| mark(&printer.tick_with_sound_effect(held, playing)))
        .collect();

    assert_eq!(marks, "....G");
}

#[test]
fn restart_abandons_a_wait_in_progress() {
    let mut printer = printer(&[EXT, WAIT_SE, ENCODED_A, EOS], TextSpeed::Fast);
    assert_eq!(frames(&mut printer, 2, 0), "..");

    printer.restart(decode_tokens(&[ENCODED_A, EOS]));

    assert_eq!(frames(&mut printer, 2, 0), "GF");
}
