use super::*;

fn envelope(attack: u8, decay: u8, sustain: u8, release: u8) -> Envelope {
    Envelope {
        attack,
        decay,
        sustain,
        release,
    }
}

/// The hardware byte upstream's four CGB voice macros encode a nonzero
/// second operand into (see [`parse_cgb_length`]).
fn encoded_cgb_length(operand: u8) -> u8 {
    0x80 | operand
}

#[test]
fn parses_a_simple_group_with_a_leaf_slot_of_every_kind() {
    let text = "\
voice_group demo
\tvoice_directsound 60, 0, DirectSoundWaveData_sc88pro_flute, 255, 0, 255, 165
\tvoice_directsound_no_resample 60, 64, DirectSoundWaveData_bass_drum, 255, 0, 255, 242
\tvoice_directsound_alt 60, 0, DirectSoundWaveData_bicycle_bell, 255, 0, 255, 165
\tvoice_square_1 60, 0, 0, 2, 0, 0, 15, 0
\tvoice_square_1_alt 60, 0, 38, 2, 1, 0, 0, 0
\tvoice_square_2 60, 0, 2, 0, 0, 9, 2
\tvoice_square_2_alt 60, 0, 1, 1, 1, 6, 2
\tvoice_programmable_wave 60, 0, ProgrammableWaveData_1, 0, 7, 15, 1
\tvoice_programmable_wave_alt 60, 0, ProgrammableWaveData_2, 0, 7, 15, 0
\tvoice_noise 60, 0, 0, 0, 0, 15, 0
\tvoice_noise_alt 60, 0, 1, 0, 0, 15, 0
";
    let group = parse_voice_group(text).unwrap();
    assert_eq!(group.label, "demo");
    assert_eq!(group.starting_note, 0);
    assert_eq!(group.slots.len(), 11);

    assert_eq!(
        group.slots[0],
        RawSlot::DirectSound {
            base_key: 60,
            pan: None,
            sample_symbol: "DirectSoundWaveData_sc88pro_flute".to_owned(),
            envelope: envelope(255, 0, 255, 165),
            mode: DirectSoundMode::Resampled,
        }
    );
    match &group.slots[1] {
        RawSlot::DirectSound { pan, mode, .. } => {
            assert_eq!(*pan, Some(64));
            assert!(matches!(mode, DirectSoundMode::Fixed));
        }
        other => panic!("expected DirectSound, got {other:?}"),
    }
    match &group.slots[2] {
        RawSlot::DirectSound { mode, .. } => assert!(matches!(mode, DirectSoundMode::Reverse)),
        other => panic!("expected DirectSound, got {other:?}"),
    }
    match &group.slots[3] {
        RawSlot::Square1 {
            fixed_rate, duty, ..
        } => {
            assert!(!fixed_rate);
            assert_eq!(*duty, 2);
        }
        other => panic!("expected Square1, got {other:?}"),
    }
    match &group.slots[4] {
        RawSlot::Square1 { fixed_rate, .. } => assert!(fixed_rate),
        other => panic!("expected Square1, got {other:?}"),
    }
    match &group.slots[5] {
        RawSlot::Square2 { fixed_rate, .. } => assert!(!fixed_rate),
        other => panic!("expected Square2, got {other:?}"),
    }
    match &group.slots[6] {
        RawSlot::Square2 { fixed_rate, .. } => assert!(fixed_rate),
        other => panic!("expected Square2, got {other:?}"),
    }
    match &group.slots[7] {
        RawSlot::ProgrammableWave {
            wave_symbol,
            fixed_rate,
            ..
        } => {
            assert_eq!(wave_symbol, "ProgrammableWaveData_1");
            assert!(!fixed_rate);
        }
        other => panic!("expected ProgrammableWave, got {other:?}"),
    }
    match &group.slots[8] {
        RawSlot::ProgrammableWave {
            wave_symbol,
            fixed_rate,
            ..
        } => {
            assert_eq!(wave_symbol, "ProgrammableWaveData_2");
            assert!(fixed_rate);
        }
        other => panic!("expected ProgrammableWave, got {other:?}"),
    }
    match &group.slots[9] {
        RawSlot::Noise {
            fixed_rate, period, ..
        } => {
            assert!(!fixed_rate);
            assert_eq!(*period, 0);
        }
        other => panic!("expected Noise, got {other:?}"),
    }
    match &group.slots[10] {
        RawSlot::Noise {
            fixed_rate, period, ..
        } => {
            assert!(fixed_rate);
            assert_eq!(*period, 1);
        }
        other => panic!("expected Noise, got {other:?}"),
    }
}

#[test]
fn every_leaf_slot_decodes_all_of_its_operands() {
    let text = "\
voice_group operand_matrix
\tvoice_directsound 20, 0, DirectSoundWaveData_operand_a, 40, 41, 42, 43
\tvoice_directsound_no_resample 21, 44, DirectSoundWaveData_operand_b, 45, 46, 47, 48
\tvoice_directsound_alt 22, 49, DirectSoundWaveData_operand_c, 50, 51, 52, 53
\tvoice_square_1 23, 54, 55, 0, 1, 2, 8, 3
\tvoice_square_1_alt 24, 60, 61, 1, 2, 3, 9, 4
\tvoice_square_2 25, 66, 2, 3, 4, 10, 5
\tvoice_square_2_alt 26, 71, 3, 4, 5, 11, 6
\tvoice_programmable_wave 27, 76, ProgrammableWaveData_operand_a, 5, 6, 12, 7
\tvoice_programmable_wave_alt 28, 81, ProgrammableWaveData_operand_b, 6, 7, 13, 0
\tvoice_noise 29, 86, 0, 1, 2, 14, 3
\tvoice_noise_alt 30, 92, 1, 2, 3, 15, 4
";

    let group = parse_voice_group(text).unwrap();

    assert_eq!(
        group.slots,
        vec![
            RawSlot::DirectSound {
                base_key: 20,
                pan: None,
                sample_symbol: "DirectSoundWaveData_operand_a".to_owned(),
                envelope: envelope(40, 41, 42, 43),
                mode: DirectSoundMode::Resampled,
            },
            RawSlot::DirectSound {
                base_key: 21,
                pan: Some(44),
                sample_symbol: "DirectSoundWaveData_operand_b".to_owned(),
                envelope: envelope(45, 46, 47, 48),
                mode: DirectSoundMode::Fixed,
            },
            RawSlot::DirectSound {
                base_key: 22,
                pan: Some(49),
                sample_symbol: "DirectSoundWaveData_operand_c".to_owned(),
                envelope: envelope(50, 51, 52, 53),
                mode: DirectSoundMode::Reverse,
            },
            RawSlot::Square1 {
                base_key: 23,
                length: encoded_cgb_length(54),
                sweep: 55,
                duty: 0,
                envelope: envelope(1, 2, 8, 3),
                fixed_rate: false,
            },
            RawSlot::Square1 {
                base_key: 24,
                length: encoded_cgb_length(60),
                sweep: 61,
                duty: 1,
                envelope: envelope(2, 3, 9, 4),
                fixed_rate: true,
            },
            RawSlot::Square2 {
                base_key: 25,
                length: encoded_cgb_length(66),
                duty: 2,
                envelope: envelope(3, 4, 10, 5),
                fixed_rate: false,
            },
            RawSlot::Square2 {
                base_key: 26,
                length: encoded_cgb_length(71),
                duty: 3,
                envelope: envelope(4, 5, 11, 6),
                fixed_rate: true,
            },
            RawSlot::ProgrammableWave {
                base_key: 27,
                length: encoded_cgb_length(76),
                wave_symbol: "ProgrammableWaveData_operand_a".to_owned(),
                envelope: envelope(5, 6, 12, 7),
                fixed_rate: false,
            },
            RawSlot::ProgrammableWave {
                base_key: 28,
                length: encoded_cgb_length(81),
                wave_symbol: "ProgrammableWaveData_operand_b".to_owned(),
                envelope: envelope(6, 7, 13, 0),
                fixed_rate: true,
            },
            RawSlot::Noise {
                base_key: 29,
                length: encoded_cgb_length(86),
                period: 0,
                envelope: envelope(1, 2, 14, 3),
                fixed_rate: false,
            },
            RawSlot::Noise {
                base_key: 30,
                length: encoded_cgb_length(92),
                period: 1,
                envelope: envelope(2, 3, 15, 4),
                fixed_rate: true,
            },
        ]
    );
}

#[test]
fn parses_a_starting_note_bias_on_the_declaration_line() {
    let text = "voice_group rs_drumset, 36\n\tvoice_square_1 60, 0, 0, 2, 0, 0, 15, 0\n";
    let group = parse_voice_group(text).unwrap();
    assert_eq!(group.label, "rs_drumset");
    assert_eq!(group.starting_note, 36);
    assert_eq!(group.slots.len(), 1);
}

#[test]
fn parses_a_key_split_slot() {
    let text = "voice_group title\n\tvoice_keysplit voicegroup_piano_keysplit, keysplit_piano\n";
    let group = parse_voice_group(text).unwrap();
    assert_eq!(
        group.slots[0],
        RawSlot::KeySplit {
            child_label: "piano_keysplit".to_owned(),
            table_label: "piano".to_owned(),
        }
    );
}

#[test]
fn parses_a_rhythm_slot() {
    let text = "voice_group title\n\tvoice_keysplit_all voicegroup_rs_drumset\n";
    let group = parse_voice_group(text).unwrap();
    assert_eq!(
        group.slots[0],
        RawSlot::Rhythm {
            child_label: "rs_drumset".to_owned(),
        }
    );
}

#[test]
fn blank_lines_and_comments_are_ignored() {
    let text = "\n@ a comment\nvoice_group demo\n\n@ another comment\n\tvoice_square_1 60, 0, 0, 2, 0, 0, 15, 0\n\n";
    let group = parse_voice_group(text).unwrap();
    assert_eq!(group.label, "demo");
    assert_eq!(group.slots.len(), 1);
}

#[test]
fn a_file_with_no_declaration_is_rejected() {
    let text = "@ just a comment\n\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MissingVoiceGroupDeclaration)
    );
}

#[test]
fn a_non_voice_group_first_line_is_rejected() {
    let text = "voice_square_1 60, 0, 0, 2, 0, 0, 15, 0\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MissingVoiceGroupDeclaration)
    );
}

#[test]
fn a_bad_starting_note_is_rejected() {
    let text = "voice_group demo, not_a_number\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::InvalidVoiceGroupStartingNote)
    );
}

#[test]
fn a_voice_group_declaration_with_a_surplus_operand_is_rejected() {
    let text = "voice_group demo, 36, surplus\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MissingVoiceGroupDeclaration)
    );
}

#[test]
fn a_line_with_too_few_operands_is_malformed() {
    let text = "voice_group demo\n\tvoice_square_1 60, 0\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MalformedVoiceSlot {
            group: "demo".to_owned(),
            line: "voice_square_1 60, 0".to_owned(),
        })
    );
}

#[test]
fn a_voice_slot_with_a_surplus_operand_is_rejected() {
    let lines = [
        "voice_directsound 60, 0, DirectSoundWaveData_test, 255, 0, 255, 0, surplus",
        "voice_directsound_no_resample 60, 0, DirectSoundWaveData_test, 255, 0, 255, 0, surplus",
        "voice_directsound_alt 60, 0, DirectSoundWaveData_test, 255, 0, 255, 0, surplus",
        "voice_square_1 60, 0, 0, 2, 0, 0, 15, 0, surplus",
        "voice_square_1_alt 60, 0, 0, 2, 0, 0, 15, 0, surplus",
        "voice_square_2 60, 0, 2, 0, 0, 15, 0, surplus",
        "voice_square_2_alt 60, 0, 2, 0, 0, 15, 0, surplus",
        "voice_programmable_wave 60, 0, ProgrammableWaveData_1, 0, 0, 15, 0, surplus",
        "voice_programmable_wave_alt 60, 0, ProgrammableWaveData_1, 0, 0, 15, 0, surplus",
        "voice_noise 60, 0, 0, 0, 0, 15, 0, surplus",
        "voice_noise_alt 60, 0, 0, 0, 0, 15, 0, surplus",
    ];

    for line in lines {
        let text = format!("voice_group demo\n\t{line}\n");
        assert_eq!(
            parse_voice_group(&text),
            Err(VoiceGroupError::MalformedVoiceSlot {
                group: "demo".to_owned(),
                line: line.to_owned(),
            }),
            "expected a surplus operand to be rejected: {line}"
        );
    }
}

#[test]
fn a_keysplit_slot_with_a_surplus_operand_is_rejected() {
    let lines = [
        "voice_keysplit voicegroup_piano_keysplit, keysplit_piano, surplus",
        "voice_keysplit_all voicegroup_rs_drumset, surplus",
    ];

    for line in lines {
        let text = format!("voice_group demo\n\t{line}\n");
        assert_eq!(
            parse_voice_group(&text),
            Err(VoiceGroupError::MalformedVoiceSlot {
                group: "demo".to_owned(),
                line: line.to_owned(),
            }),
            "expected a surplus operand to be rejected: {line}"
        );
    }
}

#[test]
fn a_non_numeric_operand_is_malformed() {
    let text = "voice_group demo\n\tvoice_square_1 sixty, 0, 0, 2, 0, 0, 15, 0\n";
    assert!(matches!(
        parse_voice_group(text),
        Err(VoiceGroupError::MalformedVoiceSlot { .. })
    ));
}

#[test]
fn a_direct_sound_pan_above_the_schema_maximum_is_rejected() {
    let text = "\
voice_group demo
\tvoice_directsound 60, 128, DirectSoundWaveData_test, 255, 0, 255, 0
";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::PanOverrideOutOfRange {
            group: "demo".to_owned(),
            pan: 128,
        })
    );
}

#[test]
fn the_maximum_direct_sound_pan_override_is_accepted() {
    let text = "\
voice_group demo
\tvoice_directsound 60, 127, DirectSoundWaveData_test, 255, 0, 255, 0
";
    let group = parse_voice_group(text).unwrap();
    assert!(matches!(
        group.slots.as_slice(),
        [RawSlot::DirectSound { pan: Some(127), .. }]
    ));
}

#[test]
fn square_duties_above_the_schema_maximum_are_rejected() {
    let square1 = "voice_group demo\n\tvoice_square_1 60, 0, 0, 4, 0, 0, 15, 0\n";
    let square2 = "voice_group demo\n\tvoice_square_2 60, 0, 4, 0, 0, 15, 0\n";
    for text in [square1, square2] {
        assert_eq!(
            parse_voice_group(text),
            Err(VoiceGroupError::SquareDutyOutOfRange {
                group: "demo".to_owned(),
                duty: 4,
            }),
            "expected an out-of-domain duty to be rejected: {text}"
        );
    }
}

#[test]
fn the_maximum_square_duty_is_accepted_for_both_channels() {
    let text = "\
voice_group demo
\tvoice_square_1 60, 0, 0, 3, 0, 0, 15, 0
\tvoice_square_2 60, 0, 3, 0, 0, 15, 0
";
    let group = parse_voice_group(text).unwrap();
    assert!(matches!(
        group.slots.as_slice(),
        [
            RawSlot::Square1 { duty: 3, .. },
            RawSlot::Square2 { duty: 3, .. },
        ]
    ));
}

#[test]
fn the_maximum_cgb_envelope_operands_are_accepted() {
    let text = "\
voice_group demo
\tvoice_square_1 60, 0, 0, 3, 7, 7, 15, 7
\tvoice_square_2 60, 0, 3, 7, 7, 15, 7
\tvoice_programmable_wave 60, 0, ProgrammableWaveData_1, 7, 7, 15, 7
\tvoice_noise 60, 0, 1, 7, 7, 15, 7
";
    let group = parse_voice_group(text).unwrap();
    for slot in &group.slots {
        let actual = match slot {
            RawSlot::Square1 { envelope, .. }
            | RawSlot::Square2 { envelope, .. }
            | RawSlot::ProgrammableWave { envelope, .. }
            | RawSlot::Noise { envelope, .. } => envelope,
            other => panic!("expected a CGB slot, got {other:?}"),
        };
        assert_eq!(*actual, envelope(7, 7, 15, 7));
    }
}

#[test]
fn cgb_envelope_operands_above_the_assembly_maximum_are_rejected() {
    let cases = [
        (
            "voice_square_1 60, 0, 0, 3, 8, 0, 0, 0",
            "attack",
            8_u8,
            7_u8,
        ),
        ("voice_square_1_alt 60, 0, 0, 3, 0, 8, 0, 0", "decay", 8, 7),
        ("voice_square_2 60, 0, 3, 0, 0, 16, 0", "sustain", 16, 15),
        ("voice_square_2_alt 60, 0, 3, 0, 0, 0, 8", "release", 8, 7),
        (
            "voice_programmable_wave 60, 0, ProgrammableWaveData_1, 8, 0, 0, 0",
            "attack",
            8,
            7,
        ),
        (
            "voice_programmable_wave_alt 60, 0, ProgrammableWaveData_1, 0, 8, 0, 0",
            "decay",
            8,
            7,
        ),
        ("voice_noise 60, 0, 1, 0, 0, 16, 0", "sustain", 16, 15),
        ("voice_noise_alt 60, 0, 1, 0, 0, 0, 8", "release", 8, 7),
    ];
    for (line, operand, value, maximum) in cases {
        let text = format!("voice_group demo\n\t{line}\n");
        assert_eq!(
            parse_voice_group(&text),
            Err(VoiceGroupError::CgbEnvelopeOutOfRange {
                group: "demo".to_owned(),
                operand,
                value,
                maximum,
            }),
            "expected an out-of-domain CGB envelope operand to be rejected: {line}"
        );
    }
}

#[test]
fn the_maximum_noise_period_is_accepted_for_both_channels() {
    let text = "\
voice_group demo
\tvoice_noise 60, 0, 1, 0, 0, 0, 0
\tvoice_noise_alt 60, 0, 1, 0, 0, 0, 0
";
    let group = parse_voice_group(text).unwrap();
    assert!(matches!(
        group.slots.as_slice(),
        [
            RawSlot::Noise { period: 1, .. },
            RawSlot::Noise { period: 1, .. },
        ]
    ));
}

#[test]
fn noise_periods_above_the_assembly_maximum_are_rejected() {
    for macro_name in ["voice_noise", "voice_noise_alt"] {
        let text = format!("voice_group demo\n\t{macro_name} 60, 0, 2, 0, 0, 0, 0\n");
        assert_eq!(
            parse_voice_group(&text),
            Err(VoiceGroupError::NoisePeriodOutOfRange {
                group: "demo".to_owned(),
                period: 2,
            }),
            "expected an out-of-domain noise period to be rejected: {text}"
        );
    }
}

#[test]
fn the_maximum_cgb_length_operand_is_encoded_for_every_family() {
    let text = "\
voice_group demo
\tvoice_square_1 60, 127, 0, 0, 0, 0, 0, 0
\tvoice_square_2 60, 127, 0, 0, 0, 0, 0
\tvoice_programmable_wave 60, 127, ProgrammableWaveData_1, 0, 0, 0, 0
\tvoice_noise 60, 127, 0, 0, 0, 0, 0
";
    let group = parse_voice_group(text).unwrap();
    for slot in &group.slots {
        let length = match slot {
            RawSlot::Square1 { length, .. }
            | RawSlot::Square2 { length, .. }
            | RawSlot::ProgrammableWave { length, .. }
            | RawSlot::Noise { length, .. } => *length,
            other => panic!("expected a CGB slot, got {other:?}"),
        };
        assert_eq!(length, encoded_cgb_length(127));
    }
}

#[test]
fn a_cgb_length_operand_above_the_schema_maximum_is_rejected() {
    let lines = [
        "voice_square_1 60, 128, 0, 0, 0, 0, 0, 0",
        "voice_square_2 60, 128, 0, 0, 0, 0, 0",
        "voice_programmable_wave 60, 128, ProgrammableWaveData_1, 0, 0, 0, 0",
        "voice_noise 60, 128, 0, 0, 0, 0, 0",
    ];
    for line in lines {
        let text = format!("voice_group demo\n\t{line}\n");
        assert_eq!(
            parse_voice_group(&text),
            Err(VoiceGroupError::CgbLengthOutOfRange {
                group: "demo".to_owned(),
                length: 128,
            }),
            "expected an out-of-domain CGB length operand to be rejected: {line}"
        );
    }
}

#[test]
fn an_unrecognized_macro_is_rejected() {
    let text = "voice_group demo\n\tvoice_bogus 1, 2, 3\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::UnknownVoiceMacro {
            group: "demo".to_owned(),
            macro_name: "voice_bogus".to_owned(),
        })
    );
}

#[test]
fn a_keysplit_reference_missing_its_prefix_is_rejected() {
    let text = "voice_group demo\n\tvoice_keysplit piano_keysplit, keysplit_piano\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MalformedReference {
            group: "demo".to_owned(),
            reference: "piano_keysplit".to_owned(),
            expected_prefix: "voicegroup_",
        })
    );
}

#[test]
fn a_keysplit_table_reference_missing_its_prefix_is_rejected() {
    let text = "voice_group demo\n\tvoice_keysplit voicegroup_piano_keysplit, piano\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MalformedReference {
            group: "demo".to_owned(),
            reference: "piano".to_owned(),
            expected_prefix: "keysplit_",
        })
    );
}

#[test]
fn a_rhythm_reference_missing_its_prefix_is_rejected() {
    let text = "voice_group demo\n\tvoice_keysplit_all rs_drumset\n";
    assert_eq!(
        parse_voice_group(text),
        Err(VoiceGroupError::MalformedReference {
            group: "demo".to_owned(),
            reference: "rs_drumset".to_owned(),
            expected_prefix: "voicegroup_",
        })
    );
}

const KEYSPLIT_SAMPLE: &str = "\
keysplit piano, 36
\tsplit 0, 55
\tsplit 1, 70
\tsplit 2, 91
\tsplit 3, 108

keysplit tuba, 24
\tsplit 0, 42
\tsplit 1, 108
";

#[test]
fn parses_every_keysplit_block_with_the_documented_starting_note_bias() {
    let tables = parse_keysplit_tables(KEYSPLIT_SAMPLE).unwrap();
    assert_eq!(tables.len(), 2);

    let piano = &tables["piano"];
    assert_eq!(piano.starting_note, 36);
    let expected_piano = [
        vec![0; 55 - 36],
        vec![1; 70 - 55],
        vec![2; 91 - 70],
        vec![3; 108 - 91],
    ]
    .concat();
    assert_eq!(piano.table, expected_piano);

    let tuba = &tables["tuba"];
    assert_eq!(tuba.starting_note, 24);
    assert_eq!(tuba.table.len(), 84);
    assert_eq!(tuba.table[0], 0);
    assert_eq!(tuba.table[17], 0);
    assert_eq!(tuba.table[18], 1);
    assert_eq!(tuba.table[83], 1);
}

#[test]
fn the_adjacency_parse_widens_each_table_to_the_bytes_its_label_alias_reaches() {
    // Emitted bytes: a = [0, 0], b = [1]. Label `a` sits 4 bytes before its
    // data, so notes 4 and 5 read its own bytes and note 6 reads b's.
    // Label `b` sits 2 bytes before its data at byte 2, so notes 0..3 read
    // a's two bytes and then its own.
    let text = "keysplit a, 4\n\tsplit 0, 6\nkeysplit b, 2\n\tsplit 1, 3\n";
    let tables = parse_keysplit_tables_with_adjacency(text).unwrap();
    assert_eq!(tables["a"].starting_note, 4);
    assert_eq!(tables["a"].table, vec![0, 0, 1]);
    assert_eq!(tables["b"].starting_note, 0);
    assert_eq!(tables["b"].table, vec![0, 0, 1]);
    let declared = parse_keysplit_tables(text).unwrap();
    assert_eq!(declared["a"].table, vec![0, 0]);
    assert_eq!(declared["b"].starting_note, 2);
}

#[test]
fn the_adjacency_parse_never_invents_bytes_before_the_first_or_after_the_last_block() {
    let tables = parse_keysplit_tables_with_adjacency(KEYSPLIT_SAMPLE).unwrap();
    let piano = &tables["piano"];
    // No block precedes piano, so it stays at its declared first note, and
    // its alias runs on through tuba's emitted bytes to note 127.
    assert_eq!(piano.starting_note, 36);
    assert_eq!(piano.table.len(), 128 - 36);
    assert_eq!(
        piano.table[..72],
        parse_keysplit_tables(KEYSPLIT_SAMPLE).unwrap()["piano"].table
    );
    let tuba = &tables["tuba"];
    // Tuba's label is 24 bytes before its data at byte 72: its first 24 notes
    // read piano's final 24 bytes, and the file ends with its own last byte.
    assert_eq!(tuba.starting_note, 0);
    assert_eq!(tuba.table.len(), 24 + 84);
    assert_eq!(tuba.table[..7], vec![2; 7]);
    assert_eq!(tuba.table[7..24], vec![3; 17]);
    assert_eq!(tuba.table[107], 1);
}

#[test]
fn the_adjacency_parse_clips_a_widened_table_to_note_127() {
    let text = "keysplit big, 0\n\tsplit 0, 120\nkeysplit tail, 0\n\tsplit 1, 10\n";
    let big = &parse_keysplit_tables_with_adjacency(text).unwrap()["big"];
    assert_eq!(big.starting_note, 0);
    assert_eq!(big.table.len(), 128);
    assert_eq!(big.table[119], 0);
    assert_eq!(big.table[120], 1);
}

#[test]
fn a_keysplit_block_with_no_starting_note_defaults_to_zero() {
    let text = "keysplit demo\n\tsplit 0, 5\n";
    let tables = parse_keysplit_tables(text).unwrap();
    let demo = &tables["demo"];
    assert_eq!(demo.starting_note, 0);
    assert_eq!(demo.table, vec![0, 0, 0, 0, 0]);
}

#[test]
fn a_split_before_any_keysplit_declaration_is_rejected() {
    let text = "\tsplit 0, 5\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::SplitBeforeKeySplit)
    );
}

#[test]
fn a_split_earlier_than_the_running_cursor_is_rejected() {
    let text = "keysplit demo, 36\n\tsplit 0, 40\n\tsplit 1, 38\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::SplitOutOfOrder {
            table: "demo".to_owned(),
        })
    );
}

#[test]
fn a_duplicate_keysplit_label_is_rejected() {
    let text = "keysplit demo, 0\n\tsplit 0, 1\nkeysplit demo, 0\n\tsplit 0, 1\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::DuplicateKeySplitTable {
            label: "demo".to_owned(),
        })
    );
}

#[test]
fn a_keysplit_header_missing_its_label_is_rejected() {
    let text = "keysplit\n\tsplit 0, 1\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::MissingKeySplitLabel)
    );
}

#[test]
fn a_non_numeric_keysplit_starting_note_is_rejected() {
    let text = "keysplit demo, not_a_number\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::InvalidKeySplitStartingNote)
    );
}

#[test]
fn a_keysplit_header_with_a_surplus_operand_is_rejected() {
    let text = "keysplit demo, 36, surplus\n\tsplit 0, 40\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::MissingKeySplitLabel)
    );
}

#[test]
fn non_numeric_split_operands_are_rejected() {
    let text = "keysplit demo, 0\n\tsplit not_a_slot, 4\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::InvalidSplitOperands {
            table: "demo".to_owned(),
        })
    );
}

#[test]
fn a_split_with_a_surplus_operand_is_rejected() {
    let text = "keysplit demo, 0\n\tsplit 0, 4, surplus\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::InvalidSplitOperands {
            table: "demo".to_owned(),
        })
    );
}

#[test]
fn an_unrecognized_keysplit_macro_is_rejected() {
    let text = "keysplit demo, 0\n\tsplit 0, 4\n\tsplit_all 1\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::UnknownKeySplitMacro {
            macro_name: "split_all".to_owned(),
        })
    );
}

#[test]
fn a_keysplit_table_longer_than_128_entries_is_rejected() {
    let text = "keysplit demo, 0\n\tsplit 0, 200\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::KeySplitTableTooLong {
            label: "demo".to_owned(),
            expanded_len: 200,
        })
    );
}

#[test]
fn a_keysplit_table_whose_notes_run_past_127_is_rejected() {
    let text = "keysplit demo, 127\n\tsplit 0, 129\n";
    assert_eq!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::KeySplitTableNoteOutOfRange {
            label: "demo".to_owned(),
            starting_note: 127,
            expanded_len: 2,
        })
    );
}

#[test]
fn a_keysplit_table_ending_at_note_127_is_accepted() {
    let text = "keysplit demo, 127\n\tsplit 0, 128\n";
    assert_eq!(
        parse_keysplit_tables(text).map(|tables| tables["demo"].clone()),
        Ok(RawKeySplitTable {
            starting_note: 127,
            table: vec![0],
        })
    );
}

#[test]
fn an_out_of_range_keysplit_table_is_rejected_when_another_block_follows() {
    let text = "keysplit demo, 127\n\tsplit 0, 129\nkeysplit next, 0\n\tsplit 0, 4\n";
    assert!(matches!(
        parse_keysplit_tables(text),
        Err(VoiceGroupError::KeySplitTableNoteOutOfRange { .. })
    ));
}

#[test]
fn an_empty_keysplit_table_is_accepted_at_any_starting_note() {
    let text = "keysplit demo, 255\n";
    assert_eq!(
        parse_keysplit_tables(text).map(|tables| tables["demo"].clone()),
        Ok(RawKeySplitTable {
            starting_note: 255,
            table: Vec::new(),
        })
    );
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn every_real_keysplit_table_stays_within_the_note_range() {
    assert!(
        super::super::super::upstream_present(),
        "run ./init.sh first"
    );
    let path = super::super::super::repo_root().join("pokeemerald/sound/keysplit_tables.inc");
    let text = std::fs::read_to_string(path).unwrap();
    let tables = parse_keysplit_tables(&text).expect("every real keysplit table should parse");
    assert!(!tables.is_empty());
}

#[test]
fn parse_link_order_marks_foreign_includes_as_barriers_in_file_order() {
    let text = "\
@ drumsets
.include \"sound/voicegroups/title.inc\"
.include \"sound/voicegroups/intro.inc\"
.include \"sound/cry_tables.inc\"
.include \"sound/voicegroups/drumsets/rs.inc\" @ trailing comment
";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::VoiceGroup("title.inc".to_owned()),
            LinkOrderItem::VoiceGroup("intro.inc".to_owned()),
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("drumsets/rs.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_does_not_treat_groups_separated_by_emitted_bytes_as_adjacent() {
    for directive in [
        ".byte 0",
        ".space 12",
        "\t.2byte 0x1234",
        ".word 0",
        ".incbin \"sound/blob.bin\"",
    ] {
        let text = format!(
            ".include \"sound/voicegroups/title.inc\"\n{directive}\n.include \"sound/voicegroups/intro.inc\"\n"
        );
        assert_eq!(
            parse_link_order(&text),
            vec![
                LinkOrderItem::VoiceGroup("title.inc".to_owned()),
                LinkOrderItem::Foreign,
                LinkOrderItem::VoiceGroup("intro.inc".to_owned()),
            ],
            "`{directive}` emits bytes between the groups, so they must not be adjacent"
        );
    }
}

#[test]
fn parse_link_order_treats_a_malformed_include_as_a_barrier() {
    let text = "\
.include \"sound/voicegroups/title.inc\"
.include sound/voicegroups/middle.inc
.include \"sound/voicegroups/intro.inc\"
";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::VoiceGroup("title.inc".to_owned()),
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("intro.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_keeps_an_include_whose_line_has_a_trailing_statement() {
    let text = "\
.include \"sound/voicegroups/a.inc\"
.include \"sound/voicegroups/b.inc\"; .byte 0
";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::VoiceGroup("a.inc".to_owned()),
            LinkOrderItem::VoiceGroup("b.inc".to_owned()),
            LinkOrderItem::Foreign,
        ]
    );
}

#[test]
fn parse_link_order_keeps_an_include_whose_line_has_a_leading_statement() {
    let text = "\
.include \"sound/voicegroups/a.inc\"
.byte 0; .include \"sound/voicegroups/b.inc\"
";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::VoiceGroup("a.inc".to_owned()),
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("b.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_treats_a_foreign_include_with_a_trailing_statement_as_two_barriers() {
    let text = ".include \"sound/cry_tables.inc\"; .byte 0\n";
    assert_eq!(
        parse_link_order(text),
        vec![LinkOrderItem::Foreign, LinkOrderItem::Foreign]
    );
}

#[test]
fn parse_link_order_does_not_split_a_quoted_path_at_a_delimiter() {
    let text = ".include \"sound/voicegroups/a;b@c.inc\" @ trailing\n";
    assert_eq!(
        parse_link_order(text),
        vec![LinkOrderItem::VoiceGroup("a;b@c.inc".to_owned())]
    );
}

#[test]
fn parse_link_order_respects_an_escaped_quote_before_a_delimiter() {
    let text = ".ascii \"x\\\"y\"; .include \"sound/voicegroups/b.inc\"\n";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("b.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_closes_a_string_after_an_escaped_backslash() {
    // `"x\\"` ends at its final quote: the backslash pair is one escape, so the
    // `;` and `@` after it are real delimiters.
    let text = ".ascii \"x\\\\\"; .include \"sound/voicegroups/b.inc\" @ \"c\n";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("b.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_keeps_a_delimiter_inside_a_string_after_an_escaped_quote() {
    // The `;` sits inside the string, so the whole line is one statement.
    let text = ".ascii \"x\\\";y\"\n.include \"sound/voicegroups/b.inc\"\n";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::Foreign,
            LinkOrderItem::VoiceGroup("b.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_ignores_blank_lines_and_comments_between_groups() {
    let text = "\
.include \"sound/voicegroups/title.inc\"

   \t
@ a comment emits nothing
  @ an indented comment emits nothing
.include \"sound/voicegroups/intro.inc\"
";
    assert_eq!(
        parse_link_order(text),
        vec![
            LinkOrderItem::VoiceGroup("title.inc".to_owned()),
            LinkOrderItem::VoiceGroup("intro.inc".to_owned()),
        ]
    );
}

#[test]
fn parse_link_order_on_empty_text_is_empty() {
    assert_eq!(parse_link_order(""), Vec::<LinkOrderItem>::new());
}

#[test]
fn a_split_selecting_a_child_slot_past_the_last_voice_slot_is_rejected() {
    for slot in ["128", "255"] {
        let text = format!("keysplit demo, 0\n\tsplit {slot}, 1\n");
        assert_eq!(
            parse_keysplit_tables(&text).map(|tables| tables["demo"].table.clone()),
            Err(VoiceGroupError::SplitChildSlotOutOfRange {
                table: "demo".to_owned(),
                slot: slot.parse().unwrap(),
            })
        );
    }
}

#[test]
fn a_split_selecting_the_last_voice_slot_is_accepted() {
    let text = "keysplit demo, 0\n\tsplit 127, 1\n";
    assert_eq!(
        parse_keysplit_tables(text).map(|tables| tables["demo"].table.clone()),
        Ok(vec![127])
    );
}

#[test]
fn the_adjacency_parse_widens_an_empty_declaration_whose_alias_reaches_emitted_bytes() {
    // `a` declares no bytes, so its label aliases 4 bytes before b's data,
    // exactly as b's does: note 4 reads the emitted byte 1 for both.
    let text = "keysplit a, 4\nkeysplit b, 4\n\tsplit 1, 5\n";
    let tables = parse_keysplit_tables_with_adjacency(text).unwrap();
    assert_eq!(tables["b"].starting_note, 4);
    assert_eq!(tables["b"].table, vec![1]);
    assert_eq!(tables["a"].starting_note, 4);
    assert_eq!(tables["a"].table, vec![1]);
}
