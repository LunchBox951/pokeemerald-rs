use std::path::PathBuf;

use assets::audio::{DirectSoundMode, DirectSoundVoice, Envelope};
use assets::audio::{DirectSoundSample, ProgrammableWave};
use assets::pack::{
    BattleMessageTable, PackProblem, BATTLE_MESSAGE_SPECIAL_COUNT, BATTLE_MESSAGE_TABLE_END,
    BATTLE_MESSAGE_TABLE_START,
};
use assets::{Sample, SampleId, Song, VoiceEntry, VoiceGroup, VoiceGroupId};
use pack_format::{EntryKind, PackEntry, PackWriter};

use super::{load_ready_pack, Requirements};

struct Media {
    directory: PathBuf,
}

impl Media {
    fn new(bytes: &[u8]) -> Self {
        let directory = std::env::temp_dir().join(format!(
            "app-pack-readiness-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("game.pack"), bytes).unwrap();
        Self { directory }
    }

    fn pack(&self) -> PathBuf {
        self.directory.join("game.pack")
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn synthetic_pack(omit: Option<&str>) -> Vec<u8> {
    synthetic_pack_replacing(omit, &[])
}

fn synthetic_pack_replacing(omit: Option<&str>, replace: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = PackWriter::new();
    for asset in Requirements::for_game().0 {
        if Some(asset.id.as_str()) == omit {
            continue;
        }
        let replacement = replace.iter().find(|(id, _)| *id == asset.id);
        let payload = match asset.kind {
            _ if replacement.is_some() => replacement.unwrap().1.clone(),
            EntryKind::Image { width, height, .. } => vec![0; (width * height) as usize],
            EntryKind::Palette { color_count } => vec![0; usize::from(color_count) * 2],
            EntryKind::Raw => raw_payload(&asset.id, asset.byte_len),
        };
        writer.push(PackEntry {
            id: asset.id,
            kind: asset.kind,
            payload,
        });
    }
    writer.finish().unwrap()
}

fn raw_payload(id: &str, byte_len: Option<u64>) -> Vec<u8> {
    if id.starts_with("audio/sample/direct-sound/") {
        Sample::DirectSound(DirectSoundSample::new(1, None, 1, vec![0, 0]).unwrap()).encode()
    } else if id.starts_with("audio/sample/programmable-wave/") {
        Sample::ProgrammableWave(ProgrammableWave { table: [0; 16] }).encode()
    } else if id.starts_with("audio/voicegroup/") {
        VoiceGroup::new(vec![]).unwrap().encode()
    } else if id.starts_with("audio/song/") {
        Song::new(
            VoiceGroupId("audio/voicegroup/title".into()),
            assets::MusicPlayerId(0),
            0,
            None,
            vec![],
        )
        .unwrap()
        .encode()
    } else if id == "battle-message/table" {
        let eos: &[u8] = &[0xff];
        BattleMessageTable::from_entries(
            (BATTLE_MESSAGE_TABLE_START..BATTLE_MESSAGE_TABLE_END).map(|slot| (slot, eos)),
            (0..u16::try_from(BATTLE_MESSAGE_SPECIAL_COUNT).unwrap()).map(|slot| (slot, eos)),
        )
        .unwrap()
        .encode()
    } else if id == "trainer-class-name/table" {
        crate::battle_narration::synthetic::Tables::new()
            .classes()
            .encode()
    } else if id == "trainer-defeat-speech/table" {
        crate::battle_narration::synthetic::Tables::new()
            .speeches()
            .encode()
    } else if id == rom_import::DOOR_ANIMATION_PACK_ID {
        assets::DoorAnimationTable::new(vec![]).unwrap().encode()
    } else if id == rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID {
        crate::pack_test_support::mom_message_payload(
            &crate::pack_test_support::invented_mom_message(),
        )
    } else {
        vec![0; usize::try_from(byte_len.unwrap()).unwrap()]
    }
}

#[test]
fn current_import_inventory_is_compatible_without_unfinished_extraction_domains() {
    let bytes = synthetic_pack(None);
    let media = Media::new(&bytes);
    let pack = load_ready_pack(&media.pack()).unwrap();
    assert_eq!(pack.bytes(), bytes);
    assert!(pack.cry_table().is_err());
    assert!(pack.pokedex_data().is_err());
    assert!(!media.directory.join("save.sav").exists());
}

#[test]
fn missing_gameplay_assets_block_boot_before_a_save_is_opened() {
    for id in [
        "layout/route101/map",
        "tileset/general/anim/flower/0",
        "sprite/mom",
        "bag/item-icon/image/poke_ball",
        "audio/song/mus_title",
        // NEW GAME's speech, the field dialogs, and the start menu read it.
        "font/keypad_icons",
        // The first battle's text opens on it.
        "battle-interface/image/textbox",
        "battle-interface/palette/textbox",
        "battle-interface/raw/textbox_map",
        // The tall-grass sheet is required, so the overworld scene also
        // loads the field-effect palette it draws with.
        "field-effect/palette/general_1",
        // Text prompts, the naming screen, the starter chooser, doors, and
        // Mom's first line in the house each read one of these.
        "interface/image/down_arrow",
        "naming-screen/image/menu",
        "starter-chooser/raw/birch_bag",
        "door-animation/table",
        "mom-fresh-save-message/table",
    ] {
        let bytes = synthetic_pack(Some(id));
        let media = Media::new(&bytes);
        let save = media.directory.join("save.sav");
        let error = crate::App::new_headless_real_at(&media.pack(), &save)
            .err()
            .expect("incomplete pack must not boot");
        let crate::app::AppError::Title(crate::title::TitleSceneError::Readiness(error)) = error
        else {
            panic!("expected readiness failure");
        };
        assert_eq!(error.problem(), &PackProblem::MissingAsset(id.into()));
        assert!(!save.exists());
        assert_eq!(std::fs::read(media.pack()).unwrap(), bytes);
    }
}

#[test]
fn the_compatible_pack_supplies_new_game_and_first_battle_assets() {
    let bytes = synthetic_pack(None);
    let media = Media::new(&bytes);
    let pack = load_ready_pack(&media.pack()).unwrap();
    crate::intro::IntroScene::from_pack_with_options(
        &pack,
        crate::new_game::NewGameOptions::DEFAULT,
    )
    .expect("NEW GAME's speech loads from a ready pack");
    crate::battle_narration::BattleMessageLayer::from_pack(&pack, 0)
        .expect("the first battle's text loads from a ready pack");
}

#[test]
fn a_song_naming_a_missing_voicegroup_blocks_boot_before_a_save_is_opened() {
    let compatible = synthetic_pack(None);
    let mut writer = PackWriter::new();
    for entry in pack_format::parse_directory(&compatible).unwrap() {
        let payload = compatible[entry.offset..entry.offset + entry.length].to_vec();
        writer.push(PackEntry {
            id: entry.id,
            kind: entry.kind,
            payload,
        });
    }
    writer.push(PackEntry {
        id: "audio/song/not_required".into(),
        kind: EntryKind::Raw,
        payload: Song::new(
            VoiceGroupId("audio/voicegroup/missing".into()),
            assets::MusicPlayerId(0),
            0,
            None,
            vec![],
        )
        .unwrap()
        .encode(),
    });
    let bytes = writer.finish().unwrap();
    let media = Media::new(&bytes);
    let save = media.directory.join("save.sav");
    let error = crate::App::new_headless_real_at(&media.pack(), &save)
        .err()
        .expect("a pack missing a song's voicegroup must not boot");
    let crate::app::AppError::Title(crate::title::TitleSceneError::Readiness(error)) = error else {
        panic!("expected a readiness failure, got {error}");
    };
    assert_eq!(
        error.problem(),
        &PackProblem::MissingAsset("audio/voicegroup/missing".into())
    );
    assert!(!save.exists());
    assert_eq!(std::fs::read(media.pack()).unwrap(), bytes);
}

#[test]
fn malformed_metatile_attributes_block_boot_before_a_save_is_opened() {
    let id = "tileset/general/metatile-attributes";
    let mut bytes = synthetic_pack(None);
    let directory = pack_format::parse_directory(&bytes).unwrap();
    let offset = directory
        .iter()
        .find(|entry| entry.id == id)
        .unwrap()
        .offset;
    bytes[offset..offset + 2].copy_from_slice(&0xf000u16.to_le_bytes());
    let media = Media::new(&bytes);
    let Err(error) = load_ready_pack(&media.pack()) else {
        panic!("malformed attributes must fail readiness");
    };
    assert!(
        matches!(error.problem(), PackProblem::InvalidAsset { id: bad_id, .. } if bad_id == id)
    );
    let save = media.directory.join("save.sav");
    let error = crate::App::new_headless_real_at(&media.pack(), &save)
        .err()
        .expect("malformed pack must not boot");
    assert!(matches!(
        error,
        crate::app::AppError::Title(crate::title::TitleSceneError::Readiness(_))
    ));
    assert!(!save.exists());
    assert_eq!(std::fs::read(media.pack()).unwrap(), bytes);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn checkout_extracted_pack_passes_the_player_readiness_boundary() {
    let path = assets::AssetPack::repo_pack_path();
    let before = std::fs::read(&path).unwrap();
    let pack = load_ready_pack(&path).unwrap();
    assert_eq!(pack.bytes(), before);
    assert_eq!(std::fs::read(path).unwrap(), before);
}

fn assert_blocked_before_save(bytes: &[u8], id: &str, reason: &str) {
    let media = Media::new(bytes);
    let Err(error) = load_ready_pack(&media.pack()) else {
        panic!("{id}: must fail readiness");
    };
    assert!(
        matches!(error.problem(), PackProblem::InvalidAsset { id: bad, reason: why }
            if bad == id && why.contains(reason)),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("--import-rom <rom>") && text.contains("cargo xtask extract"));
    let save = media.directory.join("save.sav");
    let error = crate::App::new_headless_real_at(&media.pack(), &save)
        .err()
        .expect("unready pack must not boot");
    assert!(matches!(
        error,
        crate::app::AppError::Title(crate::title::TitleSceneError::Readiness(_))
    ));
    assert!(!save.exists());
    assert_eq!(std::fs::read(media.pack()).unwrap(), bytes);
}

fn with_first_pixel(id: &str, pixel: u8) -> Vec<u8> {
    let mut bytes = synthetic_pack(None);
    let offset = pack_format::parse_directory(&bytes)
        .unwrap()
        .iter()
        .find(|entry| entry.id == id)
        .unwrap()
        .offset;
    bytes[offset] = pixel;
    bytes
}

#[test]
fn press_start_indices_the_title_renderer_cannot_repack_are_blocked_at_readiness() {
    let id = crate::title::PRESS_START_IMAGE_ID;
    for pixel in [16, 17, 100, 255] {
        assert_blocked_before_save(&with_first_pixel(id, pixel), id, "4-bit");
    }
    // The last index the renderer repacks still boots to a title scene.
    let bytes = with_first_pixel(id, 15);
    {
        let media = Media::new(&bytes);
        let save = media.directory.join("save.sav");
        assert!(crate::App::new_headless_real_at(&media.pack(), &save).is_ok());
    }
    // Other 8bpp sheets keep their declared depth.
    let version = with_first_pixel("title/image/emerald_version", 255);
    let media = Media::new(&version);
    assert!(load_ready_pack(&media.pack()).is_ok());
}

fn title_voicegroup_with(mode: DirectSoundMode) -> Vec<(&'static str, Vec<u8>)> {
    let voice = VoiceEntry::DirectSound(DirectSoundVoice {
        base_key: 60,
        pan: None,
        sample: SampleId("audio/sample/direct-sound/classical_choir_voice_ahhs".into()),
        envelope: Envelope {
            attack: 255,
            decay: 0,
            sustain: 255,
            release: 0,
        },
        mode,
    });
    vec![(
        "audio/voicegroup/title",
        VoiceGroup::new(vec![voice]).unwrap().encode(),
    )]
}

#[test]
fn a_reverse_title_voice_is_blocked_before_the_silent_music_fallback() {
    for mode in [DirectSoundMode::Resampled, DirectSoundMode::Fixed] {
        let bytes = synthetic_pack_replacing(None, &title_voicegroup_with(mode));
        let media = Media::new(&bytes);
        assert!(load_ready_pack(&media.pack()).is_ok());
    }
    let bytes = synthetic_pack_replacing(None, &title_voicegroup_with(DirectSoundMode::Reverse));
    assert_blocked_before_save(&bytes, "audio/voicegroup/title", "reverse");
}

#[test]
fn later_loads_stay_on_the_pack_that_crossed_the_readiness_boundary() {
    use crate::pack_source::PackSource;
    let valid = synthetic_pack(None);
    let incomplete = synthetic_pack(Some("audio/song/mus_title"));
    let media = Media::new(&valid);
    let other = media.directory.join("later.pack");
    std::fs::write(&other, &incomplete).unwrap();
    let first = media.pack();
    // A resolver whose answer changes after the first call, like a user-data
    // pack appearing while the title screen is open.
    let calls = std::cell::Cell::new(0);
    let app = crate::App::boot_resolving_pack_once(
        || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                first.clone()
            } else {
                other.clone()
            }
        },
        || Ok(platform::Platform::new_headless()),
        || Ok(crate::game_save::SaveSlot::none()),
    )
    .unwrap();
    assert_eq!(calls.get(), 1);
    let PackSource::Explicit(path) = app.pack_source() else {
        panic!("expected a pinned source");
    };
    assert_eq!(&**path, media.pack().as_path());
    assert!(app.pack_source().load().is_ok());
    // An unready first resolution still blocks before any save opens.
    assert!(crate::App::boot_resolving_pack_once(
        || other.clone(),
        || Ok(platform::Platform::new_headless()),
        || panic!("the save medium must not open"),
    )
    .is_err());
}

const TRAINER_TEXT_TABLES: [&str; 2] = ["trainer-class-name/table", "trainer-defeat-speech/table"];

/// A ready pack holding both trainer text tables, except `omit`, with `corrupt` given a bad payload.
fn pack_with_trainer_text(omit: Option<&str>, corrupt: Option<&str>) -> Vec<u8> {
    let base = synthetic_pack(None);
    let mut writer = PackWriter::new();
    for entry in pack_format::parse_directory(&base).unwrap() {
        if !TRAINER_TEXT_TABLES.contains(&entry.id.as_str()) {
            writer.push(PackEntry {
                payload: base[entry.offset..entry.offset + entry.length].to_vec(),
                id: entry.id,
                kind: entry.kind,
            });
        }
    }
    for id in TRAINER_TEXT_TABLES {
        if omit != Some(id) {
            writer.push(PackEntry {
                id: id.into(),
                kind: EntryKind::Raw,
                payload: if corrupt == Some(id) {
                    vec![0]
                } else {
                    raw_payload(id, None)
                },
            });
        }
    }
    writer.finish().unwrap()
}

#[test]
fn intact_trainer_text_tables_pass_readiness_and_build_a_trainer() {
    let media = Media::new(&pack_with_trainer_text(None, None));
    let pack = load_ready_pack(&media.pack()).unwrap();
    assert!(trainer_from(&pack).is_ok());
}

fn trainer_from(
    pack: &assets::AssetPack,
) -> Result<crate::battle_narration::Trainer, crate::battle_narration::TrainerTextError> {
    crate::battle_narration::Trainer::from_pack(
        pack,
        assets::TrainerClass::RIVAL,
        "ZORBI",
        assets::TrainerDefeatSpeechContext::Route103May,
        "NOVA",
        engine::save::PlayerGender::Male,
    )
}

#[test]
fn a_missing_trainer_text_table_blocks_readiness() {
    for id in TRAINER_TEXT_TABLES {
        let media = Media::new(&pack_with_trainer_text(Some(id), None));
        match load_ready_pack(&media.pack()) {
            Err(error) => assert_eq!(error.problem(), &PackProblem::MissingAsset(id.into())),
            Ok(pack) => panic!(
                "{id} missing: pack is ready, but a trainer battle gets {:?}",
                trainer_from(&pack).err()
            ),
        }
    }
}

#[test]
fn a_malformed_trainer_text_table_blocks_readiness() {
    for id in TRAINER_TEXT_TABLES {
        let media = Media::new(&pack_with_trainer_text(None, Some(id)));
        match load_ready_pack(&media.pack()) {
            Err(error) => assert!(
                matches!(error.problem(), PackProblem::InvalidAsset { id: bad, .. } if bad == id),
                "{error}"
            ),
            Ok(pack) => panic!(
                "{id} malformed: pack is ready, but a trainer battle gets {:?}",
                trainer_from(&pack).err()
            ),
        }
    }
}

#[test]
fn a_title_song_on_a_player_the_game_lacks_is_blocked_before_the_silent_music_fallback() {
    let title_on = |player| {
        let song = Song::new(
            VoiceGroupId("audio/voicegroup/title".into()),
            assets::MusicPlayerId(player),
            0,
            None,
            vec![],
        )
        .unwrap();
        synthetic_pack_replacing(None, &[(super::TITLE_SONG_ID, song.encode())])
    };
    for player in 0..=4 {
        let media = Media::new(&title_on(player));
        let ready = load_ready_pack(&media.pack()).map(|_| ());
        let pack = assets::AssetPack::load(&media.pack()).unwrap();
        let routed = crate::music::load_cue_from_pack(&pack, "mus_title").is_ok();
        assert_eq!(routed, player < 4, "player {player}");
        match ready {
            Ok(()) => assert!(routed, "player {player} is ready but has no route"),
            Err(error) => {
                assert!(!routed, "player {player}: {error}");
                assert!(
                    matches!(
                        error.problem(),
                        PackProblem::InvalidAsset { id, .. } if id == super::TITLE_SONG_ID
                    ),
                    "{error}"
                );
            }
        }
    }
}

/// `FD 01 18 FF` is well-formed at token boundaries and holds `{PLAYER}`, but
/// `0x18` is not a byte the runtime text codec can decode.
#[test]
fn mom_message_the_text_codec_cannot_decode_is_not_ready() {
    let id = rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID;
    let record = assets::pack::MomFreshSaveMessage::from_stream(&[0xFD, 0x01, 0x18, 0xFF])
        .unwrap()
        .encode();
    let media = Media::new(&synthetic_pack_replacing(None, &[(id, record)]));
    match load_ready_pack(&media.pack()) {
        Err(error) => assert!(
            matches!(error.problem(), PackProblem::InvalidAsset { id: bad, .. } if bad == id)
        ),
        Ok(pack) => panic!(
            "readiness accepted it; the runtime decode gives {:?}",
            engine::text::decode(pack.mom_fresh_save_message().unwrap().tokens())
        ),
    }
}

/// No game screen reads the Pokédex graphics, so a valid entry of that family must not make the
/// rest of it required.
#[test]
fn one_valid_unread_pokedex_graphic_does_not_require_its_family() {
    let base = synthetic_pack(None);
    let mut writer = PackWriter::new();
    for entry in pack_format::parse_directory(&base).unwrap() {
        writer.push(PackEntry {
            payload: base[entry.offset..entry.offset + entry.length].to_vec(),
            id: entry.id,
            kind: entry.kind,
        });
    }
    writer.push(PackEntry {
        id: "pokedex-graphics/raw/cry_screen_bg".into(),
        kind: EntryKind::Raw,
        payload: vec![0; 32],
    });
    let media = Media::new(&writer.finish().unwrap());
    assert_eq!(
        load_ready_pack(&media.pack())
            .err()
            .map(|error| error.problem().clone()),
        None
    );
}

/// `18 FF` is one well-formed string, but `0x18` is not a byte the runtime
/// text codec can decode, so the trainer it names can never be introduced.
#[test]
fn trainer_text_the_text_codec_cannot_decode_is_not_ready() {
    let bad: &[u8] = &[0x18, 0xFF];
    let tables = crate::battle_narration::synthetic::Tables::new();
    let good_classes = tables.classes();
    let good_speeches = tables.speeches();
    let rival = assets::TrainerClass::RIVAL;
    let classes = assets::TrainerClassNameTable::from_entries((0..=u8::MAX).filter_map(|class| {
        let name = good_classes.name(assets::TrainerClass(class))?;
        Some((u16::from(class), if class == rival.0 { bad } else { name }))
    }))
    .unwrap()
    .encode();
    let speeches = assets::TrainerDefeatSpeechTable::from_entries(
        assets::TrainerDefeatSpeechContext::ALL
            .into_iter()
            .enumerate()
            .map(|(index, context)| {
                let speech = good_speeches.speech(context);
                (context.id(), if index == 0 { bad } else { speech })
            }),
    )
    .unwrap()
    .encode();
    for (id, record) in [
        (rom_import::TRAINER_CLASS_NAME_PACK_ID, classes),
        (rom_import::TRAINER_DEFEAT_SPEECH_PACK_ID, speeches),
    ] {
        let media = Media::new(&synthetic_pack_replacing(None, &[(id, record)]));
        match load_ready_pack(&media.pack()) {
            Err(error) => assert!(
                matches!(error.problem(), PackProblem::InvalidAsset { id: bad, .. } if bad == id),
                "{error}"
            ),
            Ok(_) => panic!("readiness accepted an undecodable {id}"),
        }
    }
}

/// A battle string and a special template holding `18 FF`: well-formed, but
/// the battle that prints either cannot start.
#[test]
fn a_battle_message_the_text_codec_cannot_decode_is_not_ready() {
    let (eos, bad): (&[u8], &[u8]) = (&[0xFF], &[0x18, 0xFF]);
    let specials = u16::try_from(BATTLE_MESSAGE_SPECIAL_COUNT).unwrap();
    let table = |bad_slot: Option<u16>, bad_special: Option<u16>| {
        let pick = |bad_id: Option<u16>, id| (id, if bad_id == Some(id) { bad } else { eos });
        BattleMessageTable::from_entries(
            (BATTLE_MESSAGE_TABLE_START..BATTLE_MESSAGE_TABLE_END).map(|id| pick(bad_slot, id)),
            (0..specials).map(|id| pick(bad_special, id)),
        )
        .unwrap()
        .encode()
    };
    let id = rom_import::BATTLE_MESSAGE_PACK_ID;
    for record in [
        table(Some(BATTLE_MESSAGE_TABLE_END - 1), None),
        table(None, Some(specials - 1)),
    ] {
        let media = Media::new(&synthetic_pack_replacing(None, &[(id, record)]));
        match load_ready_pack(&media.pack()) {
            Err(error) => assert!(
                matches!(error.problem(), PackProblem::InvalidAsset { id: bad, .. } if bad == id),
                "{error}"
            ),
            Ok(_) => panic!("readiness accepted an undecodable battle message"),
        }
    }
}

/// `FD FE FF` decodes, but battle text cannot expand selector `0xFE`. A
/// template the game prints must not hold it; one no battle prints may.
#[test]
fn a_printed_battle_template_with_an_unexpandable_placeholder_is_not_ready() {
    let (eos, bad): (&[u8], &[u8]) = (&[0xFF], &[0xFD, 0xFE, 0xFF]);
    let special = |symbol: &str| {
        let index = assets::pack::BATTLE_MESSAGE_SPECIAL_TEMPLATES
            .iter()
            .position(|template| template.symbol == symbol)
            .unwrap();
        u16::try_from(index).unwrap()
    };
    let specials = u16::try_from(BATTLE_MESSAGE_SPECIAL_COUNT).unwrap();
    let table = |bad_slot: Option<u16>, bad_special: Option<u16>| {
        let pick = |bad_id: Option<u16>, id| (id, if bad_id == Some(id) { bad } else { eos });
        BattleMessageTable::from_entries(
            (BATTLE_MESSAGE_TABLE_START..BATTLE_MESSAGE_TABLE_END).map(|id| pick(bad_slot, id)),
            (0..specials).map(|id| pick(bad_special, id)),
        )
        .unwrap()
        .encode()
    };
    let id = rom_import::BATTLE_MESSAGE_PACK_ID;
    let ready = |record| {
        let media = Media::new(&synthetic_pack_replacing(None, &[(id, record)]));
        load_ready_pack(&media.pack()).map(|_| ())
    };
    // `STRINGID_ATTACKMISSED` and the wild-battle opening are both printed.
    for record in [
        table(Some(23), None),
        table(None, Some(special("sText_WildPkmnAppeared"))),
    ] {
        match ready(record) {
            Err(error) => assert!(
                matches!(error.problem(), PackProblem::InvalidAsset { id: bad, .. } if bad == id),
                "{error}"
            ),
            Ok(()) => panic!("readiness accepted a printed template battle text cannot expand"),
        }
    }
    // Link battles alone print `sText_LinkTrainerWantsToBattle`.
    for record in [
        table(Some(BATTLE_MESSAGE_TABLE_END - 1), None),
        table(None, Some(special("sText_LinkTrainerWantsToBattle"))),
    ] {
        if let Err(error) = ready(record) {
            panic!("readiness refused a template no battle prints: {error}");
        }
    }
}
