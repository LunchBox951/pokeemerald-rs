use super::*;
use assets::pack::AssetPack;

/// `a`..`m` stand for the texts in the fixtures below.
const CHARMAP: &str = "\
' ' = 00
'$' = FF
'a' = C0
'b' = C1
'c' = C2
'd' = C3
'e' = C4
'f' = C5
'g' = C6
'h' = C7
'i' = C8
'j' = C9
'k' = CA
'l' = CB
'm' = CC
'…' = B0
'\\n' = FE
'\\l' = FA
PLAYER = FD 01
KUN = FD 05
";

const TRAINERS: &str = "\
Route103_Text_DaisyIntro:
	.string \"unmapped zzz$\"

Route103_Text_DaisyDefeated:
	.string \"a$\"

@ a comment between labels
Route103_Text_AmyDefeated:
	.string \"b\\n\"
	.string \"…$\"

Route103_Text_LivDefeated:
	.string \"c$\"
Route103_Text_AmyRematchDefeated::
	.string \"d$\"
Route103_Text_LivRematchDefeated:
	.string \"e$\"
Route103_Text_AndrewDefeated:
	.string \"f$\"
Route103_Text_MiguelDefeated:
	.string \"g$\"
Route103_Text_MiguelRematchDefeated:
	.string \"h$\"
Route103_Text_PeteDefeated:
	.string \"i$\"
Route103_Text_IsabelleDefeated:
	.string \"j$\"
Route103_Text_RhettDefeated:
	.string \"k$\"
Route103_Text_MarcosDefeated:
	.string \"l$\"
Route103_Text_MarcosPostBattle:
	.string \"unmapped zzz$\"
";

const ROUTE_103: &str = "\
Route103_EventScript_Rival::
	end

Route103_EventScript_StartMayBattleTreecko::
	trainerbattle_no_intro TRAINER_MAY_TREECKO, Route103_Text_MayDefeated
	end

Route103_EventScript_StartMayBattleTorchic::
	trainerbattle_no_intro TRAINER_MAY_TORCHIC, Route103_Text_MayDefeated
	end

Route103_EventScript_StartMayBattleMudkip::
	trainerbattle_no_intro TRAINER_MAY_MUDKIP, Route103_Text_MayDefeated
	end

Route103_EventScript_StartBrendanBattleTreecko::
	trainerbattle_no_intro TRAINER_BRENDAN_TREECKO, Route103_Text_BrendanDefeated
	end

Route103_EventScript_StartBrendanBattleTorchic::
	trainerbattle_no_intro TRAINER_BRENDAN_TORCHIC, Route103_Text_BrendanDefeated
	end

Route103_EventScript_StartBrendanBattleMudkip::
	trainerbattle_no_intro TRAINER_BRENDAN_MUDKIP, Route103_Text_BrendanDefeated
	end

@ a comment between scripts
Route103_EventScript_Daisy::
	trainerbattle_single TRAINER_DAISY, Route103_Text_DaisyIntro, Route103_Text_DaisyDefeated
	end

Route103_EventScript_Amy::
	@ a comment before the command
	trainerbattle_double TRAINER_PAIR, Route103_Text_AmyIntro, Route103_Text_AmyDefeated, Route103_Text_AmyShort, Route103_EventScript_AmyAfter @ trailing comment
	end

Route102_EventScript_AmyRematch::
	trainerbattle_rematch_double TRAINER_PAIR, Route103_Text_AmyRematchIntro, Route103_Text_AmyRematchDefeated, Route103_Text_AmyRematchShort
	end

Route103_EventScript_Liv:
	trainerbattle_double TRAINER_PAIR, Route103_Text_LivIntro, Route103_Text_LivDefeated, Route103_Text_LivShort
	end

Route102_EventScript_LivRematch::
	trainerbattle_rematch_double TRAINER_PAIR, Route103_Text_LivRematchIntro, Route103_Text_LivRematchDefeated, Route103_Text_LivRematchShort
	end

Route103_EventScript_Andrew::
	trainerbattle_single TRAINER_ANDREW, Route103_Text_AndrewIntro, Route103_Text_AndrewDefeated
	end

Route103_EventScript_Miguel::
	trainerbattle_single TRAINER_MIGUEL, Route103_Text_MiguelIntro, Route103_Text_MiguelDefeated, Route103_EventScript_MiguelAfter
	end

Route103_EventScript_MiguelRematch::
	trainerbattle_rematch TRAINER_MIGUEL, Route103_Text_MiguelRematchIntro, Route103_Text_MiguelRematchDefeated
	end

Route103_EventScript_Marcos::
	trainerbattle_single TRAINER_MARCOS, Route103_Text_MarcosIntro, Route103_Text_MarcosDefeated
	end

Route103_EventScript_Rhett::
	trainerbattle_single TRAINER_RHETT, Route103_Text_RhettIntro, Route103_Text_RhettDefeated
	end

Route103_EventScript_Pete::
	trainerbattle_single TRAINER_PETE, Route103_Text_PeteIntro, Route103_Text_PeteDefeated
	end

Route103_EventScript_Isabelle::
	trainerbattle_single TRAINER_ISABELLE, Route103_Text_IsabelleIntro, Route103_Text_IsabelleDefeated
	end

Route103_Text_MayDefeated:
	.string \"a{PLAYER}{KUN}\\l\"
	.string \"m$\"

Route103_Text_BrendanDefeated:
	.string \"{PLAYER}$\"
";

/// The streams `CHARMAP` spells for the fixtures, `EOS` included, in ID order.
fn expected() -> Vec<Vec<u8>> {
    vec![
        vec![0xC0, 0xFF],
        vec![0xC1, 0xFE, 0xB0, 0xFF],
        vec![0xC2, 0xFF],
        vec![0xC3, 0xFF],
        vec![0xC4, 0xFF],
        vec![0xC5, 0xFF],
        vec![0xC6, 0xFF],
        vec![0xC7, 0xFF],
        vec![0xC8, 0xFF],
        vec![0xC9, 0xFF],
        vec![0xCA, 0xFF],
        vec![0xCB, 0xFF],
        vec![0xC0, 0xFD, 0x01, 0xFD, 0x05, 0xFA, 0xCC, 0xFF],
        vec![0xFD, 0x01, 0xFF],
    ]
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical(streams: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"TDFS\x01\x00".to_vec();
    out.extend_from_slice(&u16::try_from(streams.len()).unwrap().to_le_bytes());
    for (id, stream) in streams.iter().enumerate() {
        out.extend_from_slice(&u16::try_from(id).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
        out.extend_from_slice(stream);
    }
    out
}

fn fault(result: Located<Vec<u8>>) -> (File, Fault) {
    result.expect_err("expected a source fault")
}

/// `source` with `from` replaced by `to` on the command line under `script`'s header.
fn retarget(source: &str, script: &str, from: &str, to: &str) -> String {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let header = lines
        .iter()
        .position(|line| line.trim_end_matches(':') == script)
        .unwrap();
    let command = lines[header + 1..]
        .iter()
        .position(|line| line.contains(from))
        .unwrap()
        + header
        + 1;
    lines[command] = lines[command].replacen(from, to, 1);
    lines.join("\n") + "\n"
}

fn expected_with(id: usize, stream: &[u8]) -> Vec<u8> {
    let mut streams = expected();
    streams[id] = stream.to_vec();
    canonical(&streams)
}

const ALL_SCRIPTS: [&str; 18] = [
    "Route103_EventScript_Daisy",
    "Route103_EventScript_Amy",
    "Route103_EventScript_Liv",
    "Route102_EventScript_AmyRematch",
    "Route102_EventScript_LivRematch",
    "Route103_EventScript_Andrew",
    "Route103_EventScript_Miguel",
    "Route103_EventScript_MiguelRematch",
    "Route103_EventScript_Pete",
    "Route103_EventScript_Isabelle",
    "Route103_EventScript_Rhett",
    "Route103_EventScript_Marcos",
    "Route103_EventScript_StartMayBattleTreecko",
    "Route103_EventScript_StartMayBattleTorchic",
    "Route103_EventScript_StartMayBattleMudkip",
    "Route103_EventScript_StartBrendanBattleTreecko",
    "Route103_EventScript_StartBrendanBattleTorchic",
    "Route103_EventScript_StartBrendanBattleMudkip",
];

const RIVAL_STARTERS: [(&str, &str); 6] = [
    ("May", "Treecko"),
    ("May", "Torchic"),
    ("May", "Mudkip"),
    ("Brendan", "Treecko"),
    ("Brendan", "Torchic"),
    ("Brendan", "Mudkip"),
];

fn starter(rival: &str, species: &str) -> String {
    format!("Route103_EventScript_Start{rival}Battle{species}")
}

fn line_of(source: &str, needle: &str) -> usize {
    source
        .lines()
        .position(|line| line.contains(needle))
        .unwrap()
        + 1
}

#[test]
fn builds_every_context_with_one_eos_and_the_tokens_kept() {
    // The fixtures also hold unmappable text under unselected labels
    // (`DaisyIntro`, `MarcosPostBattle`), which must not be read.
    assert_eq!(
        build(CHARMAP, TRAINERS, ROUTE_103).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn a_retargeted_defeat_operand_follows_the_script() {
    let cases = [
        (
            "Route103_EventScript_Daisy",
            "Route103_Text_DaisyDefeated",
            "Route103_Text_LivDefeated",
            0,
            0xC2,
        ),
        (
            "Route102_EventScript_AmyRematch",
            "Route103_Text_AmyRematchDefeated",
            "Route103_Text_LivRematchDefeated",
            3,
            0xC4,
        ),
        (
            "Route103_EventScript_MiguelRematch",
            "Route103_Text_MiguelRematchDefeated",
            "Route103_Text_PeteDefeated",
            7,
            0xC8,
        ),
        (
            "Route103_EventScript_Amy",
            "Route103_Text_AmyDefeated",
            "Route103_Text_DaisyDefeated",
            1,
            0xC0,
        ),
        (
            "Route103_EventScript_Pete",
            "Route103_Text_PeteDefeated",
            "Route103_Text_MarcosDefeated",
            8,
            0xCB,
        ),
    ];
    for (script, from, to, id, byte) in cases {
        let route_103 = retarget(ROUTE_103, script, from, to);
        assert_eq!(
            build(CHARMAP, TRAINERS, &route_103).unwrap(),
            expected_with(id, &[byte, 0xFF]),
            "{script}"
        );
    }
}

#[test]
fn rivals_follow_their_scripts_when_every_starter_agrees() {
    for (rival, id) in [("May", 12), ("Brendan", 13)] {
        let mut route_103 = ROUTE_103.to_owned();
        for species in ["Treecko", "Torchic", "Mudkip"] {
            route_103 = retarget(
                &route_103,
                &starter(rival, species),
                &format!("Route103_Text_{rival}Defeated"),
                "Route103_Text_SyntheticDefeated",
            );
        }
        let route_103 = format!("{route_103}Route103_Text_SyntheticDefeated:\n\t.string \"m$\"\n");
        assert_eq!(
            build(CHARMAP, TRAINERS, &route_103).unwrap(),
            expected_with(id, &[0xCC, 0xFF]),
            "{rival}"
        );
    }
}

#[test]
fn a_rival_starter_that_disagrees_with_the_others_is_refused() {
    for (rival, species) in RIVAL_STARTERS {
        let route_103 = retarget(
            ROUTE_103,
            &starter(rival, species),
            &format!("Route103_Text_{rival}Defeated"),
            "Route103_Text_SyntheticDefeated",
        );
        let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
        assert_eq!(file, File::Route103, "{rival} {species}");
        assert!(
            fault_.detail.contains("Route103_Text_SyntheticDefeated")
                && fault_
                    .detail
                    .contains(&format!("Route103_Text_{rival}Defeated"))
                && fault_.detail.contains(&starter(rival, species)),
            "{rival} {species}: {fault_:?}"
        );
        assert!(fault_.line > 0);
    }
}

#[test]
fn a_defeat_operand_naming_a_text_in_the_other_file_is_refused() {
    let route_103 = retarget(
        ROUTE_103,
        "Route103_EventScript_Daisy",
        "Route103_Text_DaisyDefeated",
        "Route103_Text_MayDefeated",
    );
    let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
    assert_eq!(file, File::Trainers);
    assert_eq!(fault_.line, 0);
    assert!(
        fault_.detail.contains("Route103_Text_MayDefeated"),
        "{fault_:?}"
    );

    let mut route_103 = ROUTE_103.to_owned();
    for species in ["Treecko", "Torchic", "Mudkip"] {
        route_103 = retarget(
            &route_103,
            &starter("May", species),
            "Route103_Text_MayDefeated",
            "Route103_Text_DaisyDefeated",
        );
    }
    let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
    assert_eq!(file, File::Route103);
    assert!(
        fault_.detail.contains("Route103_Text_DaisyDefeated"),
        "{fault_:?}"
    );
}

#[test]
fn a_missing_script_is_refused_by_name() {
    for script in ALL_SCRIPTS {
        let route_103 = ROUTE_103.replace(&format!("{script}:"), &format!("{script}Renamed:"));
        let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
        assert_eq!(file, File::Route103, "{script}");
        assert_eq!(fault_.line, 0, "{script}");
        assert!(fault_.detail.contains(script), "{script}: {fault_:?}");
    }
}

#[test]
fn a_script_defined_twice_is_refused_at_the_second_definition() {
    let twice = format!("{ROUTE_103}Route103_EventScript_Daisy::\n\tend\n");
    let (file, fault_) = fault(build(CHARMAP, TRAINERS, &twice));
    assert_eq!(file, File::Route103);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count() - 1);
}

#[test]
fn a_script_with_no_command_is_refused_at_its_definition() {
    let route_103 = ROUTE_103.replace(
        "Route103_EventScript_Daisy::\n\ttrainerbattle_single TRAINER_DAISY, Route103_Text_DaisyIntro, Route103_Text_DaisyDefeated\n\tend\n",
        "Route103_EventScript_Daisy::\n",
    );
    let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
    assert_eq!(file, File::Route103);
    assert!(fault_.detail.contains("no command"), "{fault_:?}");
    assert_eq!(
        fault_.line,
        line_of(&route_103, "Route103_EventScript_Daisy::")
    );
}

#[test]
fn only_the_first_command_of_a_script_is_read() {
    let route_103 = ROUTE_103.replace(
        "Route103_EventScript_Daisy::\n",
        "Route103_EventScript_Daisy::\n\tend\n",
    );
    let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
    assert_eq!(file, File::Route103);
    assert!(
        fault_.detail.contains("supported trainerbattle"),
        "{fault_:?}"
    );
    assert_eq!(
        fault_.line,
        line_of(&route_103, "Route103_EventScript_Daisy::") + 1
    );
}

#[test]
fn malformed_trainerbattle_operands_are_refused_at_the_command() {
    let daisy =
        "trainerbattle_single TRAINER_DAISY, Route103_Text_DaisyIntro, Route103_Text_DaisyDefeated";
    let malformed = [
        "trainerbattle_single TRAINER_DAISY, Route103_Text_DaisyIntro",
        "trainerbattle_single A, B, Route103_Text_DaisyDefeated, D, E, F",
        "trainerbattle_single A, B, , D",
        "trainerbattle_single A, B, Route103_Text_DaisyDefeated,",
        "trainerbattle_single A, B, Route103_Text_DaisyDefeated+4",
        "trainerbattle_single A, B, 123",
        "trainerbattle_double A, B, Route103_Text_DaisyDefeated",
        "trainerbattle_rematch A, B",
        "trainerbattle_rematch A, B, Route103_Text_DaisyDefeated, D",
        "trainerbattle_rematch_double A, B, Route103_Text_DaisyDefeated",
        "trainerbattle_no_intro A, Route103_Text_DaisyDefeated, C",
        "trainerbattle_no_intro A",
        "trainerbattle A, B, Route103_Text_DaisyDefeated",
    ];
    for command in malformed {
        let route_103 = retarget(ROUTE_103, "Route103_EventScript_Daisy", daisy, command);
        let (file, fault_) = fault(build(CHARMAP, TRAINERS, &route_103));
        assert_eq!(file, File::Route103, "{command}");
        assert_eq!(
            fault_.line,
            line_of(&route_103, command),
            "{command}: {fault_:?}"
        );
        assert!(
            fault_.detail.contains("Route103_EventScript_Daisy"),
            "{command}: {fault_:?}"
        );
    }
}

#[test]
fn every_trainerbattle_form_reads_its_defeat_operand() {
    // Each form names a defeat text other than Daisy's own, so a form whose
    // operand is not read leaves Daisy's `a` (`C0`) in place.
    let forms = [
        (
            "trainerbattle_single A, B, Route103_Text_PeteDefeated",
            0xC8,
        ),
        (
            "trainerbattle_single A, B, Route103_Text_LivDefeated, D, E",
            0xC2,
        ),
        (
            "trainerbattle_double A, B, Route103_Text_AmyRematchDefeated, D",
            0xC3,
        ),
        (
            "trainerbattle_double A, B, Route103_Text_LivRematchDefeated, D, E, F",
            0xC4,
        ),
        (
            "trainerbattle_rematch A, B, Route103_Text_AndrewDefeated",
            0xC5,
        ),
        (
            "trainerbattle_rematch_double A, B, Route103_Text_MiguelDefeated, D",
            0xC6,
        ),
        (
            "trainerbattle_no_intro A, Route103_Text_MiguelRematchDefeated",
            0xC7,
        ),
    ];
    let daisy =
        "trainerbattle_single TRAINER_DAISY, Route103_Text_DaisyIntro, Route103_Text_DaisyDefeated";
    for (command, byte) in forms {
        let route_103 = retarget(ROUTE_103, "Route103_EventScript_Daisy", daisy, command);
        assert_eq!(
            build(CHARMAP, TRAINERS, &route_103).unwrap(),
            expected_with(0, &[byte, 0xFF]),
            "{command}"
        );
    }
}

#[test]
fn a_malformed_script_command_names_the_upstream_file_and_line() {
    let dir =
        std::env::temp_dir().join(format!("pokeemerald-rs-tdfs-script-{}", std::process::id()));
    let route_103 = ROUTE_103.replace(
        "trainerbattle_single TRAINER_DAISY, ",
        "trainerbattle_single ",
    );
    for (path, text) in [
        (CHARMAP_PATH, CHARMAP),
        (TRAINERS_PATH, TRAINERS),
        (ROUTE_103_PATH, route_103.as_str()),
    ] {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    let line = line_of(&route_103, "trainerbattle_single Route103_Text_DaisyIntro");
    assert!(matches!(
        extract_trainer_defeat_speech(&dir, &mut writer),
        Err(ExtractError::TrainerDefeatSpeechSource { line: got, ref path, .. })
            if got == line && path.ends_with(ROUTE_103_PATH)
    ));
    assert_eq!(writer.len(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_label_is_refused_naming_its_file() {
    let (file, fault_) = fault(build(
        CHARMAP,
        &TRAINERS.replace("Route103_Text_PeteDefeated", "Route103_Text_PeteRenamed"),
        ROUTE_103,
    ));
    assert_eq!(file, File::Trainers);
    assert_eq!(fault_.line, 0);
    assert!(
        fault_.detail.contains("Route103_Text_PeteDefeated"),
        "{fault_:?}"
    );

    let (file, fault_) = fault(build(
        CHARMAP,
        TRAINERS,
        &ROUTE_103.replace("Route103_Text_BrendanDefeated:", "Route103_Text_Other:"),
    ));
    assert_eq!(file, File::Route103);
    assert!(
        fault_.detail.contains("Route103_Text_BrendanDefeated"),
        "{fault_:?}"
    );
}

#[test]
fn a_label_defined_twice_is_refused_with_its_line() {
    let twice = format!("{TRAINERS}Route103_Text_AmyDefeated:\n\t.string \"a$\"\n");
    let (file, fault_) = fault(build(CHARMAP, &twice, ROUTE_103));
    assert_eq!(file, File::Trainers);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count() - 1);
}

#[test]
fn a_selected_label_with_another_directive_is_refused() {
    let (file, fault_) = fault(build(
        CHARMAP,
        &TRAINERS.replace("\t.string \"c$\"", "\t.byte 0xFF"),
        ROUTE_103,
    ));
    assert_eq!(file, File::Trainers);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");
}

#[test]
fn unmappable_text_in_a_selected_label_names_its_file_and_line() {
    let (file, fault_) = fault(build(
        CHARMAP,
        TRAINERS,
        &ROUTE_103.replace("{PLAYER}$", "{NOPE}$"),
    ));
    assert_eq!(file, File::Route103);
    assert!(
        fault_.detail.contains("unknown charmap constant"),
        "{fault_:?}"
    );
    let text_line = ROUTE_103
        .lines()
        .position(|line| line.contains("{PLAYER}$"))
        .unwrap()
        + 1;
    assert_eq!(fault_.line, text_line);

    let (file, fault_) = fault(build(
        CHARMAP,
        &TRAINERS.replace("\"d$\"", "\"~$\""),
        ROUTE_103,
    ));
    assert_eq!(file, File::Trainers);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");

    assert_eq!(
        fault(build("'a' = 1\n", TRAINERS, ROUTE_103)).0,
        File::Charmap
    );
}

#[test]
fn a_text_with_no_terminator_is_refused_by_the_schema() {
    let (_, fault_) = fault(build(
        CHARMAP,
        &TRAINERS.replace("\"a$\"", "\"a\""),
        ROUTE_103,
    ));
    assert!(fault_.detail.contains("id 0"), "{fault_:?}");
}

#[test]
fn a_rival_text_with_no_terminator_names_the_script_file() {
    let (file, fault_) = fault(build(
        CHARMAP,
        TRAINERS,
        &ROUTE_103.replace("\"{PLAYER}$\"", "\"{PLAYER}\""),
    ));
    assert_eq!(file, File::Route103);
    assert!(fault_.detail.contains("id 13"), "{fault_:?}");
}

#[test]
fn extractor_pushes_exactly_one_entry_and_nothing_on_failure() {
    let dir = std::env::temp_dir().join(format!("pokeemerald-rs-tdfs-{}", std::process::id()));
    for (path, text) in [
        (CHARMAP_PATH, CHARMAP),
        (TRAINERS_PATH, TRAINERS),
        (ROUTE_103_PATH, ROUTE_103),
    ] {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    extract_trainer_defeat_speech(&dir, &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    std::fs::write(dir.join(ROUTE_103_PATH), "").unwrap();
    let mut writer = PackWriter::new();
    assert!(matches!(
        extract_trainer_defeat_speech(&dir, &mut writer),
        Err(ExtractError::TrainerDefeatSpeechSource { line: 0, ref path, .. })
            if path.ends_with(ROUTE_103_PATH)
    ));
    assert_eq!(writer.len(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn defeat_speeches_are_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-extract-test-trainer-defeat-speech-{}.pack",
        std::process::id()
    ));
    super::super::extract_to(&path).expect("extraction should succeed against a real checkout");
    let pack = AssetPack::load(&path).unwrap();
    let table = pack.trainer_defeat_speeches().unwrap();
    // Checked by shape, not spelled out, so no game text is committed:
    // every speech is one `EOS`-terminated stream, and the rivals keep
    // `{PLAYER}` (`FD 01`), May also `{KUN}` (`FD 05`), as placeholder tokens.
    let has = |speech: &[u8], token: [u8; 2]| speech.windows(2).any(|pair| pair == token);
    for context in TrainerDefeatSpeechContext::ALL {
        let speech = table.speech(context);
        // One `EOS`, at the end.
        assert_eq!(
            speech.iter().position(|&b| b == 0xFF),
            Some(speech.len() - 1),
            "{context:?}"
        );
    }
    let may = table.speech(TrainerDefeatSpeechContext::Route103May);
    assert!(has(may, [0xFD, 0x01]) && has(may, [0xFD, 0x05]));
    assert!(has(
        table.speech(TrainerDefeatSpeechContext::Route103Brendan),
        [0xFD, 0x01]
    ));
    // The two Amy/Liv defeat speeches and their rematches differ.
    let shared = [
        TrainerDefeatSpeechContext::Route103Amy,
        TrainerDefeatSpeechContext::Route103Liv,
        TrainerDefeatSpeechContext::Route103AmyRematch,
        TrainerDefeatSpeechContext::Route103LivRematch,
    ];
    for (i, a) in shared.iter().enumerate() {
        for b in &shared[i + 1..] {
            assert_ne!(table.speech(*a), table.speech(*b));
        }
    }
    let _ = std::fs::remove_file(path);
}
