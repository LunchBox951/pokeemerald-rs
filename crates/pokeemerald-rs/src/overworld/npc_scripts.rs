//! Messages for the object-event scripts the overworld currently supports.
//!
//! The subset contains Mom's fresh-save branch. Its message is not part of
//! this source: it is read from the asset pack's typed record
//! ([`assets::pack::AssetPack::mom_fresh_save_message`]), decoded from its
//! charmap token stream, and has its player placeholder replaced by the saved
//! player name each time the dialog starts. A missing or damaged record is a
//! pack error for the caller to surface the way every other pack-loading
//! failure is, never an unmodelled script and never a built-in sentence.
//! Unsupported script names return `Ok(None)` without reading the pack, so
//! the interaction flow can handle them separately.

use assets::pack::AssetPack;
use engine::text::format::{expand_placeholders, PlaceholderResolver};
use engine::text::{Token, PLACEHOLDER_PLAYER};

use crate::overworld::dialog::NpcDialogError;
use crate::pack_source::PackSource;

const MOM_FRESH_SAVE_SCRIPT: &str = "PlayersHouse_1F_EventScript_Mom";

/// Returns the message for a supported object-event script, with the saved
/// `player_name` (its `SaveBlock2` bytes) substituted for the player
/// placeholder.
///
/// `Ok(None)` is an unsupported script, decided before `source` is read.
///
/// # Errors
///
/// For a supported script, [`NpcDialogError::Pack`] when `source` cannot be
/// loaded or its record is missing or malformed, [`NpcDialogError::Text`] when
/// the packed stream is not printable text, and [`NpcDialogError::Format`] when
/// its placeholders cannot be expanded.
pub(crate) fn script_text(
    script: &str,
    source: &PackSource,
    player_name: &[u8],
) -> Result<Option<Vec<Token>>, NpcDialogError> {
    match script {
        MOM_FRESH_SAVE_SCRIPT => mom_text(&source.load()?, player_name).map(Some),
        _ => Ok(None),
    }
}

/// Whether the supported `script` opens with upstream's `faceplayer`, turning the selected
/// object toward the player before its message (`scrcmd.c:1153-1158`).
///
/// Only Mom's path is recognised: its `lock`, `faceplayer`, then `msgbox` order is
/// `data/scripts/players_house.inc:299-308`. Every other script, supported or not, is `false`.
#[must_use]
pub(crate) fn script_faces_player(script: &str) -> bool {
    script == MOM_FRESH_SAVE_SCRIPT
}

/// Mom's packed message with the player placeholder resolved to `player_name`.
fn mom_text(pack: &AssetPack, player_name: &[u8]) -> Result<Vec<Token>, NpcDialogError> {
    let packed = engine::text::decode(pack.mom_fresh_save_message()?.tokens())?;
    let resolver = PlayerNameResolver {
        name: saved_name_tokens(player_name),
    };
    Ok(expand_placeholders(&packed, &resolver)?)
}

/// The saved name as printable tokens, as the save dialog's `player_name` reads it. A name that
/// does not decode (a damaged save) is logged and shown empty rather than withholding Mom's
/// message. The name is spliced into a longer message, so its terminator must not truncate it.
fn saved_name_tokens(player_name: &[u8]) -> Vec<Token> {
    let mut tokens = engine::text::decode(player_name).unwrap_or_else(|err| {
        eprintln!("npc dialog: the saved player name does not decode ({err}) -- showing it empty");
        Vec::new()
    });
    tokens.retain(|token| *token != Token::End);
    tokens
}

struct PlayerNameResolver {
    name: Vec<Token>,
}

impl PlaceholderResolver for PlayerNameResolver {
    fn resolve(&self, id: u8) -> Option<Vec<Token>> {
        (id == PLACEHOLDER_PLAYER).then(|| self.name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_test_support::{
        invented_mom_message as invented_message, invented_mom_message_for as invented_message_for,
        mom_message_entry, mom_message_payload, mom_message_raw_entry,
        saved_name_bytes as saved_name, ScratchPack,
    };
    use assets::pack::{MomFreshSaveMessageError, PackError};

    const UNSCRIPTED_OBJECT_EVENT: &str = "0x0";
    const UNSUPPORTED_SCRIPT: &str = "RivalsHouse_1F_EventScript_RivalMom";

    fn mom_pack(label: &str, tokens: &[Token]) -> ScratchPack {
        ScratchPack::with_dialog_box(label, Some(mom_message_entry(tokens)))
    }

    fn mom_message(source: &PackSource, name: &str) -> Result<Option<Vec<Token>>, NpcDialogError> {
        script_text(MOM_FRESH_SAVE_SCRIPT, source, &saved_name(name))
    }

    #[test]
    fn the_packed_message_shows_the_saved_player_name() {
        let pack = mom_pack("names", &invented_message());
        for name in ["ADA", "JUNIPER", "Q"] {
            assert_eq!(
                mom_message(&pack.source(), name).unwrap(),
                Some(invented_message_for(name)),
                "saved name {name}"
            );
        }
    }

    #[test]
    fn the_message_comes_from_the_pack_not_from_the_source() {
        let mut other: Vec<Token> = "Next ".chars().map(Token::Char).collect();
        other.push(Token::Placeholder(PLACEHOLDER_PLAYER));
        other.push(Token::Char('?'));
        other.push(Token::End);
        let pack = mom_pack("other-message", &other);
        let mut expected: Vec<Token> = "Next ".chars().map(Token::Char).collect();
        expected.extend("ADA".chars().map(Token::Char));
        expected.push(Token::Char('?'));
        expected.push(Token::End);
        assert_eq!(mom_message(&pack.source(), "ADA").unwrap(), Some(expected));
    }

    #[test]
    fn the_expanded_message_has_no_placeholder_or_prompt_and_one_end() {
        let pack = mom_pack("shape", &invented_message());
        let tokens = mom_message(&pack.source(), "ADA").unwrap().unwrap();
        assert!(!tokens.iter().any(|t| matches!(t, Token::Placeholder(_))));
        assert!(!tokens.contains(&Token::PromptClear));
        assert_eq!(tokens.iter().filter(|t| **t == Token::End).count(), 1);
        assert_eq!(tokens.last(), Some(&Token::End));
        assert_eq!(
            tokens.iter().filter(|t| **t == Token::Newline).count(),
            1,
            "the packed line break survives"
        );
        engine::text::encode(&tokens).expect("the expanded message is Gen-3 encodable");
    }

    #[test]
    fn a_saved_name_that_does_not_decode_expands_to_nothing() {
        let pack = mom_pack("bad-name", &invented_message());
        // A placeholder introducer cut off by the end of the buffer.
        let tokens = script_text(MOM_FRESH_SAVE_SCRIPT, &pack.source(), &[0xFD])
            .unwrap()
            .unwrap();
        assert_eq!(tokens, invented_message_for(""));
    }

    #[test]
    fn an_unsupported_script_is_none_without_reading_the_pack() {
        let missing = PackSource::Explicit(
            std::env::temp_dir()
                .join("pokeemerald-rs-no-such-pack-4058")
                .into(),
        );
        for script in [UNSCRIPTED_OBJECT_EVENT, UNSUPPORTED_SCRIPT] {
            assert_eq!(
                script_text(script, &missing, &saved_name("ADA")),
                Ok(None),
                "{script}"
            );
        }
        let pack = mom_pack("unsupported", &invented_message());
        assert_eq!(
            script_text(UNSUPPORTED_SCRIPT, &pack.source(), &saved_name("ADA")),
            Ok(None)
        );
    }

    #[test]
    fn a_missing_record_is_a_pack_error_not_a_message_or_an_unsupported_script() {
        let pack = ScratchPack::with_dialog_box("missing", None);
        assert!(matches!(
            mom_message(&pack.source(), "ADA"),
            Err(NpcDialogError::Pack(PackError::UnknownAsset(_)))
        ));
    }

    #[test]
    fn a_missing_pack_file_is_a_pack_error() {
        let missing = PackSource::Explicit(
            std::env::temp_dir()
                .join("pokeemerald-rs-no-such-pack-4058")
                .into(),
        );
        assert!(matches!(
            mom_message(&missing, "ADA"),
            Err(NpcDialogError::Pack(_))
        ));
    }

    #[test]
    fn a_malformed_record_is_a_pack_error_not_a_message_or_an_unsupported_script() {
        let good = mom_message_payload(&invented_message());
        let mut bad_magic = good.clone();
        bad_magic[0] ^= 0xFF;
        let truncated = good[..good.len() - 3].to_vec();
        let mut trailing = good.clone();
        trailing.push(0);
        for (label, payload) in [
            ("bad-magic", bad_magic),
            ("truncated", truncated),
            ("trailing", trailing),
        ] {
            let pack = ScratchPack::with_dialog_box(label, Some(mom_message_raw_entry(payload)));
            assert!(
                matches!(
                    mom_message(&pack.source(), "ADA"),
                    Err(NpcDialogError::Pack(
                        PackError::MomFreshSaveMessageDecode { .. }
                    ))
                ),
                "{label}"
            );
        }
    }

    #[test]
    fn a_record_without_a_player_placeholder_is_rejected_by_the_pack_decode() {
        // Hand-built: the typed constructor refuses this stream.
        let stream = engine::text::encode(&[Token::Char('A'), Token::End]).unwrap();
        let key = assets::pack::MOM_FRESH_SAVE_MESSAGE_LABEL.as_bytes();
        let mut bytes = b"MFSM".to_vec();
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(&stream);
        let pack =
            ScratchPack::with_dialog_box("no-placeholder", Some(mom_message_raw_entry(bytes)));
        assert!(matches!(
            mom_message(&pack.source(), "ADA"),
            Err(NpcDialogError::Pack(PackError::MomFreshSaveMessageDecode {
                source: MomFreshSaveMessageError::MissingPlayerPlaceholder,
                ..
            }))
        ));
    }

    #[test]
    fn only_moms_script_faces_the_player() {
        assert!(script_faces_player(MOM_FRESH_SAVE_SCRIPT));
        assert!(!script_faces_player(UNSCRIPTED_OBJECT_EVENT));
        assert!(!script_faces_player(UNSUPPORTED_SCRIPT));
    }
}
