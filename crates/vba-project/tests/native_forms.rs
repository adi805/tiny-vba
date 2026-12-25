#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
#[path = "support/native_forms.rs"]
mod fixture;
mod support;
use vba_project::{
    Limits, ModuleKind,
    forms::{self, Format, Kind, Resource},
};
fn decode(bytes: &[u8]) -> Result<forms::NativeForm, vba_diagnostics::Diagnostic> {
    forms::decode_export(
        "NativeForm.frm",
        &fixture::export(),
        1252,
        &[Resource {
            name: "NativeForm.frx".into(),
            bytes: bytes.into(),
        }],
        &Limits::default(),
    )
}
#[test]
fn native_fonts_keep_fractional_sizes_effects_defaults_and_original_resources() {
    let default = decode(&fixture::companion()).unwrap();
    assert_eq!(default.design.font, None);
    assert_eq!(
        default.design.controls[1].font,
        Some(forms::Font::default())
    );
    let bytes = fixture::font_companion();
    let f = decode(&bytes).unwrap();
    let root = f.design.font.as_ref().unwrap();
    assert_eq!(
        (
            &*root.name,
            root.size,
            root.charset,
            root.weight,
            root.effects
        ),
        ("Authored face!", 112500, 128, 700, 14)
    );
    let leaf = f.design.controls[1].font.as_ref().unwrap();
    assert_eq!(
        (
            &*leaf.name,
            leaf.size,
            leaf.charset,
            leaf.weight,
            leaf.effects
        ),
        ("Authored face!", 112500, 128, 700, 15)
    );
    assert_eq!((leaf.pitch_family, leaf.paragraph_align), (0x22, 2));
    assert!(
        f.resources
            .iter()
            .any(|r| r.name == "NativeForm.frx" && r.bytes == bytes)
    );
}
#[test]
fn frame_font_blocks_are_bounded_reconciled_and_never_execute_source() {
    let fields = " BeginProperty Font {0BE35203-8F91-11CE-9DE3-00AA004BB851}\r\n Name = \"Authored face!\"\r\n Size = 11.25\r\n Charset = 128\r\n Weight = 700\r\n Italic = -1\r\n Underline = -1\r\n Strikethrough = -1\r\n EndProperty\r\n";
    let export = String::from_utf8(fixture::export()).unwrap().replacen(
        " StartUpPosition",
        &format!("{fields} StartUpPosition"),
        1,
    );
    let bytes = fixture::font_companion();
    let f = forms::decode_export(
        "NativeForm.frm",
        export.as_bytes(),
        1252,
        &[Resource {
            name: "NativeForm.frx".into(),
            bytes: bytes.clone(),
        }],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(f.source, fixture::SOURCE);
    assert_eq!(f.design.font.as_ref().unwrap().size, 112500);
    assert!(
        forms::decode_export(
            "NativeForm.frm",
            export.replace("Size = 11.25", "Size = 12.25").as_bytes(),
            1252,
            &[Resource {
                name: "NativeForm.frx".into(),
                bytes
            }],
            &Limits::default()
        )
        .is_err()
    );
}
#[test]
fn malformed_stdfont_flags_sizes_names_and_weights_refuse_before_attachment() {
    use std::io::{Cursor, Read, Write};
    let guid = [
        0x03, 0x52, 0xe3, 0x0b, 0x91, 0x8f, 0xce, 0x11, 0x9d, 0xe3, 0, 0xaa, 0, 0x4b, 0xb8, 0x51,
    ];
    for (offset, replacement) in [
        (3, vec![1]),
        (6, 0u32.to_le_bytes().to_vec()),
        (6, 655350001u32.to_le_bytes().to_vec()),
        (10, vec![32]),
        (11, vec![128]),
        (4, 1001u16.to_le_bytes().to_vec()),
    ] {
        let original = fixture::font_companion();
        let mut file = cfb::CompoundFile::open(Cursor::new(original[4..].to_vec())).unwrap();
        let mut f = Vec::new();
        file.open_stream("/f").unwrap().read_to_end(&mut f).unwrap();
        let at = f.windows(16).position(|w| w == guid).unwrap() + 16 + offset;
        f[at..at + replacement.len()].copy_from_slice(&replacement);
        file.create_stream("/f").unwrap().write_all(&f).unwrap();
        let bytes = file.into_inner().into_inner();
        let mut output = (bytes.len() as u32).to_le_bytes().to_vec();
        output.extend(bytes);
        assert_eq!(decode(&output).unwrap_err().code, "VBA_PROJECT_CORRUPT");
    }
}
#[test]
fn native_export_decodes_three_controls_and_keeps_exact_source_and_resources() {
    let bytes = fixture::companion();
    let f = decode(&bytes).unwrap();
    assert_eq!(f.format, Format::Export);
    assert_eq!(f.source, fixture::SOURCE);
    assert_eq!((f.design.width, f.design.height), (10583, 7056));
    assert_eq!(
        f.design
            .controls
            .iter()
            .map(|c| (&*c.name, c.id, c.kind))
            .collect::<Vec<_>>(),
        vec![
            ("Heading", 11, Kind::Label),
            ("Entry", 12, Kind::TextBox),
            ("Apply", 13, Kind::CommandButton)
        ]
    );
    assert_eq!(f.design.controls[1].text, "initial");
    assert_eq!(f.design.controls[0].caption, "Authored label");
    assert_eq!(f.resources[1].bytes, bytes);
    assert!(!f.diagnostics.is_empty());
    // A raw CFB at the exact referenced offset is separately accepted.
    assert_eq!(decode(&bytes[4..]).unwrap().design, f.design);
}
#[test]
fn native_colour_packets_keep_signed_ole_bits_defaults_and_original_resources() {
    let default = decode(&fixture::companion()).unwrap();
    assert_eq!(default.design.colors.back, 0x8000000fu32 as i32);
    assert_eq!(default.design.controls[1].colors.back, 0x80000005u32 as i32);
    assert_eq!(default.design.controls[1].colors.fore, 0x80000008u32 as i32);
    for (back, fore) in [
        (197121, 394500),
        (i32::MIN, 0x01000009),
        (0x02030201, 0x80000012u32 as i32),
    ] {
        let bytes = fixture::color_companion(back, fore);
        let form = decode(&bytes).unwrap();
        assert_eq!(form.design.colors, forms::Colors { back, fore });
        assert!(
            form.design
                .controls
                .iter()
                .all(|c| c.colors == forms::Colors { back, fore })
        );
        assert_eq!(form.resources[1].bytes, bytes);
    }
    for value in [-1, 0x03000000, 0x01010000, 0x80000019u32 as i32] {
        assert!(decode(&fixture::color_companion(value, 0)).is_err());
    }
}
#[test]
fn frame_colours_reconcile_with_binary_properties_and_stay_inert() {
    let frame = fixture::frame(false).replace(
        " Caption",
        " BackColor = &H00030201&\r\n ForeColor = -2147483630\r\n Caption",
    );
    let form = forms::decode_export(
        "NativeForm.frm",
        format!("{frame}{}", fixture::SOURCE).as_bytes(),
        1252,
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(form.design.colors.back, 197121);
    let export = String::from_utf8(fixture::export())
        .unwrap()
        .replace(" Caption", " BackColor = 123\r\n Caption");
    assert!(
        forms::decode_export(
            "NativeForm.frm",
            export.as_bytes(),
            1252,
            &[Resource {
                name: "NativeForm.frx".into(),
                bytes: fixture::color_companion(456, 0)
            }],
            &Limits::default()
        )
        .is_err()
    );
}
pub fn embedded() -> Vec<u8> {
    let mut spec = support::Spec::new("NativeForm", "DesignerStorage", "BaseClass");
    spec.source = fixture::SOURCE.as_bytes().to_vec();
    let mut f = support::Fixture::new(1252, &[spec]);
    f.streams.push((
        "/DesignerStorage/\u{3}VBFrame".into(),
        fixture::frame(false).into_bytes(),
    ));
    for (name, bytes) in fixture::streams() {
        f.streams.push((format!("/DesignerStorage/{name}"), bytes));
    }
    f.bytes()
}
#[test]
fn embedded_designer_has_directory_identity_and_the_same_design_as_export() {
    let p = vba_project::decode(&embedded(), &Limits::default()).unwrap();
    let m = &p.modules[0];
    assert_eq!(m.kind, ModuleKind::UserForm);
    assert_eq!(m.stream_name, "DesignerStorage");
    assert_eq!(m.source, fixture::SOURCE);
    assert_eq!(
        m.source_file(vba_diagnostics::SourceId(72)).unwrap().name(),
        "NativeForm.frm"
    );
    let form = m.form.as_ref().unwrap();
    assert_eq!(form.format, Format::Embedded);
    assert_eq!(form.design, decode(&fixture::companion()).unwrap().design);
    assert!(
        form.resources
            .iter()
            .any(|r| r.name == "/DesignerStorage/f")
    );
}
#[test]
fn missing_truncated_external_ambiguous_and_oversized_resources_refuse() {
    let limits = Limits::default();
    assert!(
        forms::decode_export("NativeForm.frm", &fixture::export(), 1252, &[], &limits).is_err()
    );
    for bad in [
        vec![],
        vec![0; 8],
        fixture::companion().into_iter().take(55).collect(),
        vec![0; forms::MAX_RESOURCE_BYTES + 1],
    ] {
        assert!(decode(&bad).is_err());
    }
    let source = String::from_utf8(fixture::export()).unwrap();
    for value in [
        "../NativeForm.frx",
        "C:\\NativeForm.frx",
        "a/NativeForm.frx",
    ] {
        let input = source.replace("NativeForm.frx", value);
        assert!(forms::companion_name(input.as_bytes(), 1252, &limits).is_err());
    }
    for input in [
        source.replace(":0000", ":FFFFFFFF"),
        source.replace(
            "ClientWidth = 6000",
            "ClientWidth = 6000\r\n ClientWidth = 1",
        ),
        source.replace("ClientWidth = 6000", "UnknownProperty = 1"),
        source.replace("VB_Name = \"NativeForm\"", "VB_Name = \"Other\""),
    ] {
        assert!(
            forms::decode_export(
                "NativeForm.frm",
                input.as_bytes(),
                1252,
                &[Resource {
                    name: "NativeForm.frx".into(),
                    bytes: fixture::companion()
                }],
                &limits
            )
            .is_err()
        );
    }
}

#[test]
fn native_boolean_controls_decode_persisted_states_and_group_names() {
    let form = decode(&fixture::boolean_companion()).unwrap();
    assert_eq!(form.design.controls.len(), 7);
    assert_eq!(form.design.controls[3].kind, Kind::CheckBox);
    assert_eq!(form.design.controls[4].kind, Kind::OptionButton);
    assert_eq!(form.design.controls[5].group_name, "choices");
    assert_eq!(form.design.controls[6].kind, Kind::ToggleButton);
    assert_eq!(form.design.controls[3].text, "0");
    assert_eq!(form.source, fixture::SOURCE);
}

#[test]
fn native_text_behavior_packet_decodes_exact_flags_password_and_preserves_original() {
    let flags =
        (0x2c80081b | (1 << 31) | (1 << 20) | (1 << 21) | (1 << 22) | (1 << 14)) & !(1 << 23);
    let bytes = fixture::text_companion(flags, 42);
    let form = decode(&bytes).unwrap();
    let text = &form.design.controls[1];
    assert!(text.text_behavior.multi_line);
    assert!(!text.text_behavior.word_wrap);
    assert!(text.text_behavior.enter_key);
    assert!(text.text_behavior.tab_key);
    assert!(text.text_behavior.recall_selection);
    assert!(!text.text_behavior.auto_word_select);
    assert_eq!(text.text_behavior.password_char, 42);
    assert_eq!(text.text, "initial");
    assert_eq!(form.resources[1].bytes, bytes);
    assert!(decode(&fixture::text_companion(flags | (1 << 24), 42)).is_err());
    let word = decode(&fixture::text_companion(flags & !(1 << 27), 42)).unwrap();
    assert!(word.design.controls[1].text_behavior.auto_word_select);
}
#[test]
fn native_combo_word_selection_preserves_the_inverse_bit_and_resources() {
    for (flags, expected) in [(0x2c80481b, false), (0x2480481b, true)] {
        let bytes = fixture::combo_companion_flags(3, 2, flags);
        let form = decode(&bytes).unwrap();
        assert_eq!(
            form.design.controls[3].text_behavior.auto_word_select,
            expected
        );
        assert_eq!(form.resources[1].bytes, bytes);
    }
}

#[test]
fn native_spin_and_scroll_packets_keep_ranges_identity_and_no_font_tail() {
    let bytes = fixture::numeric_companion();
    let f = decode(&bytes).unwrap();
    assert_eq!(f.design.controls[3].kind, Kind::SpinButton);
    let spin = f.design.controls[3].numeric.as_ref().unwrap();
    assert_eq!(
        (spin.minimum, spin.maximum, spin.value, spin.small_change),
        (0, 10, 4, 2)
    );
    let scroll = f.design.controls[4].numeric.as_ref().unwrap();
    assert_eq!(
        (
            scroll.minimum,
            scroll.maximum,
            scroll.value,
            scroll.large_change
        ),
        (10, -10, 0, 5)
    );
    assert_eq!(f.resources[1].bytes, bytes);
}

#[test]
fn native_numeric_position_outside_range_refuses_the_whole_resource() {
    use std::io::{Cursor, Read, Write};
    let original = fixture::numeric_companion();
    let mut file = cfb::CompoundFile::open(Cursor::new(original[4..].to_vec())).unwrap();
    let mut objects = Vec::new();
    file.open_stream("/o")
        .unwrap()
        .read_to_end(&mut objects)
        .unwrap();
    let spin = fixture::controls().concat().len();
    objects[spin + 16..spin + 20].copy_from_slice(&11u32.to_le_bytes());
    file.create_stream("/o")
        .unwrap()
        .write_all(&objects)
        .unwrap();
    let bytes = file.into_inner().into_inner();
    let mut resource = (bytes.len() as u32).to_le_bytes().to_vec();
    resource.extend(bytes);
    assert!(decode(&resource).is_err());
    assert!(decode(&original).is_ok());
}

#[test]
fn unbound_native_listbox_uses_cached_identity_and_inert_column_metadata() {
    let bytes = fixture::list_companion();
    let form = decode(&bytes).unwrap();
    let list = &form.design.controls[3];
    assert_eq!(list.kind, forms::Kind::ListBox);
    assert_eq!(list.name, "List1");
    assert_eq!(
        list.list,
        Some(forms::ListBehavior {
            multi_select: 0,
            column_count: 2,
            bound_column: 2,
            text_column: 1
        })
    );
    assert!(list.text.is_empty());
    assert!(
        form.resources
            .iter()
            .any(|r| r.name == "NativeForm.frx" && r.bytes == bytes)
    );
}

#[test]
fn native_listbox_match_entry_and_scroll_bars_decode_without_activation() {
    let bytes = fixture::list_match_entry_companion();
    let form = decode(&bytes).unwrap();
    let list = &form.design.controls[3];
    assert_eq!(list.kind, forms::Kind::ListBox);
    assert_eq!(list.name, "List1");
    // The corpus mask 0x80010160 sets no column bits, so ListBehavior
    // carries the reader defaults: bound 1, text -1, columns 1.
    assert_eq!(
        list.list,
        Some(forms::ListBehavior {
            multi_select: 0,
            column_count: 1,
            bound_column: 1,
            text_column: -1
        })
    );
    assert!(list.text.is_empty());
    assert!(form.resources.iter().any(|r| r.bytes == bytes));
}

#[test]
fn listbox_multiple_selection_is_inert_and_external_list_resources_refuse_atomically() {
    use std::io::{Cursor, Write};
    let companion = fixture::list_companion();
    for mode in 0..=2 {
        let bytes = fixture::list_selection_companion(mode);
        let decoded = decode(&bytes).unwrap();
        assert_eq!(
            decoded.design.controls[3]
                .list
                .as_ref()
                .unwrap()
                .multi_select,
            mode
        );
        assert!(decoded.resources.iter().any(|r| r.bytes == bytes));
    }
    assert!(decode(&fixture::list_selection_companion(3)).is_err());
    let mut extra = cfb::CompoundFile::open(Cursor::new(companion[4..].to_vec())).unwrap();
    extra
        .create_stream("/ExternalList")
        .unwrap()
        .write_all(b"refused")
        .unwrap();
    let bytes = extra.into_inner().into_inner();
    let mut changed = (bytes.len() as u32).to_le_bytes().to_vec();
    changed.extend(bytes);
    assert!(decode(&changed).is_err());
}

#[test]
fn native_combo_styles_matching_and_columns_are_decoded_without_activation() {
    for (display, style) in [(3, 0), (7, 2)] {
        let bytes = fixture::combo_companion(display, 2);
        let form = decode(&bytes).unwrap();
        let c = &form.design.controls[3];
        assert_eq!(c.kind, forms::Kind::ComboBox);
        assert_eq!(
            c.combo,
            Some(forms::ComboBehavior {
                style,
                match_entry: 2,
                match_required: false,
                list_rows: 5
            })
        );
        assert_eq!(c.list.as_ref().unwrap().bound_column, 2);
        assert!(
            form.resources
                .iter()
                .any(|r| r.name == "NativeForm.frx" && r.bytes == bytes)
        );
    }
    assert!(decode(&fixture::combo_companion(5, 2)).is_err());
    assert!(decode(&fixture::combo_companion(3, 9)).is_err());
}

#[test]
fn editable_combo_persists_show_drop_button_when_like_real_excel() {
    // Real Excel writes an editable ComboBox with MorphDataPropMask bit 18
    // (fShowDropButtonWhen) set; the decoder must accept and consume it.
    let bytes = fixture::combo_show_drop_button_when(2);
    let form = decode(&bytes).unwrap();
    let c = &form.design.controls[3];
    assert_eq!(c.kind, forms::Kind::ComboBox);
    let combo = c.combo.as_ref().unwrap();
    assert_eq!(combo.match_entry, 1);
    assert_eq!(combo.style, 0);
    assert_eq!(combo.list_rows, 8);
    assert!(decode(&fixture::combo_show_drop_button_when(9)).is_err());
}

#[test]
fn native_site_and_frame_metadata_decode_without_changing_original_resources() {
    let resource = fixture::metadata_companion();
    let export = String::from_utf8(fixture::export()).unwrap().replace(
        " ClientHeight",
        " Tag = \"form-tag\"\r\n HelpContextID = 42\r\n ClientHeight",
    );
    let native = forms::decode_export(
        "NativeForm.frm",
        export.as_bytes(),
        1252,
        &[Resource {
            name: "NativeForm.frx".into(),
            bytes: resource.clone(),
        }],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(native.design.tag, "form-tag");
    assert_eq!(native.design.help_context_id, 42);
    for control in &native.design.controls {
        assert_eq!(control.tag, format!("tag-{}", control.id));
        assert_eq!(control.control_tip_text, format!("tip-{}", control.id));
        assert_eq!(control.help_context_id, 100 + control.id as i32);
    }
    assert_eq!(native.resources[1].bytes, resource);
    let bad = export.replace("HelpContextID = 42", "HelpContextID = -1");
    assert!(
        forms::decode_export(
            "NativeForm.frm",
            bad.as_bytes(),
            1252,
            &[Resource {
                name: "NativeForm.frx".into(),
                bytes: fixture::metadata_companion()
            }],
            &Limits::default()
        )
        .is_err()
    );
}

#[test]
fn native_frames_decode_nested_parent_identity_and_keep_original_storages() {
    let bytes = fixture::frame_companion(2);
    let f = decode(&bytes).unwrap();
    assert_eq!(
        f.design
            .controls
            .iter()
            .map(|c| (&*c.name, c.parent, c.kind))
            .collect::<Vec<_>>(),
        vec![
            ("Heading", None, Kind::Label),
            ("Apply", None, Kind::CommandButton),
            ("Frame1", None, Kind::Frame),
            ("Frame2", Some(20), Kind::Frame),
            ("Entry", Some(21), Kind::TextBox)
        ]
    );
    assert_eq!(f.design.controls[2].caption, "Frame1");
    assert_eq!(f.design.controls[4].text, "initial");
    assert_eq!(f.resources[1].bytes, bytes);
    assert!(decode(&fixture::frame_companion(9)).is_err());
}
#[test]
fn native_frame_storage_claims_flags_and_missing_resources_refuse_atomically() {
    use std::io::{Cursor, Read, Write};
    for fault in 0..3 {
        let bytes = fixture::frame_companion(2);
        let mut file = cfb::CompoundFile::open(Cursor::new(bytes[4..].to_vec())).unwrap();
        match fault {
            0 => {
                file.remove_stream("/i20/o").unwrap();
            }
            1 => {
                file.create_storage("/i99").unwrap();
                file.create_stream("/i99/f")
                    .unwrap()
                    .write_all(&[0; 4])
                    .unwrap();
            }
            _ => {
                let mut raw = Vec::new();
                file.open_stream("/f")
                    .unwrap()
                    .read_to_end(&mut raw)
                    .unwrap();
                let name = raw.windows(6).position(|w| w == b"Frame1").unwrap();
                // A container site must be fPromoteControls (0x40000); Office
                // writes 0x40003 and 0x40023, so drop that bit instead.
                raw[name - 12..name - 8].copy_from_slice(&0x2003u32.to_le_bytes());
                file.create_stream("/f").unwrap().write_all(&raw).unwrap();
            }
        }
        let data = file.into_inner().into_inner();
        let mut out = (data.len() as u32).to_le_bytes().to_vec();
        out.extend(data);
        assert!(decode(&out).is_err());
    }
}

#[test]
fn native_tabstrip_decodes_distinct_tab_identity_unicode_arrays_and_flags() {
    let bytes = fixture::tab_companion(1);
    let form = decode(&bytes).unwrap();
    let strip = form
        .design
        .controls
        .iter()
        .find(|c| c.kind == Kind::TabStrip)
        .unwrap();
    assert_eq!(strip.parent, None);
    let tabs = strip.tabs.as_ref().unwrap();
    assert_eq!(tabs.selected, 1);
    assert_eq!(tabs.tabs.len(), 3);
    assert_eq!(tabs.tabs[1].caption, "Second😀");
    assert_eq!(tabs.tabs[1].name, "SecondTab");
    assert_eq!(tabs.tabs[1].tag, "two");
    assert!(!tabs.tabs[2].enabled);
    assert!(tabs.tabs[2].visible);
    assert_eq!(form.resources[1].bytes, bytes);
    assert!(decode(&fixture::tab_companion(3)).is_err());
    assert!(decode(&fixture::tab_companion(-2)).is_err());
    assert_eq!(
        decode(&fixture::tab_companion(-1)).unwrap().design.controls[3]
            .tabs
            .as_ref()
            .unwrap()
            .selected,
        -1
    );
}

#[test]
fn native_multipage_joins_internal_tabs_pages_and_original_resources() {
    let bytes = fixture::multipage_companion(1);
    let form = decode(&bytes).unwrap();
    let multi = &form.design.controls[3];
    assert_eq!(multi.kind, Kind::MultiPage);
    assert_eq!(multi.tabs.as_ref().unwrap().selected, 1);
    assert_eq!(form.design.controls.len(), 10);
    assert_eq!(form.design.controls[4].name, "FirstTab");
    assert_eq!(form.design.controls[4].parent, Some(20));
    assert_eq!(form.design.controls[5].parent, Some(31));
    assert_eq!(form.design.controls[6].caption, "Second😀");
    assert!(!form.design.controls[8].enabled);
    assert!(
        !form
            .design
            .controls
            .iter()
            .any(|c| c.name == "InternalTabs")
    );
    assert_eq!(form.resources[1].bytes, bytes);
}

#[test]
fn native_multipage_rejects_inconsistent_x_and_orphan_page_storages() {
    use std::io::{Cursor, Read, Write};
    for fault in 0..5 {
        let bytes = fixture::multipage_companion(0);
        let mut file = cfb::CompoundFile::open(Cursor::new(bytes[4..].to_vec())).unwrap();
        let mut x = Vec::new();
        file.open_stream("/i20/x")
            .unwrap()
            .read_to_end(&mut x)
            .unwrap();
        match fault {
            0 => {
                file.remove_stream("/i20/x").unwrap();
            }
            1 => {
                let n = x.len();
                x[n - 4..].copy_from_slice(&31u32.to_le_bytes());
            }
            2 => {
                let n = x.len();
                x[n - 4..].copy_from_slice(&99u32.to_le_bytes());
            }
            3 => {
                x[40..44].copy_from_slice(&2u32.to_le_bytes());
            }
            _ => {
                x.push(0);
            }
        }
        if fault != 0 {
            file.create_stream("/i20/x").unwrap().write_all(&x).unwrap();
        }
        let data = file.into_inner().into_inner();
        let mut bytes = (data.len() as u32).to_le_bytes().to_vec();
        bytes.extend(data);
        assert!(decode(&bytes).is_err(), "fault {fault}");
    }
}

#[test]
fn native_image_decodes_original_raster_physical_extents_and_empty_picture() {
    let bytes = fixture::image_companion();
    let form = decode(&bytes).unwrap();
    let image = form.design.controls[3].image.as_ref().unwrap();
    assert_eq!(form.design.controls[3].kind, Kind::Image);
    assert_eq!(
        (image.size_mode, image.alignment, image.tiling),
        (3, 2, false)
    );
    let picture = image.picture.as_ref().unwrap();
    assert_eq!(
        (
            picture.width,
            picture.height,
            picture.himetric_width,
            picture.himetric_height,
            picture.picture_type
        ),
        (120, 72, 1200, 720, 1)
    );
    assert_eq!(picture.rgba.len(), 120 * 72 * 4);
    assert!(
        form.design.controls[4]
            .image
            .as_ref()
            .unwrap()
            .picture
            .is_none()
    );
    assert_eq!(form.resources[1].bytes, bytes);
}
#[test]
fn native_image_corruption_oversized_dimensions_and_unsupported_rasters_refuse() {
    for fault in 0..4 {
        let mut bmp = fixture::picture_bitmap();
        match fault {
            0 => {
                bmp.truncate(50);
            }
            1 => {
                bmp[18..22].copy_from_slice(&i32::MAX.to_le_bytes());
            }
            2 => {
                bmp[22..26].copy_from_slice(&i32::MAX.to_le_bytes());
            }
            _ => {
                bmp = b"not a picture".to_vec();
            }
        }
        assert!(decode(&fixture::image_companion_with_picture(&bmp)).is_err());
    }
}

#[test]
fn native_image_raster_codecs_are_bounded_and_preserve_dimensions() {
    use std::io::Cursor;
    let original = image::load_from_memory(&fixture::picture_bitmap()).unwrap();
    for format in [
        image::ImageFormat::Gif,
        image::ImageFormat::Jpeg,
        image::ImageFormat::Ico,
    ] {
        let mut bytes = Cursor::new(Vec::new());
        let raster = if format == image::ImageFormat::Jpeg {
            image::DynamicImage::ImageRgb8(original.to_rgb8())
        } else {
            image::DynamicImage::ImageRgba8(original.to_rgba8())
        };
        raster.write_to(&mut bytes, format).unwrap();
        let bytes = bytes.into_inner();
        let form = decode(&fixture::image_companion_with_picture(&bytes)).unwrap();
        let picture = form.design.controls[3]
            .image
            .as_ref()
            .unwrap()
            .picture
            .as_ref()
            .unwrap();
        assert_eq!((picture.width, picture.height), (120, 72));
        assert_eq!(picture.rgba.len(), 120 * 72 * 4);
        assert_eq!(
            picture.picture_type,
            if format == image::ImageFormat::Ico {
                3
            } else {
                1
            }
        );
    }
    let mut png = Cursor::new(Vec::new());
    original
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    assert!(decode(&fixture::image_companion_with_picture(&png.into_inner())).is_err());
}

#[test]
fn refedit_class_table_is_inert_bounded_and_requires_native_drop_properties() {
    let bytes = fixture::refedit_companion();
    let native = decode(&bytes).unwrap();
    assert_eq!(native.design.controls[1].kind, Kind::RefEdit);
    assert_eq!(native.design.controls[1].text, "initial");
    assert_eq!(native.source, fixture::SOURCE);
    assert_eq!(native.resources[1].bytes, bytes);
    let rewrite = |name: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let mut cfb = cfb::CompoundFile::open(std::io::Cursor::new(bytes[4..].to_vec())).unwrap();
        use std::io::{Read, Write};
        let mut data = Vec::new();
        cfb.open_stream(name)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        change(&mut data);
        cfb.create_stream(name).unwrap().write_all(&data).unwrap();
        let b = cfb.into_inner().into_inner();
        let mut out = (b.len() as u32).to_le_bytes().to_vec();
        out.extend(b);
        out
    };
    let changed = rewrite("/o", &|o| {
        let offset = fixture::controls()[0].len();
        o[offset + 12] = 1;
    });
    assert!(decode(&changed).is_err());
    let changed = rewrite("/f", &|f| {
        let offset = 4 + usize::from(u16::from_le_bytes([f[2], f[3]]));
        // One more than MAX_CONTROLS so the budget guard refuses before decode.
        f[offset..offset + 2].copy_from_slice(&513u16.to_le_bytes());
    });
    assert_eq!(decode(&changed).unwrap_err().code, "VBA_PROJECT_LIMIT");
    let changed = rewrite("/f", &|f| {
        let offset = 4 + usize::from(u16::from_le_bytes([f[2], f[3]]));
        f[offset + 14] ^= 1;
    });
    assert!(decode(&changed).is_err());
}

#[test]
fn native_input_pages_with_over_128_controls_decode_like_real_excel_forms() {
    // The Adi corpus peaks at 174 controls on one MultiPage page and 476
    // across one form; the decode budget must absorb genuine workbooks.
    let f = decode(&fixture::many_controls_companion(174)).unwrap();
    assert_eq!(f.design.controls.len(), 174);
    assert_eq!(f.design.controls[0].name, "Ctl11");
    assert_eq!(f.design.controls[173].name, "Ctl184");
    assert_eq!(f.design.controls[0].kind, Kind::Label);
    // The budget still bounds hostile input: one past the new ceiling fails.
    assert_eq!(
        decode(&fixture::many_controls_companion(513))
            .unwrap_err()
            .code,
        "VBA_PROJECT_LIMIT"
    );
}

#[test]
fn native_binding_site_strings_are_decoded_inertly_with_exact_resources() {
    let bytes = fixture::binding_companion();
    let form = decode(&bytes).unwrap();
    assert_eq!(form.design.controls[1].control_source, "$A$1");
    assert_eq!(form.design.controls[3].control_source, "$D$1");
    assert_eq!(form.design.controls[3].row_source, "$B$1:$C$2");
    assert!(form.design.controls[0].control_source.is_empty());
    assert!(form.resources.iter().any(|r| r.bytes == bytes));
}

#[test]
fn native_accelerator_fields_decode_as_unicode_without_changing_resources() {
    let original = fixture::accelerator_companion();
    let native = decode(&original).unwrap();
    assert_eq!(native.design.controls[0].accelerator, "N");
    assert_eq!(native.design.controls[2].accelerator, "A");
    assert_eq!(native.resources[1].bytes, original);
    assert!(native.design.controls[1].accelerator.is_empty());
}

#[test]
fn native_boolean_accelerator_fields_decode_before_group_name_data() {
    let native = decode(&fixture::boolean_accelerator_companion(true)).unwrap();
    assert_eq!(native.design.controls[3].accelerator, "C");
    assert_eq!(native.design.controls[4].accelerator, "R");
    assert_eq!(native.design.controls[4].group_name, "choices");
    assert_eq!(native.design.controls[6].accelerator, "T");
}
#[test]
fn malformed_native_accelerator_character_is_rejected() {
    use std::io::{Cursor, Read, Write};
    let data = fixture::accelerator_companion();
    let mut file = cfb::CompoundFile::open(Cursor::new(data[4..].to_vec())).unwrap();
    let mut objects = Vec::new();
    file.open_stream("/o")
        .unwrap()
        .read_to_end(&mut objects)
        .unwrap();
    objects[12..14].copy_from_slice(&0xd800u16.to_le_bytes());
    file.create_stream("/o")
        .unwrap()
        .write_all(&objects)
        .unwrap();
    let bytes = file.into_inner().into_inner();
    let mut result = (bytes.len() as u32).to_le_bytes().to_vec();
    result.extend(bytes);
    assert!(decode(&result).is_err());
}
#[test]
fn native_appearance_defaults_and_authored_fields_keep_source_resources_and_exact_colours() {
    let defaults = decode(&fixture::companion()).unwrap();
    assert_eq!(defaults.design.appearance, forms::Appearance::default());
    assert_eq!(defaults.design.controls[0].appearance.special_effect, 0);
    assert_eq!(defaults.design.controls[1].appearance.special_effect, 2);
    let bytes = fixture::appearance_companion();
    let native = decode(&bytes).unwrap();
    assert_eq!(native.design.appearance.border_style, 1);
    assert_eq!(native.design.appearance.border_color, 0x00332211);
    let label = native.design.controls[0].appearance;
    assert_eq!(
        (
            label.border_style,
            label.special_effect,
            label.back_style,
            label.border_color
        ),
        (1, 0, 0, 0x001e140a)
    );
    let text = native.design.controls[1].appearance;
    assert_eq!(
        (
            text.border_style,
            text.special_effect,
            text.back_style,
            text.border_color
        ),
        (1, 0, 0, 0x00665544)
    );
    assert_eq!(native.source, fixture::SOURCE);
    assert!(native.resources.iter().any(|r| r.bytes == bytes));
}
#[test]
fn native_frame_appearance_reconciles_and_refuses_invalid_values_before_attachment() {
    let bytes = fixture::appearance_companion();
    for (property, value, ok) in [
        ("BorderColor", "&H00332211&", true),
        ("BorderStyle", "1", true),
        ("SpecialEffect", "0", true),
        ("BorderColor", "&H00332210&", false),
        ("BorderStyle", "0", false),
        ("SpecialEffect", "7", false),
    ] {
        let source = String::from_utf8(fixture::export()).unwrap().replace(
            " Caption =",
            &format!(" {property} = {value}\r\n Caption ="),
        );
        let result = forms::decode_export(
            "NativeForm.frm",
            source.as_bytes(),
            1252,
            &[Resource {
                name: "NativeForm.frx".into(),
                bytes: bytes.clone(),
            }],
            &Limits::default(),
        );
        assert_eq!(result.is_ok(), ok, "{property} {value}: {result:?}");
    }
    let empty = format!(
        "{}{}",
        fixture::frame(false).replace(" Caption =", " BorderStyle = 9\r\n Caption ="),
        fixture::SOURCE
    );
    assert!(
        forms::decode_export(
            "NativeForm.frm",
            empty.as_bytes(),
            1252,
            &[],
            &Limits::default()
        )
        .is_err()
    );
}

#[test]
fn designer_typeinfover_is_an_integer_property_kept_through_export() {
    // Excel for Mac writes TypeInfoVer in a UserForm's VBFrame designer header.
    let with = |line: &str| {
        String::from_utf8(fixture::export())
            .unwrap()
            .replace(" ClientHeight", &format!(" {line}\r\n ClientHeight"))
    };
    let attach = |export: &str| {
        forms::decode_export(
            "NativeForm.frm",
            export.as_bytes(),
            1252,
            &[Resource {
                name: "NativeForm.frx".into(),
                bytes: fixture::companion(),
            }],
            &Limits::default(),
        )
    };
    let native = attach(&with("TypeInfoVer = 54")).unwrap();
    assert_eq!(native.design, decode(&fixture::companion()).unwrap().design);
    let out =
        forms::encode_export(&native, &native.design, &native.source, &Limits::default()).unwrap();
    let frm = String::from_utf8(out[0].bytes.clone()).unwrap();
    assert!(frm.contains(" TypeInfoVer = 54\r\n"), "{frm}");
    let reopened = forms::decode_export(
        &out[0].name,
        &out[0].bytes,
        1252,
        &out[1..],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(reopened.design, native.design);

    let error = attach(&with("TypeInfoVer = new")).unwrap_err();
    assert_eq!(error.code, "VBA_PROJECT_CORRUPT");
    let error = attach(&with("TypeInfoVer = 1\r\n TypeInfoVer = 2")).unwrap_err();
    assert_eq!(error.code, "VBA_PROJECT_CORRUPT");
    // Other unknown designer properties still refuse.
    let error = attach(&with("TypeInfoRevision = 1")).unwrap_err();
    assert_eq!(error.code, "VBA_PROJECT_UNSUPPORTED");
}

/// The fixture's FormControl with its stored LogicalSize replaced; DisplayedSize
/// stays 10583 x 7056 HIMETRIC.
fn logical_size_companion(width: u32, height: u32) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for (name, mut bytes) in fixture::streams() {
        if name == "f" {
            // Record header, PropMask, caption length, ID, DisplayedSize, LogicalSize.
            assert_eq!(bytes[16..24], fixture::u32s(&[10583, 7056]));
            assert_eq!(bytes[24..32], fixture::u32s(&[10583, 7056]));
            bytes[24..32].copy_from_slice(&fixture::u32s(&[width, height]));
        }
        file.create_stream(format!("/{name}"))
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
    let bytes = file.into_inner().into_inner();
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend(bytes);
    out
}
#[test]
fn zero_logical_size_dimensions_take_the_displayed_size() {
    let expected = decode(&fixture::companion()).unwrap().design;
    assert_eq!(
        decode(&logical_size_companion(10583, 7056)).unwrap().design,
        expected
    );
    // [MS-OFORMS] 2.5.44: a zero LogicalSize width or height is the
    // corresponding DisplayedSize value. Excel for Mac stores (0, 0).
    for (width, height) in [(0, 0), (0, 7056), (10583, 0)] {
        assert_eq!(
            decode(&logical_size_companion(width, height))
                .unwrap()
                .design,
            expected,
            "{width} x {height}"
        );
    }
    // A logical size that differs from the displayed size is a scrollable form.
    for (width, height) in [(20000, 0), (0, 9000), (20000, 9000), (10583, 1)] {
        let error = decode(&logical_size_companion(width, height)).unwrap_err();
        assert_eq!(error.code, "VBA_PROJECT_UNSUPPORTED", "{width} x {height}");
        assert_eq!(error.message, "scrollable logical UserForm size");
    }
}
