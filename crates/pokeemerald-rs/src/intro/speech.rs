//! Birch's eight-page introduction dialogue, read from the asset pack.
//!
//! The pack's intro-speech table holds each message as a Gen-3 token stream
//! (`assets::pack::IntroSpeechTable`). [`pages`] decodes the streams in display
//! order and substitutes the player's name for each `{PLAYER}` placeholder
//! while the pages are built, because the naming screen is not yet part of the
//! introduction scene. No page text lives in this crate.
use assets::pack::{IntroSpeechError, IntroSpeechTable, INTRO_SPEECH_COUNT, INTRO_SPEECH_LABELS};
use engine::text::{self, Token};

/// Number of dialogue pages in Birch's introduction.
pub const NUM_PAGES: usize = INTRO_SPEECH_COUNT;

/// The buffered-string selector `{KUN}`, which the English text expands to
/// nothing (`pokeemerald/src/string_util.c:448`, `src/strings.c:8`).
const PLACEHOLDER_KUN: u8 = 0x05;

/// Whether each page's prompts are real `\p` prompts that upstream's text
/// printer draws the down arrow for (`pokeemerald/src/text.c:787-882`), per
/// `pokeemerald/data/text/birch_speech.inc` and `src/main_menu.c`.
///
/// A page whose message ends in `$` with no `\p` shows no arrow upstream; the
/// closing [`Token::PromptClear`] [`pages`] appends to it only stands in for a
/// wait or transition the intro does not model, so it draws none:
///
/// | page | message                                 | arrow |
/// |------|-----------------------------------------|-------|
/// | 0    | `gText_Birch_Welcome`, `\p` x4          | yes   |
/// | 1    | `gText_ThisIsAPokemon`, a 96-frame pause then one `\p` | yes |
/// | 2    | `gText_Birch_MainSpeech`, `\p`/`\l`     | yes   |
/// | 3    | `gText_Birch_AndYouAre` ends in `$`; `Task_NewGameBirchSpeech_AndYouAre` holds | no |
/// | 4    | `gText_Birch_WhatsYourName` ends in `$`; `Task_NewGameBirchSpeech_WaitPressBeforeNameChoice` (`main_menu.c:1588-1595`) waits | no |
/// | 5    | `gText_Birch_SoItsPlayer` ends in `$`; the Yes/No menu follows | no |
/// | 6    | `gText_Birch_YourePlayer`, `\p`/`\l`    | yes   |
/// | 7    | `gText_Birch_AreYouReady`, `\p` x4      | yes   |
const PAGE_DRAWS_DOWN_ARROW: [bool; NUM_PAGES] =
    [true, true, true, false, false, false, true, true];

/// Whether `page`'s prompts draw the printer's down arrow; see
/// [`PAGE_DRAWS_DOWN_ARROW`] for each page's upstream basis. A page index past
/// the last page draws none.
#[must_use]
pub(crate) fn page_draws_down_arrow(page: usize) -> bool {
    PAGE_DRAWS_DOWN_ARROW.get(page).copied().unwrap_or(false)
}

/// Builds every dialogue page in display order from `table`, writing
/// `player_name` wherever a message names the player and nothing where it
/// carries the English-empty `{KUN}` suffix.
///
/// A page whose message ends without a prompt gets a [`Token::PromptClear`] before
/// its [`Token::End`] so it holds for a press, as the omitted transition does
/// upstream.
///
/// # Errors
///
/// [`IntroSpeechError::MalformedString`] for a message the text decoder
/// rejects.
pub(crate) fn pages(
    table: &IntroSpeechTable<'_>,
    player_name: &str,
) -> Result<[Vec<Token>; NUM_PAGES], IntroSpeechError> {
    let mut pages = std::array::from_fn(|_| Vec::new());
    for (position, (page, label)) in pages.iter_mut().zip(INTRO_SPEECH_LABELS).enumerate() {
        let stream = table
            .speech(label)
            .ok_or(IntroSpeechError::MissingLabel { position })?;
        let decoded = text::decode(stream).map_err(|_| IntroSpeechError::MalformedString {
            position,
            detail: "stream has a byte the text decoder rejects",
        })?;
        *page = build_page(decoded, player_name);
    }
    Ok(pages)
}

fn build_page(decoded: Vec<Token>, player_name: &str) -> Vec<Token> {
    let mut page: Vec<Token> = Vec::with_capacity(decoded.len());
    for token in decoded {
        match token {
            Token::Placeholder(text::PLACEHOLDER_PLAYER) => {
                page.extend(player_name.chars().map(Token::Char));
            }
            Token::Placeholder(PLACEHOLDER_KUN) => {}
            Token::End
                if !matches!(page.last(), Some(Token::PromptClear | Token::PromptScroll)) =>
            {
                page.extend([Token::PromptClear, Token::End]);
            }
            other => page.push(other),
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_test_support::{intro_speech_table_bytes, invented_intro_speech_streams};
    use engine::text::EXT_CTRL_CODE_PAUSE;

    fn adapt(
        streams: &[Vec<u8>; NUM_PAGES],
        player_name: &str,
    ) -> Result<[Vec<Token>; NUM_PAGES], IntroSpeechError> {
        let bytes = intro_speech_table_bytes(streams);
        pages(&IntroSpeechTable::decode(&bytes).unwrap(), player_name)
    }

    fn chars(text: &str) -> Vec<Token> {
        text.chars().map(Token::Char).collect()
    }

    fn pause(frames: u8) -> Token {
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_PAUSE,
            args: vec![frames],
        }
    }

    /// The pages [`invented_intro_speech_streams`] must adapt to, written out
    /// independently of the adapter. The apostrophe is the codec's canonical
    /// typographic form.
    fn expected_invented_pages(name: &str) -> [Vec<Token>; NUM_PAGES] {
        let clear_end = || vec![Token::PromptClear, Token::End];
        [
            [
                chars("Lantern zero here"),
                vec![Token::PromptClear],
                chars("Next lantern"),
                clear_end(),
            ]
            .concat(),
            [chars("Copper one"), vec![pause(40)], clear_end()].concat(),
            [
                chars("Silver two"),
                vec![Token::Newline],
                chars("rows"),
                vec![Token::PromptScroll],
                chars("scrolled"),
                clear_end(),
            ]
            .concat(),
            [chars("Amber three?"), clear_end()].concat(),
            [chars("Indigo four?"), clear_end()].concat(),
            [
                chars("Pilot\u{2019}s "),
                chars(name),
                chars("?"),
                clear_end(),
            ]
            .concat(),
            [
                chars("Cobalt "),
                chars(name),
                vec![Token::PromptClear],
                chars("six"),
                clear_end(),
            ]
            .concat(),
            [chars("Orbit seven"), clear_end()].concat(),
        ]
    }

    #[test]
    fn pages_follow_the_inventory_order_with_the_name_written_into_both_name_pages() {
        for name in [crate::new_game::DEFAULT_PLAYER_NAME, "NOVA"] {
            assert_eq!(
                adapt(&invented_intro_speech_streams(), name).unwrap(),
                expected_invented_pages(name),
                "name {name}"
            );
        }
    }

    #[test]
    fn the_page_order_is_the_inventory_order_not_the_construction_order() {
        let streams = invented_intro_speech_streams();
        let reversed = IntroSpeechTable::from_entries(
            INTRO_SPEECH_LABELS
                .into_iter()
                .zip(streams.iter().map(Vec::as_slice))
                .rev(),
        )
        .unwrap();
        assert_eq!(
            pages(&reversed, "NOVA").unwrap(),
            expected_invented_pages("NOVA")
        );
    }

    #[test]
    fn only_a_page_without_a_real_prompt_gains_a_closing_wait() {
        let mut streams = invented_intro_speech_streams();
        // Neither a pause length other than the invented one nor a lone
        // closing prompt may be doubled or rewritten.
        streams[1] =
            engine::text::encode(&[Token::Char('A'), pause(7), Token::PromptClear, Token::End])
                .unwrap();
        let pages = adapt(&streams, "NOVA").unwrap();
        assert_eq!(
            pages[1],
            vec![Token::Char('A'), pause(7), Token::PromptClear, Token::End]
        );
        for page in [3, 4, 5] {
            assert_eq!(pages[page].iter().rev().nth(1), Some(&Token::PromptClear));
            assert_eq!(pages[page].last(), Some(&Token::End));
        }
    }

    #[test]
    fn a_prompt_free_page_waits_whatever_its_arrow_flag_says() {
        let mut streams = invented_intro_speech_streams();
        streams[0] = engine::text::encode(&[Token::Char('A'), Token::End]).unwrap();
        streams[2] =
            engine::text::encode(&[Token::Char('B'), Token::PromptScroll, Token::End]).unwrap();
        let pages = adapt(&streams, "QUIN").unwrap();
        assert_eq!(
            pages[0],
            vec![Token::Char('A'), Token::PromptClear, Token::End]
        );
        assert_eq!(
            pages[2],
            vec![Token::Char('B'), Token::PromptScroll, Token::End]
        );
    }

    #[test]
    fn no_name_placeholder_survives_and_a_name_without_one_is_not_added() {
        let pages = adapt(&invented_intro_speech_streams(), "QUIN").unwrap();
        for (index, page) in pages.iter().enumerate() {
            assert!(
                !page
                    .iter()
                    .any(|token| matches!(token, Token::Placeholder(_))),
                "page {index}"
            );
            assert_eq!(page.contains(&Token::Char('Q')), matches!(index, 5 | 6));
        }
    }

    #[test]
    fn a_stream_the_text_decoder_rejects_is_an_error_naming_its_position() {
        // `0x60` is no Gen-3 glyph.
        let mut streams = invented_intro_speech_streams();
        streams[2] = vec![0x60, 0xFF];
        assert!(matches!(
            adapt(&streams, "NOVA"),
            Err(IntroSpeechError::MalformedString { position: 2, .. })
        ));
    }
}
