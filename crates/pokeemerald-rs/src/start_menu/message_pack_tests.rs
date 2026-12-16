//! The start menu's messages come from the pack's inventory, with invented
//! text: what [`super::open`] reads, and what it refuses.

use super::pack_fixture::synthetic_start_menu_chrome_entries;
use super::save_dialog::with_player_name;
use super::text::{MailMessage, SaveMessage};
use super::{invented_messages, open, StartMenu, StartMenuError};
use crate::pack_test_support::{
    invented_start_menu_message_entry, invented_start_menu_message_payload,
    invented_start_menu_messages, start_menu_message_entry,
    start_menu_message_payload_from_streams, start_menu_message_raw_entry, ScratchPack,
    START_MENU_MESSAGE_PACK_ID,
};
use assets::pack::{PackError, StartMenuMessage, StartMenuMessageError};
use engine::text::{TextError, Token, EXT_CTRL_CODE_PAUSE_UNTIL_PRESS, PLACEHOLDER_PLAYER};

const SAVE_MESSAGES: [(SaveMessage, StartMenuMessage); 6] = [
    (SaveMessage::ConfirmSave, StartMenuMessage::ConfirmSave),
    (
        SaveMessage::AlreadySavedFile,
        StartMenuMessage::AlreadySavedFile,
    ),
    (
        SaveMessage::DifferentSaveFile,
        StartMenuMessage::DifferentSaveFile,
    ),
    (SaveMessage::Saving, StartMenuMessage::SavingDontTurnOff),
    (
        SaveMessage::PlayerSavedGame,
        StartMenuMessage::PlayerSavedGame,
    ),
    (SaveMessage::SaveError, StartMenuMessage::SaveError),
];

const MAIL_MESSAGES: [(MailMessage, StartMenuMessage); 6] = [
    (MailMessage::SendMailToPc, StartMenuMessage::SendMailToPc),
    (
        MailMessage::MessageWillBeLost,
        StartMenuMessage::MailMessageWillBeLost,
    ),
    (MailMessage::SentToPc, StartMenuMessage::MailSentToPc),
    (MailMessage::MailboxFull, StartMenuMessage::PcMailboxFull),
    (
        MailMessage::TakenFromPokemon,
        StartMenuMessage::MailTakenFromPkmn,
    ),
    (
        MailMessage::BagFull,
        StartMenuMessage::BagFullCouldNotRemoveItem,
    ),
];

fn text(s: &str) -> Vec<Token> {
    s.chars().map(Token::Char).collect()
}

fn expected(message: StartMenuMessage, inventory: &[(StartMenuMessage, Vec<Token>)]) -> &[Token] {
    &inventory
        .iter()
        .find(|(candidate, _)| *candidate == message)
        .expect("the inventory holds every message")
        .1
}

/// Opens a start menu over a scratch pack of the menu's chrome plus `message`
/// (`None` for no inventory entry).
fn open_with(
    label: &str,
    message: Option<pack_format::PackEntry>,
) -> Result<StartMenu, StartMenuError> {
    let mut entries = synthetic_start_menu_chrome_entries();
    entries.extend(message);
    let pack = ScratchPack::new(label, entries);
    open(&pack.source(), 0, 0)
}

fn open_error(label: &str, message: Option<pack_format::PackEntry>) -> StartMenuError {
    open_with(label, message).expect_err("the menu must refuse this inventory")
}

fn assert_every_message_matches(menu: &StartMenu, inventory: &[(StartMenuMessage, Vec<Token>)]) {
    for (message, key) in SAVE_MESSAGES {
        assert_eq!(
            menu.messages.save(message),
            expected(key, inventory),
            "{message:?}"
        );
    }
    for (message, key) in MAIL_MESSAGES {
        assert_eq!(
            menu.messages.mail(message),
            expected(key, inventory),
            "{message:?}"
        );
    }
}

#[test]
fn open_decodes_every_packed_message() {
    let inventory = invented_start_menu_messages();
    let menu = open_with("messages-all", Some(invented_start_menu_message_entry())).unwrap();
    assert_every_message_matches(&menu, &inventory);
}

#[test]
fn the_messages_are_whatever_the_pack_holds() {
    let mut inventory = invented_start_menu_messages();
    for (message, tokens) in &mut inventory {
        let mut body = text(&format!("Pack text for {message:?}"));
        if message.needs_player_name() {
            body.push(Token::Placeholder(PLACEHOLDER_PLAYER));
        }
        body.push(Token::End);
        *tokens = body;
    }
    let menu = open_with("messages-other", Some(start_menu_message_entry(&inventory))).unwrap();
    assert_every_message_matches(&menu, &inventory);
}

#[test]
fn the_synthetic_menu_holds_the_invented_inventory() {
    let inventory = invented_start_menu_messages();
    let messages = invented_messages();
    for (message, key) in SAVE_MESSAGES {
        assert_eq!(messages.save(message), expected(key, &inventory));
    }
    for (message, key) in MAIL_MESSAGES {
        assert_eq!(messages.mail(message), expected(key, &inventory));
    }
}

#[test]
fn a_missing_inventory_is_an_error_with_no_text() {
    assert_eq!(
        open_error("messages-missing", None),
        StartMenuError::Pack(PackError::UnknownAsset(
            START_MENU_MESSAGE_PACK_ID.to_owned()
        ))
    );
}

#[test]
fn an_inventory_of_the_wrong_kind_is_an_error() {
    let wrong = crate::pack_test_support::image_entry("start-menu-message/table", 8, 8, 4, 0);
    assert!(matches!(
        open_error("messages-wrong-kind", Some(wrong)),
        StartMenuError::Pack(PackError::WrongKind { id, .. }) if id == START_MENU_MESSAGE_PACK_ID
    ));
}

#[test]
fn a_malformed_inventory_is_an_error() {
    let valid = invented_start_menu_message_payload();
    let mut bad_magic = valid.clone();
    bad_magic[0] ^= 0xFF;
    let mut truncated = valid.clone();
    truncated.pop();
    let mut trailing = valid;
    trailing.push(0);
    for (label, payload, source) in [
        ("messages-magic", bad_magic, StartMenuMessageError::BadMagic),
        (
            "messages-short",
            truncated,
            StartMenuMessageError::Truncated,
        ),
        (
            "messages-trailing",
            trailing,
            StartMenuMessageError::TrailingBytes,
        ),
    ] {
        assert_eq!(
            open_error(label, Some(start_menu_message_raw_entry(payload))),
            StartMenuError::Pack(PackError::StartMenuMessageDecode {
                id: START_MENU_MESSAGE_PACK_ID.to_owned(),
                source,
            }),
            "{label}"
        );
    }
}

#[test]
fn a_message_that_is_not_printable_text_is_an_error_wherever_it_sits() {
    // The inventory checks structure, not glyphs; `0x60` has none.
    for position in [0, StartMenuMessage::ALL.len() - 1] {
        let streams: Vec<(StartMenuMessage, Vec<u8>)> = invented_start_menu_messages()
            .into_iter()
            .enumerate()
            .map(|(at, (message, tokens))| {
                let stream = if at == position {
                    vec![0x60, 0xFF]
                } else {
                    engine::text::encode(&tokens).unwrap()
                };
                (message, stream)
            })
            .collect();
        let entry = start_menu_message_raw_entry(start_menu_message_payload_from_streams(&streams));
        assert_eq!(
            open_error(&format!("messages-glyph-{position}"), Some(entry)),
            StartMenuError::Text(TextError::UnknownByte(0x60)),
            "message {position}"
        );
    }
}

#[test]
fn the_page_structure_of_the_warning_and_the_results_is_kept() {
    let messages = invented_messages();
    let warning = messages.save(SaveMessage::DifferentSaveFile);
    assert_eq!(
        warning
            .iter()
            .filter(|token| matches!(token, Token::PromptClear | Token::PromptScroll))
            .collect::<Vec<_>>(),
        [
            &Token::PromptClear,
            &Token::PromptClear,
            &Token::PromptScroll,
            &Token::PromptClear
        ]
    );
    for (message, _) in SAVE_MESSAGES {
        let tokens = messages.save(message);
        assert_eq!(tokens.last(), Some(&Token::End), "{message:?}");
        engine::text::encode(tokens).unwrap_or_else(|err| panic!("{message:?}: {err}"));
    }
    for (message, _) in MAIL_MESSAGES {
        let tokens = messages.mail(message);
        assert_eq!(tokens.last(), Some(&Token::End), "{message:?}");
        let pauses = tokens.iter().any(
            |t| matches!(t, Token::ExtCtrl { sub, .. } if *sub == EXT_CTRL_CODE_PAUSE_UNTIL_PRESS),
        );
        assert_eq!(
            pauses,
            !matches!(
                message,
                MailMessage::SendMailToPc | MailMessage::MessageWillBeLost
            ),
            "{message:?}: only the results wait for a press"
        );
    }
}

#[test]
fn the_completion_message_shows_the_name_it_is_opened_with() {
    let messages = invented_messages();
    let packed = messages.save(SaveMessage::PlayerSavedGame);
    assert_eq!(
        packed.first(),
        Some(&Token::Placeholder(PLACEHOLDER_PLAYER))
    );
    for name in ["ADA", "JUNIPER"] {
        let mut expected = text(name);
        expected.extend(text(" logged a route."));
        expected.push(Token::End);
        assert_eq!(with_player_name(packed, text(name)), expected, "{name}");
    }
    assert!(
        packed.contains(&Token::Placeholder(PLACEHOLDER_PLAYER)),
        "expanding one opening must leave the stored message unexpanded"
    );
}

#[test]
fn the_bag_full_field_message_is_the_packed_one_without_its_pause() {
    let messages = invented_messages();
    let mut expected = text("Satchel filled.");
    expected.push(Token::Newline);
    expected.extend(text("Leave the parcel."));
    expected.push(Token::End);
    assert_eq!(messages.bag_full_for_field_message(), expected);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_real_packed_messages_keep_the_upstream_page_and_pause_structure() {
    let menu = open(&crate::pack_source::PackSource::Repo, 0, 0).unwrap();
    let warning = menu.messages.save(SaveMessage::DifferentSaveFile);
    assert_eq!(
        warning.iter().filter(|t| **t == Token::PromptClear).count(),
        3
    );
    assert_eq!(
        warning
            .iter()
            .filter(|t| **t == Token::PromptScroll)
            .count(),
        1
    );
    assert_eq!(
        menu.messages.save(SaveMessage::PlayerSavedGame).first(),
        Some(&Token::Placeholder(PLACEHOLDER_PLAYER))
    );
    for (message, _) in SAVE_MESSAGES {
        let tokens = menu.messages.save(message);
        assert_eq!(tokens.last(), Some(&Token::End), "{message:?}");
    }
    for (message, _) in MAIL_MESSAGES {
        let tokens = menu.messages.mail(message);
        assert_eq!(tokens.last(), Some(&Token::End), "{message:?}");
        let pauses = tokens.iter().any(
            |t| matches!(t, Token::ExtCtrl { sub, .. } if *sub == EXT_CTRL_CODE_PAUSE_UNTIL_PRESS),
        );
        assert_eq!(
            pauses,
            !matches!(
                message,
                MailMessage::SendMailToPc | MailMessage::MessageWillBeLost
            ),
            "{message:?}: only the results wait for a press"
        );
    }
}
