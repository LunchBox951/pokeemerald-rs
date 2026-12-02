//! The message the start menu's TAKE entry shows after it runs.
//!
//! Upstream prints these in the party menu's message window
//! (`CursorCb_TakeItem`, `pokeemerald/src/party_menu.c:3273-3298`); the port
//! has no party menu, so [`OverworldPhase::show_take_item_outcome`] puts the
//! same texts, read from the asset pack's field messages, in the field message
//! box.

use assets::items::ItemId;
use assets::pack::{FieldMessage, FieldMessageTable};
use assets::ItemDisplayTable;
use engine::text::format::{PLACEHOLDER_ID_STRING_VAR_1, PLACEHOLDER_ID_STRING_VAR_2};
use engine::text::{decode, TextError, Token, EXT_CTRL_CODE_PAUSE_UNTIL_PRESS};

use crate::party::TakeHeldItem;

/// `GetMonNickname` (`pokeemerald/src/pokemon.c`): the record's nickname as
/// message tokens, without its terminator. A nickname this port's text codec
/// refuses (a control sequence cut off by the field's end, or a byte with no
/// Latin glyph) is replaced by `species`'s display name, the nickname
/// `CreateMon` gives a mon that was never renamed, so the message still names
/// the lead; a species name that cannot be resolved leaves the name empty.
pub(super) fn nickname_tokens(
    record: &engine::save::Pokemon,
    species: assets::SpeciesId,
) -> Vec<Token> {
    let mut tokens = decode(&record.box_data.nickname()).unwrap_or_else(|_| {
        assets::SpeciesNames::new()
            .name(species)
            .ok()
            .and_then(|name| engine::text::encode_str(name).ok())
            .and_then(|encoded| decode(&encoded).ok())
            .unwrap_or_default()
    });
    if tokens.last() == Some(&Token::End) {
        tokens.pop();
    }
    tokens
}

/// The text `CursorCb_TakeItem` shows for `outcome`, ending in [`Token::End`].
/// The sentences are the pack's field messages
/// ([`assets::pack::FieldMessage`]); `nickname` fills `{STR_VAR_1}` and, for
/// [`TakeHeldItem::Took`], the item's name fills `{STR_VAR_2}`. `None` is no
/// lead.
///
/// - [`TakeHeldItem::NotHolding`] prints `gText_PkmnNotHolding`.
/// - [`TakeHeldItem::BagFull`] prints `BufferBagFullCantTakeItemMessage`'s
///   `gText_BagFullCouldNotRemoveItem`.
/// - [`TakeHeldItem::Took`] prints `DisplayTookHeldItemMessage`'s
///   `gText_ReceivedItemFromPkmn`.
/// - [`TakeHeldItem::HoldsMail`] has no `CursorCb_TakeItem` text: upstream
///   never reaches TAKE ITEM for mail, and the start menu sends a mail holder
///   to `CursorCb_TakeMail`'s flow (`start_menu::take_mail_dialog`) before this
///   runs. The outcome cannot arise from the menu; it prints nothing.
/// - No lead prints `gText_NoPokemon`.
///
/// Upstream ends these strings in `{PAUSE_UNTIL_PRESS}`, which the party menu
/// message window waits on; the field message box already waits for one press
/// after the text, so the trailing pause is dropped rather than asking the
/// player to press twice.
///
/// # Errors
///
/// The pack's text for the outcome, when the text codec refuses it.
pub(super) fn take_item_message(
    table: &FieldMessageTable<'_>,
    outcome: Option<TakeHeldItem>,
    nickname: &[Token],
) -> Result<Vec<Token>, TextError> {
    let (message, item) = match outcome {
        None => (FieldMessage::NoPokemon, None),
        Some(TakeHeldItem::NotHolding) => (FieldMessage::PkmnNotHolding, None),
        Some(TakeHeldItem::HoldsMail(_)) => return Ok(vec![Token::End]),
        Some(TakeHeldItem::BagFull(_)) => (FieldMessage::BagFullCouldNotRemoveItem, None),
        Some(TakeHeldItem::Took(item)) => (FieldMessage::ReceivedItemFromPkmn, Some(item)),
    };
    let mut template = decode(table.string(message))?;
    drop_terminal_pause(&mut template);
    let item_name = item.map(item_name_tokens).unwrap_or_default();
    Ok(substitute(&template, nickname, &item_name))
}

/// Removes a `{PAUSE_UNTIL_PRESS}` that directly precedes the final
/// [`Token::End`]; a pause inside the text stays.
fn drop_terminal_pause(template: &mut Vec<Token>) {
    let Some(end) = template.len().checked_sub(1) else {
        return;
    };
    if template[end] != Token::End || end == 0 {
        return;
    }
    if matches!(
        &template[end - 1],
        Token::ExtCtrl { sub: EXT_CTRL_CODE_PAUSE_UNTIL_PRESS, args } if args.is_empty()
    ) {
        template.remove(end - 1);
    }
}

/// `template` with each `{STR_VAR_1}` replaced by `nickname` and each
/// `{STR_VAR_2}` by `item_name`. One pass over the template, so a placeholder
/// inside a replacement is left as it is.
fn substitute(template: &[Token], nickname: &[Token], item_name: &[Token]) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(template.len() + nickname.len() + item_name.len());
    for token in template {
        match token {
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_1) => tokens.extend_from_slice(nickname),
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_2) => tokens.extend_from_slice(item_name),
            other => tokens.push(other.clone()),
        }
    }
    tokens
}

/// `CopyItemName` (`pokeemerald/src/item.c`): the item's display name.
fn item_name_tokens(item: ItemId) -> Vec<Token> {
    ItemDisplayTable::new()
        .get(item)
        .map_or("?", |display| display.name)
        .chars()
        .map(Token::Char)
        .collect()
}

/// Test-only: the message `outcome` shows, from invented templates standing in
/// for the pack's, so a test that has no pack still drives the real
/// substitution.
#[cfg(test)]
pub(super) fn synthetic_take_item_message(
    outcome: Option<TakeHeldItem>,
    nickname: &[Token],
) -> Vec<Token> {
    let streams = tests::invented_streams();
    let table = FieldMessageTable::from_entries(
        FieldMessage::ALL
            .into_iter()
            .map(FieldMessage::id)
            .zip(streams.iter().map(Vec::as_slice)),
    )
    .expect("the invented streams are well formed");
    take_item_message(&table, outcome, nickname).expect("the invented streams decode")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(tokens: &[Token]) -> String {
        tokens
            .iter()
            .map(|token| match token {
                Token::Char(c) => *c,
                Token::Newline => '/',
                Token::End => '$',
                Token::Placeholder(id) => char::from(b'0' + id),
                Token::ExtCtrl { .. } => '^',
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    fn plain(text: &str) -> Vec<Token> {
        text.chars().map(Token::Char).collect()
    }

    fn nick() -> Vec<Token> {
        plain("MUDKIP")
    }

    /// Invented templates in [`FieldMessage::ALL`] order: the nickname slot is
    /// `{STR_VAR_1}` and the item slot `{STR_VAR_2}`, as upstream's are.
    pub(super) fn invented_streams() -> [Vec<u8>; FieldMessage::ALL.len()] {
        let text = |text| {
            let mut bytes = engine::text::encode_str(text).expect("invented text encodes");
            assert_eq!(
                bytes.pop(),
                Some(0xFF),
                "`encode_str` ends in the terminator"
            );
            bytes
        };
        let join = |parts: &[&[u8]]| parts.concat();
        let var1 = [0xFD, 0x02];
        let var2 = [0xFD, 0x03];
        let newline = [0xFE];
        let pause = [0xFC, 0x09];
        let eos = [0xFF];
        [
            join(&[&var1, &text(" zf"), &eos]),
            join(&[&text("Zq"), &newline, &text("zq"), &eos]),
            join(&[&var1, &text(" zk"), &newline, &text("zz"), &pause, &eos]),
            join(&[
                &text("Zr "),
                &var2,
                &newline,
                &text("zr "),
                &var1,
                &text("."),
                &pause,
                &eos,
            ]),
            join(&[&text("Zb zb"), &pause, &eos]),
        ]
    }

    fn table(streams: &[Vec<u8>; FieldMessage::ALL.len()]) -> FieldMessageTable<'_> {
        FieldMessageTable::from_entries(
            FieldMessage::ALL
                .into_iter()
                .map(FieldMessage::id)
                .zip(streams.iter().map(Vec::as_slice)),
        )
        .unwrap()
    }

    #[test]
    fn each_outcome_prints_its_pack_text_with_the_names_substituted() {
        let streams = invented_streams();
        let table = table(&streams);
        let message = |outcome| rendered(&take_item_message(&table, outcome, &nick()).unwrap());
        assert_eq!(
            message(Some(TakeHeldItem::NotHolding)),
            "MUDKIP zk/zz$",
            "{{STR_VAR_1}} is the nickname and the terminal pause is dropped"
        );
        assert_eq!(
            message(Some(TakeHeldItem::HoldsMail(ItemId::ORANGE_MAIL))),
            "$",
            "the mail flow owns mail holders, so this prints nothing"
        );
        assert_eq!(
            message(Some(TakeHeldItem::BagFull(ItemId::ORAN_BERRY))),
            "Zb zb$"
        );
        assert_eq!(
            message(Some(TakeHeldItem::Took(ItemId::ORAN_BERRY))),
            "Zr ORAN BERRY/zr MUDKIP.$",
            "{{STR_VAR_2}} is the item and {{STR_VAR_1}} the nickname, in the pack's order"
        );
        assert_eq!(message(None), "Zq/zq$");
    }

    #[test]
    fn the_synthetic_take_message_runs_the_real_substitution() {
        assert_eq!(
            rendered(&synthetic_take_item_message(
                Some(TakeHeldItem::NotHolding),
                &nick()
            )),
            "MUDKIP zk/zz$"
        );
    }

    #[test]
    fn only_the_terminal_pause_is_dropped() {
        let pause = Token::ExtCtrl {
            sub: EXT_CTRL_CODE_PAUSE_UNTIL_PRESS,
            args: Vec::new(),
        };
        let mut inner = vec![
            Token::Char('a'),
            pause.clone(),
            Token::Char('b'),
            Token::End,
        ];
        drop_terminal_pause(&mut inner);
        assert_eq!(rendered(&inner), "a^b$");

        let mut two = vec![pause.clone(), Token::Char('b'), pause.clone(), Token::End];
        drop_terminal_pause(&mut two);
        assert_eq!(rendered(&two), "^b$");

        let mut not_a_pause = vec![
            Token::Char('a'),
            Token::ExtCtrl {
                sub: 0x08,
                args: vec![1],
            },
            Token::End,
        ];
        drop_terminal_pause(&mut not_a_pause);
        assert_eq!(rendered(&not_a_pause), "a^$");

        let mut bare = vec![Token::End];
        drop_terminal_pause(&mut bare);
        assert_eq!(bare, [Token::End]);
        let mut empty = Vec::new();
        drop_terminal_pause(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn substitution_is_one_pass_and_keeps_empty_and_repeated_slots() {
        let template = [
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_2),
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_1),
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_1),
            Token::Placeholder(0x04),
            Token::End,
        ];
        let nickname = [
            Token::Char('n'),
            Token::Placeholder(PLACEHOLDER_ID_STRING_VAR_2),
        ];
        assert_eq!(
            rendered(&substitute(&template, &nickname, &[])),
            "n3n34$",
            "a placeholder inside a name is not expanded again"
        );
        assert_eq!(rendered(&substitute(&template, &[], &plain("it"))), "it4$");
    }

    #[test]
    fn text_the_codec_refuses_is_an_error_not_a_blank_message() {
        let mut streams = invented_streams();
        const UNASSIGNED_LATIN_BYTE: u8 = 0x60;
        streams[usize::from(FieldMessage::NoPokemon.id())] = vec![UNASSIGNED_LATIN_BYTE, 0xFF];
        let table = table(&streams);
        assert_eq!(
            take_item_message(&table, None, &nick()),
            Err(TextError::UnknownByte(UNASSIGNED_LATIN_BYTE))
        );
    }

    #[test]
    fn the_nickname_comes_from_the_record_without_its_terminator() {
        let mut record = engine::save::Pokemon::default();
        let mut field = [0u8; engine::save::BOX_NICKNAME_LEN];
        let encoded = engine::text::encode_str("MUDKIP").unwrap();
        field[..encoded.len()].copy_from_slice(&encoded);
        record.box_data.set_nickname(field);
        assert_eq!(
            rendered(&nickname_tokens(&record, assets::SpeciesId::TREECKO)),
            "MUDKIP"
        );
    }

    #[test]
    fn a_nickname_the_codec_refuses_falls_back_to_the_species_name() {
        let mut record = engine::save::Pokemon::default();
        let mut field = [0u8; engine::save::BOX_NICKNAME_LEN];
        let encoded = engine::text::encode_str("MUDKIPABC").unwrap();
        field[..9].copy_from_slice(&encoded[..9]);
        field[9] = engine::text::PLACEHOLDER_BEGIN;
        record.box_data.set_nickname(field);
        assert!(engine::text::decode(&record.box_data.nickname()).is_err());
        assert_eq!(
            rendered(&nickname_tokens(&record, assets::SpeciesId::TREECKO)),
            "TREECKO"
        );
    }
}
