use super::*;
use craft_behavior::press::PointerButton;
use eframe::egui::{self, Event, Key, Modifiers};
use egui_kittest::Harness;
use photocraft_doc::LayerContent;
use photocraft_engine::Session;
use photocraft_ui_egui::{PhotocraftApp, Services};
use serde_json::json;
use std::io::Read;

fn app() -> Box<PhotocraftApp> {
    app_with(Services::default())
}

fn app_with(services: Services) -> Box<PhotocraftApp> {
    let mut session = Session::new();
    session
        .execute(
            "file.new",
            json!({"width":64,"height":48,"background":"transparent"}),
        )
        .unwrap();
    PhotocraftApp::new(
        session,
        Services {
            import: Some(Box::new(engine_project::load)),
            export: Some(Box::new(engine_project::save)),
            ..services
        },
    )
}

#[test]
fn public_labels_use_pixelplacer_and_preserve_document_names() {
    use egui_kittest::kittest::Queryable;
    use photocraft_engine::prefs::SavedPrefsExt;
    use photocraft_ui_egui::gpu_status::system_info_json;

    let mut app = app_with(Services {
        app_version: env!("CARGO_PKG_VERSION"),
        ..Default::default()
    });
    let info = system_info_json(&app);
    assert_eq!(
        info["lines"][0],
        concat!("PixelPlacer ", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));

    let mut saved = app.session.saved_prefs();
    saved.prefs.shortcut_set = "PixelPlacer Defaults".into();
    saved
        .prefs
        .shortcut_sets
        .insert("PixelPlacer Defaults".into(), Default::default());
    app.session.set_saved_prefs(saved);
    assert_eq!(
        app.session.prefs().shortcut_set,
        "PixelPlacer Defaults (custom)"
    );
    let sets = app
        .run(
            "edit.keyboardShortcuts",
            json!({"useSet": "PhotoCraft Defaults"}),
        )
        .unwrap();
    assert_eq!(sets["defaultsName"], "PixelPlacer Defaults");
    let doc = &app.session.active().unwrap().doc;
    let error = engine_project::save(doc, "art.xcf", &Default::default()).unwrap_err();
    assert!(error.contains("Save a .pp project"), "{error}");

    app.open_failed("PhotoCraft study.txt", "codec: unrecognized image format");
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1000., 700.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let dialog = h.get_by_role_and_label(egui::accesskit::Role::AlertDialog, "PixelPlacer");
    dialog.get_by_label(
        "Could not open \"PhotoCraft study.txt\" because the file format is unrecognized.",
    );
}

fn pixels(app: &PhotocraftApp) -> Vec<u8> {
    photocraft_compose::flatten(&app.session.active().unwrap().doc)
        .to_rgba8()
        .pixels
}

fn key(h: &mut Harness<'_, Box<PhotocraftApp>>, key: Key, mods: Modifiers) {
    h.event(Event::ModifiersChanged(mods));
    for pressed in [true, false] {
        h.event(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: mods,
        });
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
}

fn drag(h: &mut Harness<'_, Box<PhotocraftApp>>, from: egui::Pos2, to: egui::Pos2) {
    use craft_ui::runtime::windows::{Released, WindowHost};
    let host = WindowHost::of(&h.ctx);
    let viewport = egui::ViewportId::ROOT;
    host.inject_click(
        viewport,
        from,
        PointerButton::Primary,
        1,
        Default::default(),
        true,
    );
    h.run_steps(4);
    for i in 1..=6 {
        host.inject_move(
            viewport,
            from + (to - from) * (i as f32 / 6.),
            Default::default(),
            0.,
        );
        h.run_steps(1);
    }
    host.inject_release(viewport, Some(to), Released::Button(PointerButton::Primary));
    h.run_steps(12);
    host.end_injection();
}

#[test]
fn mac_menu_shortcuts_undo_and_redo_each_edit_once() {
    use craft_ui::runtime::windows::{KeyEquivalent, WindowHost};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let mut app = app();
    let original = pixels(&app);
    app.run("edit.fill", json!({"color":"#223344"})).unwrap();
    let first = pixels(&app);
    app.run("edit.fill", json!({"color":"#8899aa"})).unwrap();
    let second = pixels(&app);
    assert_ne!(original, first);
    assert_ne!(first, second);

    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_os(egui::os::OperatingSystem::Mac)
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let rows = menus::menu_rows(h.state());
    let host = WindowHost::of(&h.ctx);
    let press = |id| {
        let row = rows.iter().find(|r| r.command.id == id).unwrap();
        host.key_equivalent(
            egui::ViewportId::ROOT,
            KeyEquivalent::Press(row.shortcut.unwrap()),
        );
    };

    // AppKit consumes the key-down, so egui-winit supplies no matching key-up.
    for (id, expected) in [
        ("edit.undo", &first),
        ("edit.undo", &original),
        ("edit.redo", &first),
        ("edit.redo", &second),
    ] {
        press(id);
        h.run_steps(3);
        assert!(
            pixels(h.state()) == *expected,
            "{id} must move exactly one history step"
        );
    }
    // Two activations can also be waiting for the same frame.
    press("edit.undo");
    press("edit.undo");
    h.run_steps(3);
    assert!(pixels(h.state()) == original);
    press("edit.undo");
    press("edit.redo");
    h.run_steps(3);
    assert!(pixels(h.state()) == first);

    let ctx = h.ctx.clone();
    menus::invoke(h.state_mut(), &ctx, "layer.new.layer", json!({})).unwrap();
    h.run_steps(4);
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    let old_name = name.value().unwrap();
    name.click();
    h.run_steps(2);
    h.event(Event::Text("ink".into()));
    h.run_steps(3);
    let edited_name = h
        .get_by_role_and_label(Role::TextInput, "Name")
        .value()
        .unwrap();
    assert_ne!(edited_name, old_name);
    for (id, expected) in [("edit.undo", old_name), ("edit.redo", edited_name)] {
        press(id);
        h.run_steps(3);
        assert_eq!(
            h.get_by_role_and_label(Role::TextInput, "Name").value(),
            Some(expected)
        );
        assert!(pixels(h.state()) == first, "{id} belongs to the name field");
    }
}

#[test]
fn canvas_selection_fill_clear_and_history_use_the_live_editor() {
    let mut app = app();
    app.ui.panels.context_task_bar = false;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .with_step_dt(1. / 60.)
        .build_eframe(move |_| app);
    h.run_steps(8);
    use photocraft_ui_egui::Tool;
    for (letter, modifiers, expected) in [
        (Key::W, Modifiers::NONE, Tool::MagicWand),
        (Key::W, Modifiers::SHIFT, Tool::MagicWand),
        (Key::B, Modifiers::NONE, Tool::Brush),
        (Key::B, Modifiers::SHIFT, Tool::Pencil),
        (Key::B, Modifiers::SHIFT, Tool::Brush),
        (Key::P, Modifiers::NONE, Tool::Brush),
    ] {
        key(&mut h, letter, modifiers);
        assert_eq!(h.state().ui.tool, expected, "{letter:?} {modifiers:?}");
    }
    key(&mut h, Key::M, Modifiers::NONE);
    assert_eq!(h.state().ui.tool, photocraft_ui_egui::Tool::RectMarquee);
    let center = h.state().last_canvas_rect.center();
    let from = center - egui::vec2(22., 17.);
    let to = center + egui::vec2(19., 16.);
    drag(&mut h, from, to);
    let inspect = photocraft_ui_egui::control::inspect(h.state(), h.state().ctx());
    assert!(
        h.state().session.active().unwrap().doc.selection.is_some(),
        "canvas={:?} views={} dialogs={} rects={} status={}",
        h.state().last_canvas_rect,
        inspect["views"],
        inspect["dialogs"],
        inspect["rects"],
        h.state().ui.status
    );
    key(&mut h, Key::Backspace, Modifiers::ALT);
    let black = pixels(h.state());
    assert!(black.chunks_exact(4).any(|p| p == [0, 0, 0, 255]));
    let command = Modifiers {
        command: true,
        mac_cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    {
        key(&mut h, Key::Backspace, Modifiers::CTRL);
        assert!(
            pixels(h.state()).chunks_exact(4).any(|p| p == [255; 4]),
            "Control+Backspace must fill with the background"
        );
        key(&mut h, Key::Backspace, Modifiers::ALT);
    }
    key(&mut h, Key::Backspace, command);
    let white = pixels(h.state());
    assert!(white.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));
    key(&mut h, Key::Backspace, Modifiers::NONE);
    assert!(pixels(h.state()).chunks_exact(4).all(|p| p[3] == 0));
    key(&mut h, Key::Z, command);
    assert_eq!(pixels(h.state()), white);
    key(
        &mut h,
        Key::Z,
        Modifiers {
            shift: true,
            ..command
        },
    );
    assert!(pixels(h.state()).chunks_exact(4).all(|p| p[3] == 0));
    drag(&mut h, center, center);
    assert!(h.state().session.active().unwrap().doc.selection.is_none());
    key(&mut h, Key::Backspace, Modifiers::ALT);
    assert!(
        pixels(h.state())
            .chunks_exact(4)
            .all(|p| p == [0, 0, 0, 255])
    );
}

#[test]
fn text_tool_uses_left_to_right_paragraphs_and_keeps_alignment_controls() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_doc::text::{TextAlign, TextDirection};
    use photocraft_ui_egui::Tool;

    let mut app = app();
    *app.ui.tool_options = serde_json::from_value(json!({
        "type_direction": "rtl",
        "type_style_defaults": {"direction": "auto"}
    }))
    .unwrap();
    app.ui.tool = Tool::Type;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let bar = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .find(|bar| bar.query_all_by_label("Left align text").next().is_some())
        .expect("the Text options bar");
    for label in [
        "Automatic paragraph direction",
        "Left-to-right paragraph direction",
        "Right-to-left paragraph direction",
    ] {
        assert!(bar.query_by_label(label).is_none(), "{label}");
    }
    for label in ["Left align text", "Center text", "Right align text"] {
        assert!(bar.query_by_label(label).is_some(), "{label}");
    }
    bar.get_by_label("Right align text").click();
    h.run_steps(4);
    let center = h.state().last_canvas_rect.center();
    drag(
        &mut h,
        center - egui::vec2(20., 15.),
        center + egui::vec2(20., 15.),
    );
    let st = h.state().session.active().unwrap();
    let LayerContent::Text(text) = &st.doc.layer(st.active_layer.unwrap()).unwrap().content else {
        panic!("expected a paragraph text layer");
    };
    let paragraph = &text.paragraph_runs()[0].style;
    assert_eq!(paragraph.align, TextAlign::Right);
    assert_eq!(paragraph.direction, TextDirection::Ltr);
}

#[test]
fn paragraph_controls_can_align_existing_text_without_changing_its_direction() {
    use egui_kittest::kittest::Queryable;
    use photocraft_doc::text::{TextAlign, TextDirection};

    let mut app = app();
    app.run("type.create", json!({"text": "שלום", "direction": "rtl"}))
        .unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(480., 520.))
        .build_ui_state(
            |ui, app: &mut Box<PhotocraftApp>| {
                photocraft_ui_egui::type_tool::character_panel(app, ui, true);
            },
            app,
        );
    h.run_steps(4);
    for label in [
        "Automatic paragraph direction",
        "Left-to-right paragraph direction",
        "Right-to-left paragraph direction",
    ] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    h.get_by_label("Center text").click();
    h.run_steps(4);
    let st = h.state().session.active().unwrap();
    let LayerContent::Text(text) = &st.doc.layer(st.active_layer.unwrap()).unwrap().content else {
        panic!("expected the existing text layer");
    };
    let paragraph = &text.paragraph_runs()[0].style;
    assert_eq!(paragraph.align, TextAlign::Center);
    assert_eq!(paragraph.direction, TextDirection::Rtl);
}

#[test]
fn text_font_picker_shows_one_list_and_applies_a_search_result() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.run(
        "type.create",
        json!({"text":"Sample", "font":"Inter", "size":18}),
    )
    .unwrap();
    app.ui.tool = Tool::Type;
    app.ui.recent_fonts = vec!["JetBrains Mono".into()];
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    h.query_all_by_label("Font family").next().unwrap().click();
    h.run_steps(6);
    let preview = h.get_by_label_contains("Font preview:").rect();
    let list = h.get_by_role_and_label(Role::ListBox, "Fonts");
    let first = list
        .query_all_by_role(Role::TreeItem)
        .next()
        .unwrap()
        .rect();
    assert!(
        (first.top() - preview.bottom()).abs() < first.height(),
        "preview {preview:?}, first family {first:?}"
    );
    for label in [
        "All Classes",
        "Show favorite fonts",
        "Show variable fonts",
        "Clear All",
    ] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    assert!(h.query_by_label_contains("Favorite JetBrains").is_none());
    h.query_all_by_label("Font family")
        .next()
        .unwrap()
        .type_text("JetBrains Mono");
    h.run_steps(6);
    h.get_by_role_and_label(Role::TreeItem, "JetBrains Mono")
        .click();
    h.run_steps(6);
    let st = h.state().session.active().unwrap();
    let LayerContent::Text(t) = &st.doc.layer(st.active_layer.unwrap()).unwrap().content else {
        panic!("expected a text layer")
    };
    assert_eq!(t.font_family, "JetBrains Mono");
}

#[test]
fn bucket_click_uses_the_current_foreground_with_legacy_pattern_preferences() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    *app.ui.tool_options =
        serde_json::from_value(json!({"bucket_fill_pattern": true, "tolerance": 12})).unwrap();
    app.ui.tool = Tool::PaintBucket;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(8);
    assert_eq!(h.state().ui.tool_options.tolerance, 12.);
    let bar = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .next()
        .unwrap();
    assert!(
        bar.query_by_role_and_label(Role::ComboBox, "Source")
            .is_none()
    );
    assert!(
        bar.query_by_role_and_label(Role::ComboBox, "Mode")
            .is_some()
    );

    let center = h.state().last_canvas_rect.center();
    for (foreground, expected) in [("#ff0000", [255, 0, 0, 255]), ("#0000ff", [0, 0, 255, 255])] {
        h.state_mut()
            .run("tools.setColors", json!({"foreground": foreground}))
            .unwrap();
        drag(&mut h, center, center);
        assert!(
            pixels(h.state()).chunks_exact(4).all(|p| p == expected),
            "bucket fill with {foreground}"
        );
    }
}

#[test]
fn gradient_endpoint_remains_editable_on_canvas() {
    let mut app = app();
    app.ui.panels.context_task_bar = false;
    app.run(
        "file.new",
        json!({"width":200,"height":120,"background":"transparent"}),
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .with_step_dt(1. / 60.)
        .build_eframe(move |_| app);
    h.run_steps(8);
    key(&mut h, Key::G, Modifiers::NONE);
    assert_eq!(h.state().ui.tool, photocraft_ui_egui::Tool::Gradient);
    let center = h.state().last_canvas_rect.center();
    let start = center - egui::vec2(75., 10.);
    let endpoint = center + egui::vec2(72., 12.);
    drag(&mut h, start, endpoint);
    let get = photocraft_engine::gradient_fill_cmds::GET;
    let first = h.state_mut().run(get, json!({})).unwrap();
    let history_len = h.state().session.active().unwrap().history.past_len();
    drag(&mut h, endpoint, endpoint + egui::vec2(-27., 22.));
    let changed = h.state_mut().run(get, json!({})).unwrap();
    assert_eq!(changed["from"], first["from"]);
    for (axis, delta) in [-27., 22.].into_iter().enumerate() {
        let movement = changed["to"][axis].as_f64().unwrap() - first["to"][axis].as_f64().unwrap();
        assert!((movement - delta).abs() < 1., "{first} -> {changed}");
    }
    assert_eq!(
        h.state().session.active().unwrap().history.past_len(),
        history_len + 1
    );
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(
        h.state_mut().run(get, json!({})).unwrap()["to"],
        first["to"]
    );
}

#[test]
fn legacy_document_saves_as_a_native_project_and_reopens_in_a_separate_tab() {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("../tests/fixtures/legacy-v2.pp.gz")[..])
        .read_to_end(&mut bytes)
        .unwrap();
    let files = std::sync::Arc::new(craft_host::ScriptedFiles::held());
    let mut app = app_with(Services {
        files: Some(files.clone()),
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("legacy.pp");
    std::fs::write(&original, &bytes).unwrap();
    app.open_path(original.to_str().unwrap()).unwrap();
    let old = app.session.active().unwrap();
    assert!(old.path.is_none());
    assert_eq!(old.doc.layers.len(), 12);
    assert!(matches!(&old.doc.layers[1].content,LayerContent::Text(t) if t.text=="Paint again"));
    assert!(
        old.doc
            .layers
            .iter()
            .skip(2)
            .all(|l| matches!(l.content, LayerContent::Adjustment(_)))
    );
    let path = dir.path().join("legacy-converted.pp");
    app.services.write = Some(Box::new(|p, b| {
        project::write_atomic(std::path::Path::new(p), b)
    }));
    let ctx = app.ctx().clone();
    photocraft_ui_egui::menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
    assert_eq!(files.open(), 1);
    assert_eq!(
        files.requests().last().unwrap().file_name.as_deref(),
        Some("legacy-converted.pp")
    );
    files
        .answer(craft_host::Picked::Paths(vec![path.clone()]))
        .unwrap();
    app.poll_file_dialog();
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
    assert!(path.exists());
    app.run("select.all", json!({})).unwrap();
    photocraft_ui_egui::menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
    assert_eq!(files.open(), 0, "An existing .pp should save in place");
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"1PPS\x04\0\0\0"));
    let expected = pixels(&app);
    app.open_file("reopened.pp", &bytes).unwrap();
    assert_eq!(app.session.documents().len(), 3);
    assert_eq!(pixels(&app), expected);
    let reopened = &app.session.active().unwrap().doc;
    assert!(reopened.selection.is_some());
    assert!(
        matches!(&reopened.layers[1].content,LayerContent::Text(t) if t.font_family=="PixelPlacer Fixture")
    );
    assert!(
        reopened
            .metadata
            .text
            .iter()
            .any(|(name, _)| name.ends_with("PixelPlacer Fixture"))
    );
    app.session.set_active(0);
    assert!(pixels(&app).chunks_exact(4).all(|p| p[3] == 0));
}

#[test]
fn engine_save_preserves_editable_type_styles_and_selections() {
    let mut app = app();
    app.run("type.create", json!({"text":"PixelPlacer","x":4,"y":20}))
        .unwrap();
    app.run("select.rect", json!({"x":4,"y":3,"width":18,"height":14}))
        .unwrap();
    let mut doc = (*app.session.active().unwrap().doc).clone();
    let effect = photocraft_doc::effects::Effect::ColorOverlay {
        common: photocraft_doc::effects::FxCommon::new(photocraft_color::BlendMode::Normal, 1.),
        color: photocraft_color::Color::rgba(1., 0., 0., 1.),
    };
    let id = doc.layers.last().unwrap().id;
    doc.layer_mut(id).unwrap().effects.items.push(effect);
    let (bytes, _) = engine_project::save(&doc, "native.pp", &Default::default()).unwrap();
    let (loaded, _) = engine_project::load("native.pp", &bytes, &Default::default()).unwrap();
    let layer = loaded.layers.last().unwrap();
    assert!(matches!(&layer.content,LayerContent::Text(t) if t.text=="PixelPlacer"));
    assert_eq!(layer.effects.items, doc.layer(id).unwrap().effects.items);
    assert!(loaded.selection.is_some());
}

#[test]
fn interface_uses_english_with_older_language_preferences() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_engine::prefs::SavedPrefsExt;
    use photocraft_ui_egui::{i18n, menus};

    let mut editor = app();
    editor
        .session
        .load_prefs_json(r#"{"interface":{"language":"ar"}}"#)
        .unwrap();
    assert_eq!(editor.session.prefs().interface.language, "en");
    assert!(
        editor.session.prefs().to_json()["interface"]
            .get("language")
            .is_none()
    );
    assert_eq!(
        i18n::Lang::all()
            .map(|lang| lang.code())
            .collect::<Vec<_>>(),
        ["en"]
    );
    let ctx = editor.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_os(egui::os::OperatingSystem::Mac)
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(4);
    assert_eq!(i18n::current(), i18n::Lang::EN);
    let model = menus::model(h.state_mut(), &ctx);
    for bar in [model.source(), &*model.bar] {
        assert!(
            bar.items()
                .iter()
                .all(|item| item.command.id != "app.language")
        );
    }
    assert!(menus::invoke(h.state_mut(), &ctx, "app.language", json!({"lang":"fr"})).is_err());
    menus::invoke(h.state_mut(), &ctx, "edit.preferences.interface", json!({})).unwrap();
    h.run_steps(5);
    let prefs = h.get_by_role(Role::Dialog);
    assert!(prefs.query_by_label("Language").is_none());
    prefs.get_by_role_and_label(Role::Button, "Cancel");
}

#[test]
fn compact_menus_and_default_dock() {
    use photocraft_ui_egui::control::{ControlRequest, Reply, handle};

    let mut app = app();
    app.run(
        "file.new",
        json!({"width":12,"height":7,"background":"transparent"}),
    )
    .unwrap();
    assert_eq!(app.session.documents().len(), 2);
    let rows = photocraft_ui_egui::menus::menu_rows(&app);
    let listed = |id: &str| rows.iter().any(|r| r.command.id == id);
    for id in [
        "file.new",
        "file.open",
        "file.save",
        "file.saveAs",
        "edit.undo",
        "edit.transform.flipHorizontal",
        "edit.transform.rotate90Ccw",
        "workspace.reset",
        "window.panel.brushes",
        "window.panel.history",
        "window.panel.navigator",
        "window.panel.layers",
    ] {
        assert!(listed(id), "missing {id}");
    }
    for id in [
        "window.panel.gradientEditor",
        "window.togglePanels",
        "window.panel.adjustments",
        "window.panel.paths",
        "layer.vectorMask.revealAll",
        "file.openAsSmartObject",
    ] {
        assert!(!listed(id), "{id}");
    }
    let reset = rows
        .iter()
        .find(|r| r.command.id == "workspace.reset")
        .unwrap();
    assert_eq!(reset.path, ["Window"]);
    assert_eq!(reset.label, "Reset Workspace");
    assert!(reset.enabled);
    assert!(rows.iter().all(|r| r.path != ["Window", "Workspace"]));
    assert!(rows.iter().all(|r| r.path != ["Window", "Arrange"]));
    assert!(rows.iter().all(|r| r.path != ["Layer", "Arrange"]));
    assert!(
        rows.iter()
            .all(|r| !r.command.id.starts_with("window.document."))
    );
    let layout = app.ui.docking.layout();
    let place = layout.place(&"layers".into()).unwrap();
    let groups = &layout.column(&place).unwrap().groups;
    assert_eq!(
        groups.iter().map(|g| g.panels.clone()).collect::<Vec<_>>(),
        [
            vec!["navigator"],
            vec!["history", "properties"],
            vec!["layers"]
        ]
    );
    let default_layout = layout.clone();
    let ctx = app.ctx().clone();
    let model = photocraft_ui_egui::menus::model(&mut app, &ctx);
    for bar in [model.source(), &*model.bar] {
        assert!(bar.menus.iter().any(|m| m.title == "Window"));
        assert!(bar.menus.iter().all(|m| m.title != "Help"));
        assert!(
            bar.items()
                .iter()
                .all(|item| !item.command.id.starts_with("window.arrange.")
                    && !item.command.id.starts_with("layer.arrange.")
                    && !item.command.id.starts_with("window.document.")
                    && item.command.id != "help.about"
                    && item.command.id != "window.panel.gradientEditor")
        );
    }

    assert!(photocraft_engine::commands::find("help.about").is_none());
    assert!(photocraft_ui_egui::menus::invoke(&mut app, &ctx, "help.about", json!({})).is_err());
    let (request, _) = ControlRequest::new("ui.dialog.open", json!({"kind":"about"}));
    assert!(matches!(handle(&mut app, &ctx, &request), Reply::Done(reply) if reply["ok"] == false));
    assert!(!app.dialog_open());

    app.run("window.panel.close", json!({"panel": "history"}))
        .unwrap();
    assert_ne!(app.ui.docking.layout(), &default_layout);
    let (_, reset_state) = photocraft_ui_egui::menus::workspace_ui::states(&app)
        .into_iter()
        .find(|(command, _)| command == &reset.command)
        .unwrap();
    assert!(reset_state.is_enabled());
    photocraft_ui_egui::menus::invoke(&mut app, &ctx, &reset.command.id, json!({})).unwrap();
    assert_eq!(app.ui.docking.layout(), &default_layout);
}

#[test]
fn brushes_floats_by_default_and_keeps_a_saved_dock_choice() {
    use photocraft_ui_egui::{dock, menus};
    let mut app = app();
    let ctx = app.ctx().clone();
    let brushes = "brushes".to_owned();
    let floats = |app: &PhotocraftApp| {
        app.ui
            .docking
            .layout()
            .floating
            .iter()
            .any(|w| w.contains(&brushes))
    };
    let open = |app: &mut PhotocraftApp| {
        menus::invoke(app, &ctx, "window.panel.brushes", json!({"show": true})).unwrap()
    };

    assert!(!app.ui.docking.layout().contains(&brushes));
    open(&mut app);
    assert!(floats(&app));
    menus::invoke(
        &mut app,
        &ctx,
        "window.panel.move",
        json!({"panel": "brushes", "anchor": "layers", "zone": "bottom"}),
    )
    .unwrap();
    let open_docked = dock::snapshot(&app);
    menus::invoke(
        &mut app,
        &ctx,
        "window.panel.close",
        json!({"panel": "brushes"}),
    )
    .unwrap();
    let closed_docked = dock::snapshot(&app);
    for (saved, shown) in [(open_docked, true), (closed_docked, false)] {
        // An explicitly saved dock choice survives reopening, including at the former default spot.
        dock::apply(&mut app, &saved);
        assert_eq!(app.ui.docking.layout().contains(&brushes), shown);
        open(&mut app);
        assert!(!floats(&app));
        let mut old = saved;
        old.as_object_mut().unwrap().remove("panelDefaultsVersion");
        dock::apply(&mut app, &old);
        assert_eq!(app.ui.docking.layout().contains(&brushes), shown);
        open(&mut app);
        assert!(floats(&app));
    }
    menus::invoke(
        &mut app,
        &ctx,
        "window.panel.move",
        json!({"panel": "brushes", "anchor": "properties"}),
    )
    .unwrap();
    let mut custom = dock::snapshot(&app);
    custom
        .as_object_mut()
        .unwrap()
        .remove("panelDefaultsVersion");
    dock::apply(&mut app, &custom);
    let layout = app.ui.docking.layout();
    let group = layout.group(&layout.place(&brushes).unwrap()).unwrap();
    assert!(group.panels.iter().any(|p| p == "properties"));
}

fn assert_dialog_title_bar(h: &Harness<'_, Box<PhotocraftApp>>, title: &str) {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let dialog = h.get_by_role_and_label(Role::Dialog, title);
    let frame = dialog.rect();
    let heading = dialog.get_by_role_and_label(Role::Heading, title).rect();
    let close = dialog.get_by_role_and_label(Role::Button, "Close").rect();
    let pixel = 1.0 / h.ctx.pixels_per_point();
    let top = close.top() - frame.top();
    assert!(top > 0. && (top - (frame.right() - close.right())).abs() <= pixel);
    assert!((close.width() - close.height()).abs() <= pixel);
    assert!((heading.center().y - close.center().y).abs() <= pixel);

    let body = craft_ui::runtime::env::Env::of_root(&h.ctx)
        .tokens
        .color
        .surface
        .panel;
    let body = craft_ui::style::rgba_color(body);
    let is_title_bar = |r: &egui::epaint::RectShape| {
        (r.rect.left() - frame.left()).abs() <= pixel
            && (r.rect.right() - frame.right()).abs() <= pixel
            && (r.rect.top() - frame.top()).abs() <= pixel
            && (r.rect.bottom() - close.bottom() - top).abs() <= pixel
            && r.fill.a() == 255
            && r.fill != body
    };
    fn has_bar(shape: &egui::Shape, matches: &impl Fn(&egui::epaint::RectShape) -> bool) -> bool {
        match shape {
            egui::Shape::Vec(parts) => parts.iter().any(|part| has_bar(part, matches)),
            egui::Shape::Rect(r) => matches(r),
            _ => false,
        }
    }
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|s| has_bar(&s.shape, &is_title_bar)),
        "{title}: expected a shaded header with equal margins around {close:?} in {frame:?}"
    );
}

#[test]
fn closing_the_last_document_leaves_a_full_width_drop_target_and_file_actions() {
    use craft_host::{Picked, ScriptedFiles};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let files = std::sync::Arc::new(ScriptedFiles::answering([
        Picked::Cancelled,
        Picked::Cancelled,
    ]));
    let mut app = app_with(Services {
        files: Some(files.clone()),
        ..Default::default()
    });
    app.session
        .edit_prefs(|p| p.general.auto_show_home_screen = false);
    app.push_recent("/tmp/previous-image.psd");
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    h.state_mut().run("file.close", json!({})).unwrap();
    h.run_steps(4);

    const HINT: &str = "Drop an image or PSD anywhere to open it.";
    for size in [egui::vec2(1280., 820.), egui::vec2(520., 410.)] {
        h.set_size(size);
        h.run_steps(4);
        let new = h.get_by_role_and_label(Role::Button, "New").rect();
        let open = h.get_by_role_and_label(Role::Button, "Open").rect();
        let area = h.get_by_role_and_label(Role::Button, HINT).rect();
        assert!(
            (new.union(open).center().x - size.x / 2.).abs() <= 2.,
            "{new:?} {open:?}"
        );
        assert_eq!(new.y_range(), open.y_range());
        assert!(new.right() <= open.left() && new.bottom() <= area.top());
        assert!(
            area.left() <= 1. && area.right() >= size.x - 1. && area.bottom() >= size.y - 1.,
            "{area:?}"
        );
        for old in [
            "Home",
            "Learn",
            "Recent",
            "Pinned Folders",
            "previous-image.psd",
        ] {
            assert!(h.query_by_label(old).is_none(), "{old}");
        }
    }
    for (i, label) in ["Open", HINT].into_iter().enumerate() {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(4);
        assert_eq!(files.requests().len(), i + 1);
    }
    h.get_by_role_and_label(Role::Button, "New").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Dialog, "New")
        .get_by_role_and_label(Role::Button, "OK")
        .click();
    h.run_steps(6);
    assert_eq!(h.state().session.documents().len(), 1);
    assert!(h.query_by_label(HINT).is_none());
}

#[test]
fn new_document_shows_supported_fields_and_keeps_its_frame_across_presets() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    let ctx = h.ctx.clone();
    menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
    h.run_steps(5);
    let initial = h.get_by_role_and_label(Role::Dialog, "New").rect();
    assert_dialog_title_bar(&h, "New");
    assert_eq!(initial.width(), 530.);
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect();
    let presets = h.get_by_role_and_label(Role::ComboBox, "Presets");
    assert_eq!(presets.value().as_deref(), Some("Full HD (1920 × 1080 px)"));
    let presets = presets.rect();
    assert!(ok.left() > presets.right());
    let estimate = h.get_by_role_and_label(Role::Label, "Image Size:").rect();
    assert!(estimate.center().y > initial.center().y && initial.contains_rect(estimate));
    for field in ["Width", "Height", "Resolution"] {
        let label = h.get_by_role_and_label(Role::Label, field).rect();
        let number = h.get_by_role_and_label(Role::SpinButton, field).rect();
        let unit = h
            .get_by_role_and_label(Role::ComboBox, &format!("{field} Unit"))
            .rect();
        assert!(
            label.right() <= number.left() && number.right() <= unit.left(),
            "{field}: label {label:?}, number {number:?}, unit {unit:?}"
        );
        assert!(
            number.y_range().contains(label.center().y),
            "{field} label {label:?} over {number:?}"
        );
        assert!((number.left() - presets.left()).abs() <= 1.);
        assert!((unit.right() - presets.right()).abs() <= 1.);
    }

    for obsolete in ["Document Type", "Size"] {
        assert!(
            h.query_by_role_and_label(Role::ComboBox, obsolete)
                .is_none()
        );
    }
    h.get_by_role_and_label(Role::ComboBox, "Presets").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 11);
    for (index, (label, width, height)) in [
        ("Full HD (1920 × 1080 px)", 1920, 1080),
        ("4K UHD (3840 × 2160 px)", 3840, 2160),
        ("HD Thumbnail (1280 × 720 px)", 1280, 720),
        ("Square (1080 × 1080 px)", 1080, 1080),
        ("Vertical (1080 × 1920 px)", 1080, 1920),
        ("A4 (210 × 297 mm)", 2480, 3508),
        ("Photo (4 × 6 in)", 1200, 1800),
        ("Photo (5 × 7 in)", 1500, 2100),
        ("Photo (8 × 10 in)", 2400, 3000),
        ("US Letter (8.5 × 11 in)", 2550, 3300),
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            h.get_by_role_and_label(Role::ComboBox, "Presets").click();
            h.run_steps(3);
        }
        h.get_by_role_and_label(Role::ListBoxOption, label).click();
        h.run_steps(3);
        let view = photocraft_ui_egui::control::inspect(h.state(), &ctx);
        assert_eq!(
            view["dialogs"][0]["fields"]["size"],
            json!({"width": width, "height": height}),
            "{label}"
        );
        assert_eq!(h.get_by_role(Role::Dialog).rect(), initial);
        assert_eq!(h.get_by_role_and_label(Role::Button, "OK").rect(), ok);
    }
    assert!(h.query_by_label("24.1 MB").is_some());
    h.get_by_role_and_label(Role::ComboBox, "Color Mode")
        .click();
    h.run_steps(3);
    h.get_by_label("Grayscale").click();
    h.run_steps(3);
    assert!(h.query_by_label("8 MB").is_some() || h.query_by_label("8.0 MB").is_some());
    assert_eq!(
        h.get_by_role_and_label(Role::ComboBox, "Presets")
            .value()
            .as_deref(),
        Some("Custom")
    );
    for label in [
        "Advanced",
        "Advanced Options",
        "Artboards",
        "Color Profile",
        "Pixel Aspect Ratio",
    ] {
        assert!(
            h.get_by_role(Role::Dialog).query_by_label(label).is_none(),
            "{label}"
        );
    }
    let background = h
        .get_by_role_and_label(Role::ComboBox, "Background Contents")
        .rect();
    assert!(initial.contains_rect(background));
    assert!(initial.bottom() - background.bottom() < 30.);
    let small = egui::vec2(550., 360.);
    h.set_size(small);
    h.run_steps(4);
    let compact = h.get_by_role(Role::Dialog).rect();
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, small).contains_rect(compact));
    assert!(compact.contains_rect(h.get_by_role_and_label(Role::Button, "OK").rect()));
    h.set_size(egui::vec2(1280., 820.));
    h.run_steps(4);
    assert_eq!(h.get_by_role(Role::Dialog).rect(), initial);
    h.get_by_role_and_label(Role::ComboBox, "Presets").click();
    h.run_steps(3);
    key(&mut h, Key::End, Modifiers::NONE);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(4);
    assert_eq!(h.state().session.documents().len(), 2);
    let size = h.state().session.active().unwrap().doc.size;
    assert_eq!((size.width, size.height), (2400, 3000));
}

#[test]
fn file_new_ignores_legacy_advanced_settings_for_custom_and_preset_sizes() {
    use craft_ui::contract::SaveKey;
    use craft_ui::patterns::form_dialogs::DocumentOptions;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let app = app();
    let ctx = app.ctx().clone();
    let mut legacy = DocumentOptions::default();
    legacy.size = craft_behavior::PixelSize::new(61, 43);
    legacy.profile = Some("missing-profile.icc".into());
    legacy.pixel_aspect = "anamorphic2To1".into();
    legacy.artboard = true;
    let last_created = SaveKey::new("photocraft.file.new");
    craft_ui::runtime::memory::set_saved_value(&ctx, &last_created, Some(legacy));
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1000., 720.))
        .build_eframe(move |_| app);
    for (pick_preset, size) in [(false, (61, 43)), (true, (1080, 1920))] {
        menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
        h.run_steps(4);
        if pick_preset {
            h.get_by_role_and_label(Role::ComboBox, "Presets").click();
            h.run_steps(3);
            assert!(h.query_by_label("Recent").is_none());
            assert_eq!(h.query_all_by_role(Role::ListBoxOption).count(), 11);
            h.get_by_role_and_label(Role::ListBoxOption, "Vertical (1080 × 1920 px)")
                .click();
            h.run_steps(3);
        }
        h.get_by_role_and_label(Role::Button, "OK").click();
        h.run_steps(4);
        let doc = &h.state().session.active().unwrap().doc;
        assert_eq!((doc.size.width, doc.size.height), size);
        assert!(doc.artboards().is_empty());
        assert_eq!(h.state().ui.view.pixel_aspect, "square");
        let kept =
            craft_ui::runtime::memory::saved_value::<Option<DocumentOptions>>(&ctx, &last_created)
                .unwrap();
        assert!(kept.profile.is_none() && !kept.artboard);
        assert_eq!(kept.pixel_aspect, "square");
    }
}

#[test]
fn new_document_saved_presets_round_trip_through_the_classic_form() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::menus;

    let app = app_with(Services {
        clipboard_get_image: Some(Box::new(|| Ok(Some((3, 2, vec![255; 3 * 2 * 4]))))),
        ..Services::default()
    });
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    let ctx = h.ctx.clone();
    menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
    h.run_steps(5);
    let initial = h.get_by_role(Role::Dialog).rect();
    assert!(
        h.get_by_role_and_label(Role::Button, "Delete Preset…")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(Role::Button, "Save Preset…")
        .click();
    h.run_steps(4);
    assert_eq!(h.get_by_role(Role::Dialog).rect(), initial);
    h.get_by_role_and_label(Role::Button, "Save Preset").click();
    h.run_steps(4);
    assert!(
        !h.get_by_role_and_label(Role::Button, "Delete Preset…")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(4);
    menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
    h.run_steps(5);
    h.get_by_role_and_label(Role::ComboBox, "Presets").click();
    h.run_steps(3);
    assert!(h.query_by_label("Recent").is_none());
    h.get_by_role_and_label(Role::ListBoxOption, "Clipboard");
    key(&mut h, Key::End, Modifiers::NONE);
    h.get_by_label("Saved 1").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Delete Preset…")
        .click();
    h.run_steps(4);
    assert_eq!(
        h.get_by_role_and_label(Role::ComboBox, "Presets")
            .value()
            .as_deref(),
        Some("Custom")
    );
    assert!(
        h.get_by_role_and_label(Role::Button, "Delete Preset…")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(h.state().session.documents().len(), 1);
}

#[test]
fn layer_style_edits_effects_without_a_preset_library() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{control, layer_style, menus, preset_files_ui};

    let mut editor = app();
    let ctx = editor.ctx().clone();
    assert!(layer_style::open(&mut editor, Some("styles")).is_none());
    assert!(!preset_files_ui::is_preset_file("Styles.asl"));
    for id in [
        "style.presets.list",
        "style.presets.apply",
        "style.presets.new",
        "style.presets.exportAsl",
        "window.panel.styles",
    ] {
        assert!(photocraft_engine::commands::find(id).is_none(), "{id}");
        assert!(
            menus::invoke(&mut editor, &ctx, id, json!({})).is_err(),
            "{id}"
        );
    }
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "layer.layerStyle.blendingOptions",
        json!({}),
    )
    .unwrap();
    h.run_steps(5);
    for page in ["Blending Options", "Color Overlay"] {
        let dialog = h.get_by_role_and_label(Role::Dialog, "Layer Style");
        dialog.get_by_role_and_label(Role::ListItem, page).click();
        h.run_steps(4);
        let dialog = h.get_by_role_and_label(Role::Dialog, "Layer Style");
        assert!(dialog.query_by_label("Styles").is_none());
        assert!(dialog.query_by_label("New Style…").is_none());
    }
    h.get_by_role_and_label(Role::CheckBox, "Preview").click();
    h.run_steps(3);
    let fields = &control::inspect(h.state(), &ctx)["dialogs"][0]["fields"];
    assert_eq!(fields["preview"], false);
    assert_eq!(fields["effects"][0]["kind"], "colorOverlay");
    let state = h.state().session.active().unwrap();
    assert!(
        state
            .doc
            .layer(state.active_layer.unwrap())
            .unwrap()
            .effects
            .items
            .is_empty()
    );
    h.get_by_role_and_label(Role::CheckBox, "Preview").click();
    h.run_steps(3);
    assert_eq!(
        control::inspect(h.state(), &ctx)["dialogs"][0]["fields"]["preview"],
        true
    );
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(4);
    let state = h.state().session.active().unwrap();
    let layer = state.doc.layer(state.active_layer.unwrap()).unwrap();
    assert!(
        layer
            .effects
            .items
            .iter()
            .any(|fx| matches!(fx, photocraft_doc::Effect::ColorOverlay { .. }))
    );
}

#[test]
fn layer_style_gap_stays_unpainted_on_hover() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{control, layer_style};

    fn fill_at(shape: &egui::Shape, point: egui::Pos2) -> Option<egui::Color32> {
        match shape {
            egui::Shape::Vec(parts) => parts.iter().rev().find_map(|shape| fill_at(shape, point)),
            egui::Shape::Rect(r) if r.rect.contains(point) && r.fill.a() > 0 => Some(r.fill),
            _ => None,
        }
    }

    let mut editor = app();
    layer_style::open(&mut editor, Some("stroke")).unwrap();
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    let list = h.get_by_role_and_label(Role::List, "Effects");
    let above = list
        .get_by_role_and_label(Role::ListItem, "Blending Options")
        .rect();
    let below = list
        .get_by_role_and_label(Role::ListItem, "Bevel & Emboss")
        .rect();
    assert!(below.top() > above.bottom());
    let gap = egui::pos2(above.center().x, (above.bottom() + below.top()) * 0.5);
    let background = |h: &Harness<'_, Box<PhotocraftApp>>| {
        h.output()
            .shapes
            .iter()
            .rev()
            .filter(|s| s.clip_rect.contains(gap))
            .find_map(|s| fill_at(&s.shape, gap))
            .unwrap()
    };
    let idle = background(&h);
    h.event(Event::PointerMoved(gap));
    h.run_steps(5);
    assert_eq!(background(&h), idle);
    let fields = |h: &Harness<'_, Box<PhotocraftApp>>| {
        control::inspect(h.state(), &h.ctx)["dialogs"][0]["fields"].clone()
    };
    let before = fields(&h);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: gap,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
        assert_eq!(background(&h), idle);
    }
    assert_eq!(fields(&h), before);
}

#[test]
fn stackable_layer_effects_show_add_buttons_before_selection() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::layer_style;

    let mut editor = app();
    layer_style::open(&mut editor, None).unwrap();
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    let list = h.get_by_role_and_label(Role::List, "Effects");
    let width = list.rect().width();
    for effect in [
        "Stroke",
        "Inner Shadow",
        "Color Overlay",
        "Gradient Overlay",
        "Drop Shadow",
    ] {
        let bounds = list
            .get_by_role_and_label(Role::Button, &format!("Add another {effect}"))
            .rect();
        assert!(list.rect().contains_rect(bounds), "{effect}");
    }
    assert!(list.query_by_label("Add another Satin").is_none());
    let add = list.get_by_role_and_label(Role::Button, "Add another Gradient Overlay");
    let start = add.rect();
    add.click();
    h.run_steps(5);
    let list = h.get_by_role_and_label(Role::List, "Effects");
    let add = list.get_by_role_and_label(Role::Button, "Add another Gradient Overlay");
    assert_eq!(list.rect().width(), width);
    assert_eq!(add.rect(), start);
    assert!(
        list.query_by_label("Remove this Gradient Overlay")
            .is_none()
    );
    add.click();
    h.run_steps(5);
    let list = h.get_by_role_and_label(Role::List, "Effects");
    for instance in [1, 2] {
        list.get_by_role_and_label(Role::ListItem, &format!("Gradient Overlay {instance}"));
        list.get_by_role_and_label(
            Role::Button,
            &format!("Remove this Gradient Overlay {instance}"),
        );
    }
}

#[test]
fn layer_style_reset_stays_at_the_bottom_right_and_restores_the_selected_effect() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::menus;

    let mut app = app();
    app.run("layer.layerStyle.dropShadow", json!({"distance": 47}))
        .unwrap();
    let defaults = app
        .run("layer.layerStyle.defaultFor", json!({"kind":"dropShadow"}))
        .unwrap();
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "layer.layerStyle.dropShadow",
        json!({}),
    )
    .unwrap();
    h.run_steps(6);
    let distance = |h: &Harness<'_, Box<PhotocraftApp>>| {
        h.get_by_role_and_label(Role::Slider, "Distance")
            .accesskit_node()
            .numeric_value()
    };
    assert_eq!(distance(&h), Some(47.));
    h.get_by_role_and_label(Role::Button, "Reset to Default")
        .click();
    h.run_steps(5);
    assert_eq!(distance(&h), defaults["params"]["distance"].as_f64());

    for size in [egui::vec2(1280., 820.), egui::vec2(580., 380.)] {
        h.set_size(size);
        h.run_steps(5);
        for page in [
            "Color Overlay",
            "Bevel & Emboss",
            "Drop Shadow",
            "Blending Options",
        ] {
            if h.query_by_role_and_label(Role::ListItem, page).is_none() {
                h.get_by_role_and_label(Role::List, "Effects").hover();
                h.step();
                let lines = if page == "Drop Shadow" { -8. } else { 8. };
                h.event(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0., lines),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                });
                h.run_steps(5);
            }
            h.get_by_role_and_label(Role::ListItem, page).click();
            h.run_steps(5);
            let dialog = h.get_by_role(Role::Dialog);
            assert!(dialog.query_by_label("Make Default").is_none());
            let reset = dialog.query_by_role_and_label(Role::Button, "Reset to Default");
            if page == "Blending Options" {
                assert!(reset.is_none(), "{page}");
                continue;
            }
            let reset = reset.unwrap().rect();
            let ok = dialog.get_by_role_and_label(Role::Button, "OK").rect();
            let frame = dialog.rect();
            assert!(
                (reset.right() - ok.right()).abs() <= 1.,
                "{page} reset {reset:?}, OK {ok:?}"
            );
            assert!(
                (0.0..=12.0).contains(&(frame.bottom() - reset.bottom())),
                "{page} reset {reset:?}, dialog {frame:?}"
            );
            assert!(frame.contains_rect(reset));
        }
    }
}

#[test]
fn modal_frames_stay_put_when_formats_pages_and_fields_change() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{control, menus};

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    let ctx = h.ctx.clone();
    for (command, field, values) in [
        ("file.export.exportAs", "format", ["jpg", "tga", "png"]),
        (
            "layer.layerStyle.blendingOptions",
            "page",
            ["colorOverlay", "dropShadow", "blendingOptions"],
        ),
        ("edit.fill", "contents", ["color", "black", "foreground"]),
    ] {
        let opened = menus::invoke(h.state_mut(), &ctx, command, json!({})).unwrap();
        h.run_steps(5);
        let frame = h.get_by_role(Role::Dialog).rect();
        let cancel = h.get_by_role_and_label(Role::Button, "Cancel").rect();
        for value in values {
            let (request, _) = control::ControlRequest::new(
                "ui.dialog.set",
                json!({"dialog": opened["dialog"], "field": field, "value": value}),
            );
            let control::Reply::Done(reply) = control::handle(h.state_mut(), &ctx, &request) else {
                panic!("could not set {field}");
            };
            assert_eq!(reply["ok"], true, "{reply}");
            h.run_steps(4);
            assert_eq!(
                h.get_by_role(Role::Dialog).rect(),
                frame,
                "{command} {value}"
            );
            assert_eq!(
                h.get_by_role_and_label(Role::Button, "Cancel").rect(),
                cancel,
                "{command} {value}"
            );
        }
        h.get_by_role_and_label(Role::Button, "Cancel").click();
        h.run_steps(4);
        assert!(h.query_by_role(Role::Dialog).is_none());
    }
}

#[test]
fn removed_adjustments_are_absent_from_menus_and_existing_layers_round_trip() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_doc::{Adjustment, Layer};
    use photocraft_ui_egui::menus;

    let mut app = app();
    let ctx = app.ctx().clone();
    let rows = menus::menu_rows(&app);
    for prefix in ["image.adjustments", "layer.newAdjustmentLayer"] {
        for kind in ["photoFilter", "colorLookup", "gradientMap"] {
            let removed = format!("{prefix}.{kind}");
            assert!(
                rows.iter().all(|row| row.command.id != removed),
                "{removed}"
            );
            assert!(
                photocraft_engine::commands::find(&removed).is_none(),
                "{removed}"
            );
            assert!(
                menus::invoke(&mut app, &ctx, &removed, json!({})).is_err(),
                "{removed}"
            );
        }
        assert!(
            rows.iter()
                .any(|row| row.command.id == format!("{prefix}.colorBalance"))
        );
    }

    assert!(photocraft_engine::commands::find("image.adjustments.colorLookup.list").is_none());
    app.run("edit.fill", json!({"color": "#888888"})).unwrap();
    let unfiltered = pixels(&app);
    let filter = Adjustment::PhotoFilter {
        color: [1., 0.25, 0.],
        density: 0.75,
        preserve_luminosity: true,
    };
    let lookup = photocraft_engine::adjust_cmds::lookup_from_params(
        &json!({"lut": "cool", "interpolation": "tetrahedral", "dither": true}),
        None,
    )
    .unwrap();
    let gradient_map = Adjustment::GradientMap {
        stops: vec![(0., [0., 0., 1.]), (1., [1., 0.5, 0.])],
        reverse: true,
        dither: true,
        source: None,
    };
    let original = app.session.active().unwrap().doc.clone();
    for (name, adjustment) in [
        ("Photo Filter", filter),
        ("Color Lookup", lookup),
        ("Gradient Map", gradient_map),
    ] {
        let mut doc = (*original).clone();
        let layer = Layer::new(name, LayerContent::Adjustment(adjustment.clone()));
        let id = layer.id;
        doc.layers.push(layer);
        let filtered = photocraft_compose::flatten(&doc).to_rgba8().pixels;
        assert!(filtered != unfiltered, "{name}");
        let filename = format!("{name}.pp");
        let (bytes, _) = engine_project::save(&doc, &filename, &Default::default()).unwrap();
        app.open_file(&filename, &bytes).unwrap();
        assert!(
            matches!(&app.session.active().unwrap().doc.layer(id).unwrap().content, LayerContent::Adjustment(value) if *value == adjustment),
            "{name}"
        );
        assert!(pixels(&app) == filtered, "{name}");
    }

    let mut h = Harness::builder()
        .with_context(ctx)
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    h.get_by_label("New adjustment layer").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::MenuItem, "Color Balance");
    for name in ["Photo Filter", "Color Lookup", "Gradient Map"] {
        assert!(
            h.query_by_role_and_label(Role::MenuItem, name).is_none(),
            "{name}"
        );
    }
}

#[test]
fn color_balance_preserve_luminosity_aligns_with_the_editor_left_edge() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::menus;

    let app = app();
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1100., 780.))
        .build_eframe(move |_| app);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "image.adjustments.colorBalance",
        json!({}),
    )
    .unwrap();
    h.run_steps(5);
    let dialog = h.get_by_role_and_label(Role::Dialog, "Color Balance");
    let editor = dialog.get_by_role_and_label(Role::Group, "Color Balance");
    let checkbox = editor.get_by_role_and_label(Role::CheckBox, "Preserve Luminosity");
    assert!(
        (checkbox.rect().left() - editor.rect().left()).abs() <= 1.,
        "checkbox {:?}, editor {:?}",
        checkbox.rect(),
        editor.rect()
    );
    assert_eq!(checkbox.accesskit_node().toggled(), Some(Toggled::True));
    checkbox.click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_role_and_label(Role::CheckBox, "Preserve Luminosity")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
}

#[test]
fn hue_saturation_dialog_previews_and_applies_a_master_edit() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{adjust_preview, menus};

    let mut app = app();
    app.run("edit.fill", json!({"color": "#cc4422"})).unwrap();
    let before = pixels(&app);
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1100., 780.))
        .build_eframe(move |_| app);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "image.adjustments.hueSaturation",
        json!({}),
    )
    .unwrap();
    h.run_steps(6);
    let dialog = h.get_by_role_and_label(Role::Dialog, "Hue/Saturation");
    assert!(dialog.query_all_by_role(Role::RadioButton).next().is_none());
    for label in ["Colorize", "Colorize Color"] {
        assert!(dialog.query_by_label(label).is_none());
    }
    let mut sliders: Vec<_> = dialog
        .query_all_by_role(Role::Slider)
        .map(|node| node.rect())
        .collect();
    assert_eq!(sliders.len(), 3);
    sliders.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let hue = sliders[0];
    drag(
        &mut h,
        hue.center(),
        hue.center() + egui::vec2(hue.width() / 4., 0.),
    );
    let (preview, _) = adjust_preview::display_doc(h.state_mut(), 0).unwrap();
    let expected = photocraft_compose::flatten(&preview).to_rgba8().pixels;
    assert_ne!(expected, before);
    assert_eq!(pixels(h.state()), before);
    h.get_by_role_and_label(Role::Dialog, "Hue/Saturation")
        .get_by_label("OK")
        .click();
    h.run_steps(5);
    assert_eq!(pixels(h.state()), expected);
}

#[test]
fn file_menu_opens_export_as_directly() {
    use craft_ui::runtime::commands::{FireSource, fire};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .build_eframe(move |_| app);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let model = menus::model(h.state_mut(), &ctx);
    let rows = model.rows();
    assert!(rows.iter().all(|r| r.path != ["File", "Export"]));
    let item = rows
        .iter()
        .find(|r| r.command.id == "file.export.exportAs")
        .unwrap();
    assert_eq!(item.path, ["File"]);
    assert_eq!(item.label, "Export As…");
    assert_eq!(
        item.shortcut.as_ref().unwrap().portable(),
        "Cmd+Alt+Shift+W"
    );
    assert!(item.enabled);
    assert!(fire(&ctx, item.command.clone(), FireSource::Menu));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Dialog, "Export As")
        .get_by_label("Cancel")
        .click();
}

#[test]
fn export_as_scrolls_its_settings_in_a_short_window() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let app = app();
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(760., 300.))
        .build_eframe(move |_| app);
    photocraft_ui_egui::menus::invoke(h.state_mut(), &ctx, "file.export.exportAs", json!({}))
        .unwrap();
    h.run_steps(5);
    let footer = h.get_by_role_and_label(Role::Button, "Export…").rect();
    let preset = h
        .query_by_role_and_label(Role::ComboBox, "Preset")
        .map(|node| node.rect());
    h.get_by_role_and_label(Role::Dialog, "Export As")
        .scroll_down();
    h.run_steps(4);
    let after = h.get_by_role_and_label(Role::ComboBox, "Preset").rect();
    assert!(
        preset.is_none_or(|before| before.top() > after.top()),
        "{preset:?} -> {after:?}"
    );
    assert!(ctx.content_rect().contains_rect(footer) && after.bottom() <= footer.top());
    assert_eq!(
        h.get_by_role_and_label(Role::Button, "Export…").rect(),
        footer
    );
}

#[test]
fn export_size_controls_stack_and_follow_the_output_size() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::{control, menus};

    type Editor = Harness<'static, Box<PhotocraftApp>>;
    fn edit(h: &mut Editor, label: &str, value: &str) {
        h.get_by_role_and_label(Role::SpinButton, label).click();
        h.run_steps(1);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text(value.into()));
        h.run_steps(1);
        h.key_press(Key::Tab);
        h.run_steps(3);
    }
    let app = app();
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1100., 780.))
        .build_eframe(move |_| app);
    let opened = menus::invoke(h.state_mut(), &ctx, "file.export.exportAs", json!({})).unwrap();
    h.run_steps(5);
    let dialog = h.get_by_role_and_label(Role::Dialog, "Export As");
    for removed in [
        "Scale All",
        "Add a size",
        "Metadata",
        "Color Space",
        "Convert to sRGB",
        "Embed Color Profile",
    ] {
        assert!(dialog.query_by_label(removed).is_none(), "{removed}");
    }
    let width = dialog
        .get_by_role_and_label(Role::SpinButton, "Width")
        .rect();
    let link = dialog.get_by_label("Constrain Proportions").rect();
    let height = dialog
        .get_by_role_and_label(Role::SpinButton, "Height")
        .rect();
    let scale = dialog
        .get_by_role_and_label(Role::SpinButton, "Scale")
        .rect();
    let resample = dialog.get_by_role_and_label(Role::ComboBox, "Resample");
    let preset = dialog
        .get_by_role_and_label(Role::ComboBox, "Preset")
        .rect();
    let frame = dialog.rect();
    assert!(frame.height() <= 400., "dialog height: {frame:?}");
    let stays_in_place = |h: &mut Editor| {
        let dialog = h.get_by_role_and_label(Role::Dialog, "Export As");
        assert_eq!(dialog.rect(), frame);
        let top = dialog
            .get_by_role_and_label(Role::Heading, "File Settings")
            .rect();
        dialog.scroll_down();
        h.run_steps(4);
        assert_eq!(
            h.get_by_role_and_label(Role::Heading, "File Settings")
                .rect(),
            top,
            "the settings must not scroll when they fit"
        );
    };
    let fields = [width, height, scale, resample.rect(), preset];
    for pair in fields.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "rows overlap: {pair:?}");
        assert!(
            (pair[0].left() - pair[1].left()).abs() <= 1.,
            "fields don't align: {pair:?}"
        );
    }
    for field in [width, height, scale] {
        assert!(
            (field.width() - 72.).abs() <= 1.,
            "numeric field width: {field:?}"
        );
    }
    assert!(
        link.left() >= width.right() && link.left() <= width.right() + 24.,
        "{width:?} {link:?}"
    );
    let between = (width.center().y + height.center().y) / 2.;
    assert!(
        (link.center().y - between).abs() <= 1.,
        "link {link:?}, expected center {between}"
    );
    assert!(resample.accesskit_node().is_disabled());
    let size =
        |h: &Editor| control::inspect(h.state(), &ctx)["dialogs"][0]["fields"]["size"].clone();
    let enabled = |h: &Editor| {
        !h.get_by_role_and_label(Role::ComboBox, "Resample")
            .accesskit_node()
            .is_disabled()
    };
    edit(&mut h, "Width", "32");
    assert_eq!(size(&h), json!({"Pixels": {"width": 32, "height": 24}}));
    assert!(enabled(&h));
    edit(&mut h, "Scale", "100");
    assert!(!enabled(&h));
    h.get_by_label("Constrain Proportions").click();
    h.run_steps(3);
    edit(&mut h, "Height", "24");
    assert_eq!(size(&h), json!({"Pixels": {"width": 64, "height": 24}}));
    assert!(enabled(&h));
    h.get_by_label("Constrain Proportions").click();
    h.run_steps(3);
    assert_eq!(size(&h), json!({"Pixels": {"width": 64, "height": 48}}));
    assert!(!enabled(&h));
    edit(&mut h, "Scale", "150");
    assert!(enabled(&h));
    h.get_by_role_and_label(Role::ComboBox, "Resample").click();
    h.run_steps(3);
    for label in [
        "Bicubic",
        "Automatic",
        "Bicubic Sharper",
        "Bicubic Smoother",
        "Bilinear",
        "Nearest Neighbor",
        "Preserve Details",
    ] {
        h.get_by_role_and_label(Role::ListBoxOption, label);
    }
    h.get_by_role_and_label(Role::ListBoxOption, "Nearest Neighbor")
        .click();
    h.run_steps(3);
    assert_eq!(
        control::inspect(h.state(), &ctx)["dialogs"][0]["fields"]["resample"],
        "nearestNeighbor"
    );
    fn paints_method(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.rows.iter().any(|row| {
                row.glyphs
                    .iter()
                    .map(|glyph| glyph.chr)
                    .eq("Nearest Neighbor".chars())
            }),
            egui::Shape::Vec(shapes) => shapes.iter().any(paints_method),
            _ => false,
        }
    }
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|item| paints_method(&item.shape)),
        "the closed Resample field must display the full method name"
    );
    let set = |h: &mut Editor, field: &str, value| {
        let (req, _) = control::ControlRequest::new(
            "ui.dialog.set",
            json!({"dialog": opened["dialog"], "field": field, "value": value}),
        );
        let control::Reply::Done(reply) = control::handle(h.state_mut(), &ctx, &req) else {
            panic!("{field}");
        };
        assert_eq!(reply["ok"], true, "{reply}");
        h.run_steps(4);
    };
    for format in ["jpg", "webp", "tif", "tga", "ico", "jxl", "png"] {
        set(&mut h, "format", json!(format));
        stays_in_place(&mut h);
        let edge = h
            .get_by_role_and_label(Role::ComboBox, "Resample")
            .rect()
            .right();
        for (role, name) in [(Role::ComboBox, "Format"), (Role::Button, "New…")] {
            let rect = h.get_by_role_and_label(role, name).rect();
            assert!(
                (rect.right() - edge).abs() <= 1.,
                "{format} {name} {rect:?}, resample edge {edge}"
            );
        }
        if format == "tga" {
            let bits = h.get_by_role_and_label(Role::ComboBox, "Bits/Pixel").rect();
            assert!((bits.right() - edge).abs() <= 1.);
        }
    }
    set(&mut h, "format", json!("webp"));
    set(&mut h, "lossless", json!(false));
    stays_in_place(&mut h);
    for label in ["Convert to sRGB", "Embed Color Profile"] {
        h.get_by_role_and_label(Role::CheckBox, label);
    }
    let footer = h.get_by_role_and_label(Role::Button, "Cancel").rect();
    let preset = h.get_by_role_and_label(Role::Button, "New…").rect();
    let quality = h.get_by_role_and_label(Role::SpinButton, "Quality").rect();
    assert!(
        (quality.right() - preset.right()).abs() <= 1.,
        "Quality {quality:?}, New preset {preset:?}"
    );
    assert!(
        preset.bottom() + 10.0 <= footer.top(),
        "lossy WebP preset {preset:?}, footer {footer:?}"
    );
}

#[test]
fn export_as_ignores_legacy_scale_rows_and_writes_without_document_metadata() {
    use craft_ui::{contract::SaveKey, patterns::form_dialogs::ExportOptions};
    use photocraft_ui_egui::{control, menus};
    use std::{cell::RefCell, rc::Rc};
    let bytes = Rc::new(RefCell::new(Vec::new()));
    let captured = bytes.clone();
    let mut app = app_with(Services {
        write: Some(Box::new(move |_, data| {
            *captured.borrow_mut() = data.to_vec();
            Ok(())
        })),
        ..Services::default()
    });
    let marker = "PixelPlacer private caption";
    app.run("edit.fill", json!({"color": "#1e1ec8"})).unwrap();
    app.run("edit.assignProfile", json!({"profile": "adobe-rgb-compat"}))
        .unwrap();
    let mut doc = (*app.session.active().unwrap().doc).clone();
    doc.metadata.xmp = Some(format!("<x:xmpmeta>{marker}</x:xmpmeta>").into());
    doc.metadata
        .text
        .push(("Description".into(), marker.into()));
    doc.metadata.exif = Some(std::sync::Arc::new(
        b"II\x2a\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec(),
    ));
    app.session.add_document(doc, None);
    let ctx = app.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .build_eframe(move |_| app);
    let export = |h: &mut Harness<'_, Box<PhotocraftApp>>, path: &str| {
        let opened = menus::invoke(h.state_mut(), &ctx, "file.export.exportAs", json!({})).unwrap();
        h.run_steps(4);
        for (command, params) in [
            (
                "ui.dialog.set",
                json!({"dialog": opened["dialog"], "field": "path", "value": path}),
            ),
            ("ui.dialog.confirm", json!({"dialog": opened["dialog"]})),
        ] {
            let (req, _) = control::ControlRequest::new(command, params);
            let control::Reply::Done(reply) = control::handle(h.state_mut(), &ctx, &req) else {
                panic!("{command}");
            };
            assert_eq!(reply["ok"], true, "{reply}");
        }
        h.run_steps(3);
    };
    for (format, metadata) in [("png", "All"), ("jpg", "Exif"), ("tif", "All")] {
        let path = format!("out.{format}");
        let mut legacy = serde_json::to_value(ExportOptions::default()).unwrap();
        legacy["format"] = json!(format);
        legacy["profile"] = json!("Document");
        legacy["embed_profile"] = json!(true);
        legacy["metadata"] = json!(metadata);
        legacy["size"] = json!({"Scale": 50.0});
        legacy["scale_all"] =
            json!([{"size": "2x", "suffix": "@2x"}, {"size": "3x", "suffix": "@3x"}]);
        let legacy: ExportOptions = serde_json::from_value(legacy).unwrap();
        craft_ui::runtime::memory::set_saved_value(
            &ctx,
            &SaveKey::new("photocraft.file.export.exportAs"),
            Some(legacy),
        );
        bytes.borrow_mut().clear();
        export(&mut h, &path);
        let bytes = bytes.borrow();
        assert!(
            !bytes
                .windows(marker.len())
                .any(|part| part == marker.as_bytes()),
            "{format}"
        );
        let (out, _) = engine_project::load(&path, &bytes, &Default::default()).unwrap();
        assert_eq!((out.size.width, out.size.height), (32, 24));
        assert!(
            out.metadata.xmp.is_none() && out.metadata.exif.is_none(),
            "{format}"
        );
        assert_eq!(out.icc_profile.is_some(), format != "png", "{format}");
        if format == "png" {
            let pixel = image::load_from_memory(&bytes).unwrap().to_rgba8()[(8, 8)];
            for (actual, expected) in pixel.0.into_iter().zip([24, 24, 205, 255]) {
                assert!(actual.abs_diff(expected) <= 1, "sRGB sample was {pixel:?}");
            }
        }
    }
    assert_eq!(&pixels(h.state())[..4], &[30, 30, 200, 255]);
    assert_eq!(
        h.state().session.active().unwrap().doc.metadata.text[0].1,
        marker
    );
    h.state_mut()
        .session
        .execute(
            "file.new",
            json!({"width": 16, "height": 8, "mode": "grayscale", "background": "white"}),
        )
        .unwrap();
    h.state_mut()
        .session
        .execute("image.mode.bitmap", json!({}))
        .unwrap();
    bytes.borrow_mut().clear();
    // The picker can supply a PNG filename even when the last selected format was TIFF.
    export(&mut h, "bitmap.PNG");
    let (out, _) =
        engine_project::load("bitmap.PNG", &bytes.borrow(), &Default::default()).unwrap();
    assert_eq!(out.mode, photocraft_doc::ColorMode::Rgb);
    assert!(out.icc_profile.is_none());
    assert_eq!(out.layers[0].surface().unwrap().rgba(0, 0), [1.0; 4]);
    assert_eq!(
        h.state().session.active().unwrap().doc.mode,
        photocraft_doc::ColorMode::Bitmap
    );
}

#[test]
fn layers_footer_creates_a_default_pixel_layer_in_one_click() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let state = h.state().session.active().unwrap();
    let original = state.active_layer.unwrap();
    let expected_name = state.doc.next_layer_suggestion();
    let history_steps = state.history.past_len();

    h.get_by_role_and_label(Role::Button, "New pixel layer")
        .click();
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(Role::Dialog, "New Layer")
            .is_none()
    );
    let state = h.state().session.active().unwrap();
    let [previous, added] = state.doc.layers.as_slice() else {
        panic!("one click should add one layer above the original");
    };
    assert_eq!(previous.id, original);
    assert_eq!(state.active_layer, Some(added.id));
    assert_eq!(added.name, expected_name);
    assert_eq!(added.blend, photocraft_doc::BlendMode::Normal);
    assert_eq!(added.opacity, 1.0);
    assert_eq!(added.surface().unwrap().tile_count(), 0);
    assert_eq!(state.history.past_len(), history_steps + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    let state = h.state().session.active().unwrap();
    assert_eq!(state.doc.layers.len(), 1);
    assert_eq!(state.active_layer, Some(original));
}

#[test]
fn layer_menu_creates_and_deletes_layers_directly() {
    use craft_ui::runtime::commands::{FireSource, fire};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let rows = menus::menu_rows(h.state());
    let new_layer = rows
        .iter()
        .find(|r| r.path.first().is_some_and(|top| top == "Layer"))
        .unwrap();
    assert_eq!(new_layer.path, ["Layer"]);
    assert_eq!(new_layer.label, "New Layer");
    assert_eq!(new_layer.command.id, "layer.new.layer");
    assert!(new_layer.enabled);
    assert!(rows.iter().all(|r| r.path != ["Layer", "New"]));
    let text = rows.iter().find(|r| r.command.id == "type.create").unwrap();
    assert_eq!(text.path, ["Text"]);

    let ctx = h.ctx.clone();
    let model = menus::model(h.state_mut(), &ctx);
    let item = model.source().find(&new_layer.command).unwrap();
    assert_eq!(item.label, "New Layer");
    assert!(fire(&ctx, item.command.clone(), FireSource::Menu));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Dialog, "New Layer")
        .get_by_label("OK")
        .click();
    h.run_steps(3);
    let doc = &h.state().session.active().unwrap().doc;
    assert_eq!(doc.layers.len(), 2);
    assert!(matches!(
        doc.layers.last().unwrap().content,
        LayerContent::Raster(_)
    ));

    let shortcut = new_layer.shortcut.unwrap();
    assert_eq!(shortcut.portable(), "Cmd+Shift+N");
    let shortcut = shortcut.to_egui_shortcut();
    key(&mut h, shortcut.logical_key, shortcut.modifiers);
    h.get_by_role_and_label(Role::Dialog, "New Layer")
        .get_by_label("Cancel")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.layers.len(), 2);

    let selected = h.state().session.active().unwrap().active_layer.unwrap();
    let model = menus::model(h.state_mut(), &ctx);
    assert!(model.rows().iter().all(|r| r.path != ["Layer", "Delete"]));
    let delete = model
        .rows()
        .iter()
        .find(|r| r.command.id == "layer.delete")
        .unwrap();
    assert_eq!(delete.path, ["Layer"]);
    assert_eq!(delete.label, "Delete Layer");
    assert!(delete.enabled);
    assert!(fire(&ctx, delete.command.clone(), FireSource::Menu));
    h.run_steps(3);
    let doc = &h.state().session.active().unwrap().doc;
    assert_eq!(doc.layers.len(), 1);
    assert!(doc.layer(selected).is_none());
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert!(
        h.state()
            .session
            .active()
            .unwrap()
            .doc
            .layer(selected)
            .is_some()
    );
}

#[test]
fn edit_menu_offers_paste_in_place_directly_after_paste() {
    let mut app = app();
    app.run("select.rect", json!({"x":3,"y":5,"width":4,"height":2}))
        .unwrap();
    app.run("edit.fillForeground", json!({})).unwrap();
    app.run("edit.copy", json!({})).unwrap();
    app.run(
        "file.new",
        json!({"width":32,"height":32,"background":"transparent"}),
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .build_eframe(move |_| app);
    h.run_steps(4);
    let rows = photocraft_ui_egui::menus::menu_rows(h.state());
    let paste = rows
        .iter()
        .position(|r| r.command.id == "edit.paste")
        .unwrap();
    let in_place = &rows[paste + 1];
    assert_eq!(in_place.command.id, "edit.pasteSpecial.pasteInPlace");
    assert_eq!(in_place.path, ["Edit"]);
    assert_eq!(in_place.label, "Paste in Place");
    assert!(in_place.enabled);
    assert!(rows.iter().all(|r| r.path != ["Edit", "Paste Special"]));
    let shortcut = in_place.shortcut.unwrap();
    assert_eq!(shortcut.portable(), "Cmd+Shift+V");
    let shortcut = shortcut.to_egui_shortcut();
    key(&mut h, shortcut.logical_key, shortcut.modifiers);
    let image = pixels(h.state());
    assert_eq!(
        image.chunks_exact(4).filter(|pixel| pixel[3] != 0).count(),
        8
    );
    assert_eq!(image[(5 * 32 + 3) * 4 + 3], 255);
}

#[test]
fn revision_one_and_three_migrate_with_validation() {
    let mut v2 = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("../tests/fixtures/legacy-v2.pp.gz")[..])
        .read_to_end(&mut v2)
        .unwrap();
    let name = 28 + u32::from_le_bytes(v2[24..28].try_into().unwrap()) as usize;
    let font_len = u32::from_le_bytes(v2[name..name + 4].try_into().unwrap()) as usize;
    let mut v1 = v2[..20].to_vec();
    v1[4..8].copy_from_slice(&1u32.to_le_bytes());
    v1.extend_from_slice(&v2[name + 4 + font_len..]);
    assert_eq!(
        engine_project::load("one.pp", &v1, &Default::default())
            .unwrap()
            .0
            .layers
            .len(),
        12
    );
    assert!(engine_project::load("bad.pp", &v1[..v1.len() - 1], &Default::default()).is_err());
    let mut legacy = project::decode(&v2, "test.pp").unwrap();
    legacy.layers[1].visible = false;
    legacy.layers[0].label_color = Some("Red".into());
    let mut ink = model::Pixels::default();
    ink.set(1, 1, [255, 0, 0, 255]);
    legacy.layers[0].content = model::Content::Pixels(ink);
    legacy.layers[0].transform = model::Matrix([2., 0., 0., 2., -8., -6.]);
    legacy.layers[0].smooth = false;
    let bytes = project::encode(&legacy).unwrap();
    let (new, _) = engine_project::load("three.pp", &bytes, &Default::default()).unwrap();
    let LayerContent::Raster(ref layer) = new.layers[0].content else {
        panic!("expected raster layer");
    };
    let mut off_canvas = [0.; 4];
    layer.read_pixel(-6, -4, &mut off_canvas);
    assert_eq!(off_canvas, [1., 0., 0., 1.]);
    assert_eq!(new.layers[0].label, photocraft_doc::LabelColor::Red);
    assert!(!new.layers[1].visible);
}

#[test]
fn engine_canvas_matches_upstream_selection_and_bucket_exports() {
    let cases: &[(&[u8], u32, u32, Vec<(&str, serde_json::Value)>)] = &[
        (
            include_bytes!("../tests/fixtures/photocraft-selection.png"),
            82,
            29,
            vec![
                (
                    "select.rect",
                    json!({"x":-3,"y":1,"width":79,"height":26,"ellipse":true}),
                ),
                (
                    "select.rect",
                    json!({"x":35,"y":-4,"width":41,"height":31,"ellipse":true,"mode":"subtract"}),
                ),
                (
                    "select.lasso",
                    json!({"points":[[0.3,0.4],[78.8,5.7],[66.2,27.6],[5.25,26.8]],"mode":"intersect","antiAlias":true}),
                ),
                (
                    "select.lasso",
                    json!({"points":[[60.4,3.2],[82.2,6.7],[68.6,26.1]],"mode":"add","antiAlias":true}),
                ),
                ("edit.fillForeground", json!({})),
            ],
        ),
        (
            include_bytes!("../tests/fixtures/photocraft-bucket.png"),
            81,
            33,
            vec![
                (
                    "select.rect",
                    json!({"x":1,"y":1,"width":75,"height":28,"ellipse":true}),
                ),
                ("edit.fillBackground", json!({})),
                ("select.deselect", json!({})),
                (
                    "paint.bucket",
                    json!({"x":0,"y":0,"color":[0,0,0,1],"tolerance":255,"antiAlias":true}),
                ),
            ],
        ),
    ];
    for (png, w, h, commands) in cases {
        let mut app = app();
        app.run(
            "file.new",
            json!({"width":w,"height":h,"background":"transparent"}),
        )
        .unwrap();
        for (cmd, params) in commands {
            app.run(cmd, params.clone()).unwrap();
        }
        assert_eq!(
            pixels(&app),
            image::load_from_memory(png).unwrap().to_rgba8().into_raw()
        );
    }
}

#[test]
fn select_menu_resizes_the_selection_by_the_chosen_radius() {
    use photocraft_geom::Rect;
    use photocraft_ui_egui::{control, menus};

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let ctx = h.ctx.clone();
    let bounds = |app: &PhotocraftApp| {
        app.session
            .active()
            .unwrap()
            .doc
            .selection
            .as_ref()
            .unwrap()
            .content_bounds()
    };
    let dialog = |app: &mut PhotocraftApp, method, params| {
        let (request, _rx) = control::ControlRequest::new(method, params);
        let control::Reply::Done(reply) = control::handle(app, &ctx, &request) else {
            panic!("expected an immediate dialog reply");
        };
        assert_eq!(reply["ok"], true, "{method} returned {reply}");
    };
    let expand = "select.modify.expand";
    let contract = "select.modify.contract";
    for has_selection in [false, true] {
        if has_selection {
            h.state_mut()
                .run("select.rect", json!({"x":20,"y":15,"width":16,"height":12}))
                .unwrap();
        }
        let rows = menus::menu_rows(h.state());
        for (id, label) in [(expand, "Expand…"), (contract, "Contract…")] {
            let row = rows.iter().find(|r| r.command.id == id).unwrap();
            assert_eq!(row.path, ["Select"]);
            assert_eq!(row.label, label);
            assert_eq!(row.enabled, has_selection);
        }
    }
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, canvas_tool_menu};
    for tool in [
        Tool::RectMarquee,
        Tool::EllipseMarquee,
        Tool::Lasso,
        Tool::PolygonLasso,
        Tool::MagicWand,
    ] {
        h.state_mut().ui.tool = tool;
        h.run_steps(3);
        assert!(
            h.query_all_by_label("Select and Mask…").next().is_none(),
            "{tool:?}"
        );
    }
    let context_menu = canvas_tool_menu::selection_rows(true);
    for (id, label) in [(expand, "Expand…"), (contract, "Contract…")] {
        assert!(context_menu.contains(&Some((label, id))));
    }
    assert!(
        context_menu
            .iter()
            .flatten()
            .all(|(_, id)| *id != "select.selectAndMask")
    );
    for rows in [
        canvas_tool_menu::SHAPE_MENU,
        canvas_tool_menu::SHAPE_MENU_NO_PATH,
    ] {
        assert!(
            rows.iter()
                .flatten()
                .all(|(_, id)| !photocraft_engine::registry::unsupported_command(id))
        );
    }
    let original = Rect::from_xywh(20, 15, 16, 12);
    let expanded = Rect::from_xywh(18, 13, 20, 16);
    let contracted = Rect::from_xywh(21, 16, 14, 10);
    for (id, radius, action, expected) in [
        (expand, 2, "ui.dialog.cancel", original),
        (expand, 2, "ui.dialog.confirm", expanded),
        (contract, 3, "ui.dialog.confirm", contracted),
    ] {
        let opened = menus::invoke(h.state_mut(), &ctx, id, json!({})).unwrap();
        let handle = &opened["dialog"];
        assert!(!handle.is_null(), "{id} returned {opened}");
        h.run_steps(3);
        dialog(
            h.state_mut(),
            "ui.dialog.set",
            json!({"dialog":handle,"field":"radius","value":radius}),
        );
        dialog(h.state_mut(), action, json!({"dialog":handle}));
        h.run_steps(3);
        assert_eq!(bounds(h.state()), expected);
    }
    for expected in [expanded, original] {
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(bounds(h.state()), expected);
    }
    key(&mut h, Key::Q, Modifiers::NONE);
    assert!(h.state().session.active().unwrap().doc.quick_mask.is_none());
    assert_eq!(bounds(h.state()), original);
}

#[test]
fn patterns_are_unavailable_and_legacy_overlays_survive_style_edits() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let mut app = app();
    let ctx = app.ctx().clone();
    for id in [
        "edit.definePattern",
        "layer.layerStyle.patternOverlay",
        "layer.newFillLayer.pattern",
        "view.patternPreview",
        "window.panel.patterns",
        "window.toggle.patterns",
        "tools.select.patternStamp",
        "toolSelect.patternStamp",
        "pattern.import",
    ] {
        assert!(
            menus::menu_rows(&app)
                .iter()
                .all(|row| row.command.id != id),
            "{id}"
        );
        assert!(!menus::is_enabled(&app, id), "{id}");
        assert!(
            menus::invoke(&mut app, &ctx, id, json!({})).is_err(),
            "{id}"
        );
    }
    assert!(app.run("edit.fill", json!({"contents":"pattern"})).is_err());
    app.run("edit.fill", json!({"contents":"white"})).unwrap();
    let tile = app.session.patterns.items.first().unwrap().clone();
    let fx = photocraft_engine::layer_style::effect_from_params(
        "patternOverlay",
        &json!({"pattern":tile.id}),
    )
    .unwrap();
    let st = app.session.active().unwrap();
    let id = st.active_layer.unwrap();
    let mut doc = (*st.doc).clone();
    doc.patterns.push(tile);
    doc.layer_mut(id).unwrap().effects.items.push(fx.clone());
    let (bytes, _) = engine_project::save(&doc, "legacy.pp", &Default::default()).unwrap();
    let (opened, _) = engine_project::load("legacy.pp", &bytes, &Default::default()).unwrap();
    app.session.add_document(opened, None);
    app.session.select_layer(id).unwrap();
    let original = pixels(&app);
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "layer.layerStyle.colorOverlay",
        json!({}),
    )
    .unwrap();
    h.run_steps(6);
    let dialog = h.get_by_role(Role::Dialog);
    assert!(
        dialog
            .query_all_by_label("Pattern Overlay")
            .next()
            .is_none()
    );
    assert!(
        dialog
            .query_all_by_label("Gradient Overlay")
            .next()
            .is_some()
    );
    dialog.get_by_label("OK").click();
    h.run_steps(5);
    let doc = &h.state().session.active().unwrap().doc;
    let effects = &doc.layer(id).unwrap().effects.items;
    assert!(effects.contains(&fx));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, photocraft_doc::Effect::ColorOverlay { .. }))
    );
    let (bytes, _) = engine_project::save(doc, "edited.pp", &Default::default()).unwrap();
    let (reopened, _) = engine_project::load("edited.pp", &bytes, &Default::default()).unwrap();
    assert_eq!(reopened.layer(id).unwrap().effects.items, *effects);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert!(pixels(h.state()) == original);
}

#[test]
fn pattern_stamp_is_absent_from_the_toolbar_and_legacy_tool_preferences() {
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut session = Session::new();
    session.prefs.edit(|p| {
        p.selected_tool = json!("PatternStamp");
        p.group_tools = json!(["PatternStamp", "CloneStamp"]);
    });
    session
        .execute("file.new", json!({"width":16, "height":16}))
        .unwrap();
    let app = PhotocraftApp::new(session, Services::default());
    assert_ne!(app.ui.tool, Tool::PatternStamp);
    assert!(!app.ui.group_tools.contains(&Tool::PatternStamp));
    assert!(app.ui.group_tools.contains(&Tool::CloneStamp));

    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    h.state_mut().ui.toolbar_drawer = true;
    h.run_steps(4);
    assert!(h.query_all_by_label("All Tools").next().is_some(), "{h:?}");
    assert!(h.query_all_by_label("Pattern Stamp Tool").next().is_none());
}

#[test]
fn fill_and_brush_settings_recover_from_old_pattern_preferences() {
    use craft_ui::patterns::form_dialogs::DialogFields;
    use craft_ui::runtime::memory::{SaveKey, set_saved_value};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, menus};

    let mut app = app();
    app.ui.tool = Tool::Brush;
    app.ui.brush_section = 3; // The old Texture pane.
    app.run("tools.setColors", json!({"foreground":"#ff0000"}))
        .unwrap();
    let ctx = app.ctx().clone();
    let mut old = DialogFields::new();
    old.set("contents", "pattern");
    set_saved_value(
        &ctx,
        &SaveKey::named("photocraft.dialog.edit.fill"),
        Some(old),
    );
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    menus::invoke(h.state_mut(), &ctx, "edit.fill", json!({})).unwrap();
    h.run_steps(4);
    let dialog = h.get_by_role(Role::Dialog);
    let contents = dialog.query_all_by_role(Role::ComboBox).next().unwrap();
    contents.click();
    h.run_steps(4);
    assert!(h.query_all_by_label("Pattern").next().is_none());
    assert!(h.query_all_by_label("Background Color").next().is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_role(Role::Dialog).get_by_label("OK").click();
    h.run_steps(4);
    assert!(
        pixels(h.state())
            .chunks_exact(4)
            .all(|p| p == [255, 0, 0, 255])
    );
    h.get_by_label("Toggle the Brush Settings panel").click();
    h.run_steps(4);
    assert_eq!(h.state().ui.brush_section, 0);
    assert!(h.query_all_by_label("Scattering").next().is_some());
    for label in ["Texture", "Protect Texture", "Pattern"] {
        assert!(h.query_all_by_label(label).next().is_none(), "{label}");
    }
}

#[test]
fn masking_is_unavailable_and_new_layers_keep_the_selection() {
    let mut app = app();
    let ctx = app.ctx().clone();
    let rows = photocraft_ui_egui::menus::menu_rows(&app);
    for id in [
        "select.selectAndMask",
        "select.editInQuickMaskMode",
        "layer.layerMask.revealAll",
        "layer.vectorMask.hideAll",
        "layer.createClippingMask",
        "layer.removeBackground",
    ] {
        assert!(rows.iter().all(|r| r.command.id != id));
        assert!(!photocraft_ui_egui::menus::is_enabled(&app, id));
        assert!(photocraft_ui_egui::menus::invoke(&mut app, &ctx, id, json!({})).is_err());
        assert!(app.session.execute(id, json!({})).is_err());
    }
    app.run("select.rect", json!({"x":12,"y":7,"width":18,"height":10}))
        .unwrap();
    app.run("select.toWorkPath", json!({})).unwrap();
    assert_eq!(app.ui.selected_path.as_deref(), Some("work"));
    let selection = app.session.active().unwrap().doc.selection.clone();
    for (id, params) in [
        ("layer.newAdjustmentLayer.invert", json!({})),
        ("layer.newFillLayer.gradient", json!({})),
        ("layer.newFillLayer.solidColor", json!({"color":[1,0,0,1]})),
    ] {
        let before = app.session.active().unwrap().history.past_len();
        app.run(id, params).unwrap();
        let state = app.session.active().unwrap();
        assert!(
            state
                .doc
                .layer(state.active_layer.unwrap())
                .unwrap()
                .mask
                .is_none()
        );
        assert_eq!(state.doc.selection, selection);
        assert_eq!(state.history.past_len(), before + 1);
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), 1);
    }
}

#[test]
fn reopen_preserves_existing_layer_masks_and_recovers_quick_mask_as_a_selection() {
    let mut app = app();
    app.run("edit.fillForeground", json!({})).unwrap();
    app.run("select.rect", json!({"x":4,"y":3,"width":18,"height":14}))
        .unwrap();
    let mut doc = (*app.session.active().unwrap().doc).clone();
    let selection = doc.selection.take().unwrap();
    let mut mask = photocraft_doc::LayerMask::hide_all();
    mask.surface
        .fill_rect(photocraft_geom::Rect::from_xywh(12, 5, 8, 6), &[1.0]);
    let id = doc.layers[0].id;
    doc.layer_mut(id).unwrap().mask = Some(mask.clone());
    doc.quick_mask = Some(photocraft_doc::AlphaChannel::new(
        "Quick Mask",
        selection.clone(),
    ));
    let (bytes, _) = engine_project::save(&doc, "masked.pp", &Default::default()).unwrap();
    app.open_file("masked.pp", &bytes).unwrap();
    let opened = &app.session.active().unwrap().doc;
    assert!(opened.quick_mask.is_none());
    assert_eq!(
        opened.selection.as_ref().unwrap().content_bounds(),
        selection.content_bounds()
    );
    let image = pixels(&app);
    assert_eq!(image.chunks_exact(4).filter(|p| p[3] == 255).count(), 8 * 6);
    let (saved, _) = engine_project::save(opened, "saved.pp", &Default::default()).unwrap();
    app.open_file("saved.pp", &saved).unwrap();
    let reopened = &app.session.active().unwrap().doc;
    assert_eq!(reopened.layer(id).unwrap().mask, Some(mask));
    assert_eq!(image, pixels(&app));
}

#[test]
fn swatch_library_is_absent_from_saved_workspaces_commands_and_color_pickers() {
    use craft_behavior::dock::{Action, Permissions};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{color_picker_ui, dock, menus};

    let mut app = app();
    let ctx = app.ctx().clone();
    let swatches = "swatches".to_owned();
    let original = app.ui.docking.clone();
    let mut old = (*original).clone();
    old.apply(
        Action::open(swatches.clone(), Some("navigator".into())),
        false,
        |_| Permissions::ALL,
    )
    .unwrap();
    for closed in [false, true] {
        if closed {
            old.apply(Action::close(swatches.clone()), false, |_| Permissions::ALL)
                .unwrap();
        }
        dock::apply(&mut app, &json!({"docking": old}));
        assert_eq!(app.ui.docking.layout(), original.layout());
        assert!(
            !app.ui
                .docking
                .hidden()
                .iter()
                .any(|(id, _)| id == &swatches)
        );
    }
    let rows = menus::menu_rows(&app);
    for id in [
        "window.panel.swatches",
        "swatches.use",
        "swatches.add",
        "swatches.import",
        "swatches.export",
    ] {
        assert!(!rows.iter().any(|row| row.command.id == id));
        assert!(!menus::is_enabled(&app, id));
        assert!(menus::invoke(&mut app, &ctx, id, json!({})).is_err());
    }
    menus::invoke(&mut app, &ctx, "window.panel.color", json!({"show": true})).unwrap();
    app.ui.color_panel.panel.mode = serde_json::from_value(json!("colorWheel")).unwrap();
    let mut h = Harness::builder()
        .with_context(ctx)
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    let panel = h.get_by_role_and_label(Role::TabPanel, "Color");
    assert!(panel.query_all_by_label("Color Wheel").next().is_some());
    assert!(panel.query_by_label("Add to Swatches").is_none());
    for target in ["foreground", "background"] {
        color_picker_ui::open(h.state_mut(), target);
        h.run_steps(5);
        let dialog = h.get_by_role(Role::Dialog);
        assert!(dialog.query_by_label("Add to Swatches").is_none());
        assert!(dialog.query_by_label("Color Swatches").is_none());
        dialog.get_by_role_and_label(Role::Button, "Cancel").click();
        h.run_steps(4);
    }
    let ctx = h.ctx.clone();
    menus::invoke(
        h.state_mut(),
        &ctx,
        "layer.layerStyle.colorOverlay",
        json!({}),
    )
    .unwrap();
    h.run_steps(5);
    h.get_by_role(Role::Dialog)
        .get_by_role(Role::ColorWell)
        .click();
    h.run_steps(5);
    let picker = h.get_by_role_and_label(Role::Dialog, "Color Picker (Layer Style Color)");
    assert!(picker.query_by_label("Add to Swatches").is_none());
    picker.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(4);
    assert!(
        h.query_by_role_and_label(Role::Dialog, "Layer Style")
            .is_some()
    );
}

#[test]
fn minimized_panels_in_saved_layouts_reopen_at_their_original_sizes() {
    use craft_behavior::dock::{Action, Permissions};
    use photocraft_ui_egui::menus::invoke;
    let mut app = app();
    let ctx = app.ctx().clone();
    invoke(
        &mut app,
        &ctx,
        "window.panel.activate",
        json!({"panel": "properties"}),
    )
    .unwrap();
    invoke(
        &mut app,
        &ctx,
        "window.panel.float",
        json!({"panel": "navigator", "x": 110, "y": 80, "width": 310, "height": 250}),
    )
    .unwrap();
    let original = app.ui.docking.clone();
    let mut saved = (*original).clone();
    for panel in ["navigator", "properties", "layers"] {
        saved
            .apply(Action::set_minimized(panel.to_owned(), true), false, |_| {
                Permissions::ALL
            })
            .unwrap();
    }
    // A closed group's return location can also carry a minimized flag from an older build.
    saved
        .apply(Action::close("layers".to_owned()), false, |_| {
            Permissions::ALL
        })
        .unwrap();
    photocraft_ui_egui::dock::apply(&mut app, &json!({"docking": saved}));
    assert!(!app.ui.docking.layout().contains(&"layers".to_owned()));
    invoke(
        &mut app,
        &ctx,
        "window.panel.activate",
        json!({"panel": "layers"}),
    )
    .unwrap();
    assert_eq!(app.ui.docking.layout(), original.layout());
    assert_eq!(app.ui.docking.floated(), original.floated());
    for (id, params) in [
        ("window.panel.minimize", json!({"panel": "navigator"})),
        (
            "window.panel.group",
            json!({"panel": "layers", "operation": "collapse"}),
        ),
        (
            "ui.dock",
            json!({"action": {"SetMinimized": {"panel": "properties", "minimized": true}}}),
        ),
    ] {
        assert!(invoke(&mut app, &ctx, id, params).is_err(), "{id}");
        assert_eq!(app.ui.docking.layout(), original.layout());
    }
}

fn assert_tab_close_geometry(tab: egui::Rect, close: egui::Rect) {
    let top = close.top() - tab.top();
    let bottom = tab.bottom() - close.bottom();
    let right = tab.right() - close.right();
    assert!(
        tab.contains_rect(close)
            && close.center().x > tab.center().x
            && top > 0.
            && (close.width() - close.height()).abs() < 0.1
            && (right - top).abs() < 0.1
            && (right - bottom).abs() < 0.1,
        "tab {tab:?}, close {close:?}, margins {top}/{bottom}/{right}"
    );
}

/// Whether `node` is a title of the in-window menu bar, which shows on Windows and Linux (the menus are in the
/// system menu bar on macOS). Its titles are menu items too, so a check of an open menu's rows leaves them out.
fn in_menu_bar(node: &egui_kittest::Node<'_>) -> bool {
    use egui_kittest::kittest::NodeT;
    node.accesskit_node()
        .parent()
        .is_some_and(|parent| parent.role() == egui::accesskit::Role::MenuBar)
}

/// The accepting button of the unsaved-changes question: Save on macOS and Linux (Moonlighter), Yes on Windows.
const SAVE_ANSWER: &str = if cfg!(any(target_os = "macos", target_os = "linux")) { "Save" } else { "Yes" };

#[test]
fn double_clicking_empty_document_tab_space_opens_file_new() {
    use craft_ui::runtime::windows::WindowHost;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let editor = app();
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .with_step_dt(1. / 60.)
        .build_eframe(move |_| editor);
    h.run_steps(4);
    let strip = h.get_by_role_and_label(Role::TabList, "Documents");
    let tab = strip.get_by_role(Role::Tab).rect();
    let blank = egui::pos2((tab.right() + strip.rect().right()) / 2., tab.center().y);
    assert!(blank.x > tab.right());

    let host = WindowHost::of(&h.ctx);
    for (at, count, opens) in [
        (blank, 1, false),
        (tab.center(), 2, false),
        (blank, 2, true),
    ] {
        host.inject_click(
            egui::ViewportId::ROOT,
            at,
            PointerButton::Primary,
            count,
            Default::default(),
            false,
        );
        h.run_steps(8);
        host.end_injection();
        assert_eq!(
            h.query_by_role_and_label(Role::Button, "OK").is_some(),
            opens
        );
        assert_eq!(h.state().session.documents().len(), 1);
    }
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(4);
    assert_eq!(h.state().session.documents().len(), 2);
    assert!(h.query_by_role_and_label(Role::Button, "OK").is_none());
}

#[test]
fn document_tabs_close_on_the_right() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let mut editor = app();
    let first = editor.session.active().unwrap().doc.name.clone();
    let second = "Retouch.pp";
    editor
        .run(
            "file.new",
            json!({"name": second, "width": 64, "height": 48}),
        )
        .unwrap();
    editor.run("layer.new.layer", json!({})).unwrap();
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1400., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(5);

    for name in [first.as_str(), second] {
        let tab = h
            .query_all_by_role(Role::Tab)
            .find(|n| {
                n.accesskit_node()
                    .label()
                    .is_some_and(|s| s.starts_with(name))
            })
            .unwrap();
        let close = tab.get_by_role(Role::Button);
        assert_tab_close_geometry(tab.rect(), close.rect());
        close.click();
        h.run_steps(4);
        assert_eq!(h.state().session.documents().len(), 1);
        assert_eq!(h.state().session.active().unwrap().doc.name, second);
    }
    assert!(h.query_by_role_and_label(Role::Button, SAVE_ANSWER).is_some());
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Button, "Cancel").is_none());
    assert_eq!(h.state().session.documents().len(), 1);
}

fn document_rect(
    h: &Harness<'_, Box<PhotocraftApp>>,
    role: egui::accesskit::Role,
    name: &str,
) -> egui::Rect {
    use egui_kittest::kittest::{NodeT, Queryable};
    h.query_all_by_role(role)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|s| s.starts_with(name))
        })
        .unwrap_or_else(|| panic!("Missing {role:?} for {name}"))
        .rect()
}

#[test]
fn document_tabs_split_nest_resize_join_and_stay_inside_the_workspace() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let mut editor = app();
    let first = editor.session.active().unwrap().doc.name.clone();
    for name in ["Ink", "Paper"] {
        editor
            .run("file.new", json!({"name":name, "width":64,"height":48}))
            .unwrap();
    }
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1480., 900.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    let tab = |h: &Harness<'_, Box<PhotocraftApp>>, name: &str| {
        document_rect(h, Role::Tab, name).center()
    };
    let canvas =
        |h: &Harness<'_, Box<PhotocraftApp>>, name: &str| document_rect(h, Role::Canvas, name);
    let panes = |h: &Harness<'_, Box<PhotocraftApp>>| {
        h.query_all_by_role_and_label(Role::TabList, "Documents")
            .count()
    };
    let from = tab(&h, "Ink");
    let right = canvas(&h, "Paper").right_center() - egui::vec2(12., 0.);
    drag(&mut h, from, right);
    assert_eq!(
        panes(&h),
        2,
        "dragging a tab to the right directly splits its pane"
    );
    let ink = canvas(&h, "Ink");
    assert!(ink.left() > canvas(&h, "Paper").center().x);
    let from = tab(&h, "Paper");
    drag(&mut h, from, ink.center_bottom() - egui::vec2(0., 12.));
    assert_eq!(panes(&h), 3);
    assert!(canvas(&h, "Paper").top() > canvas(&h, "Ink").center().y);
    let divider = h
        .query_all_by_label("Resize document panes")
        .map(|n| n.rect())
        .find(|r| r.height() > r.width())
        .unwrap();
    let before = canvas(&h, &first);
    drag(
        &mut h,
        divider.center(),
        divider.center() + egui::vec2(48., 0.),
    );
    assert!(canvas(&h, &first).width() > before.width() + 25.);
    let from = tab(&h, "Ink");
    let dest = canvas(&h, &first).center();
    drag(&mut h, from, dest);
    assert_eq!(panes(&h), 2, "merging the last tab collapses its old pane");
    assert!(canvas(&h, "Ink").contains(dest));
    let from = tab(&h, "Paper");
    let inspector = h.get_by_role_and_label(Role::Tab, "Layers").rect().center();
    drag(&mut h, from, inspector);
    assert_eq!(panes(&h), 2);
    assert!(h.state().ui.document_windows.floating.is_empty());
    let from = tab(&h, "Paper");
    let to = tab(&h, "Ink");
    drag(&mut h, from, to);
    assert_eq!(panes(&h), 1, "dropping on another strip joins that group");
    assert_eq!(h.state().session.documents().len(), 3);
}

#[test]
fn previously_floating_documents_reopen_as_editable_workspace_tabs() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let mut editor = app();
    editor
        .run("file.new", json!({"name":"Study","width":80,"height":80}))
        .unwrap();
    editor.sync_views();
    let id = editor.session.active().unwrap().doc.id;
    editor.ui.document_layout = Default::default();
    editor
        .ui
        .document_windows
        .float(
            &id,
            egui::Rect::from_min_size(egui::pos2(80., 80.), egui::vec2(320., 280.)),
        )
        .unwrap();
    let ctx = editor.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    assert!(h.state().ui.document_windows.floating.is_empty());
    assert_eq!(
        h.query_all_by_role_and_label(Role::TabList, "Documents")
            .count(),
        1
    );
    for command in [
        "window.arrange.floatInWindow",
        "window.newWindowForDocument",
    ] {
        assert!(
            photocraft_ui_egui::menus::invoke(h.state_mut(), &ctx, command, json!({})).is_err()
        );
    }
    let from = document_rect(&h, Role::Tab, "Study").center();
    let to = h.state().last_canvas_rect.right_center() - egui::vec2(8., 0.);
    drag(&mut h, from, to);
    let first = h.state().session.documents()[0].doc.name.clone();
    let area = document_rect(&h, Role::Canvas, &first);
    let other_revision = h.state().session.documents()[1].revision;
    key(&mut h, Key::B, Modifiers::NONE);
    drag(&mut h, area.center(), area.center() + egui::vec2(10., 0.));
    assert_eq!(h.state().session.active_index(), Some(0));
    assert!(h.state().session.active().unwrap().is_dirty());
    assert_eq!(h.state().session.documents()[1].revision, other_revision);
    h.state_mut()
        .run("file.new", json!({"name":"Detail","width":32,"height":32}))
        .unwrap();
    h.run_steps(4);
    assert!(document_rect(&h, Role::Canvas, "Detail").contains(area.center()));
    photocraft_ui_egui::menus::invoke(
        h.state_mut(),
        &ctx,
        "window.arrange.consolidateAllToTabs",
        json!({}),
    )
    .unwrap();
    h.run_steps(4);
    assert_eq!(
        h.query_all_by_role_and_label(Role::TabList, "Documents")
            .count(),
        1
    );
}

#[test]
fn a_single_document_stays_docked_on_every_drop() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let editor = app();
    let name = editor.session.active().unwrap().doc.name.clone();
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    let canvas = h.state().last_canvas_rect;
    for to in [
        canvas.center(),
        canvas.left_center() + egui::vec2(8., 0.),
        egui::pos2(10., 10.),
    ] {
        let from = document_rect(&h, Role::Tab, &name).center();
        drag(&mut h, from, to);
        assert!(h.state().ui.document_windows.floating.is_empty());
        assert_eq!(
            h.query_all_by_role_and_label(Role::TabList, "Documents")
                .count(),
            1
        );
        assert_eq!(h.query_all_by_role(Role::Canvas).count(), 1);
    }
}

#[test]
fn crowded_document_tabs_are_reachable_without_an_ellipsis_button() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let mut editor = app();
    for i in 1..=4 {
        editor
            .run(
                "file.new",
                json!({"name": format!("Painting {i}.pp"), "width": 64, "height": 48}),
            )
            .unwrap();
    }
    let mut h = Harness::builder()
        .with_context(editor.ctx().clone())
        .with_size(egui::vec2(760., 720.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    for i in (1..=4).rev() {
        let name = format!("Painting {i}.pp");
        assert_eq!(h.state().session.active().unwrap().doc.name, name);
        let strip = h.get_by_role_and_label(Role::TabList, "Documents");
        assert!(strip.query_all_by_role(Role::Tab).count() < 5);
        assert!(
            strip
                .query_by_role_and_label(Role::Button, "More tabs")
                .is_none()
        );
        let tab = strip
            .query_all_by_role(Role::Tab)
            .find(|node| {
                node.accesskit_node()
                    .label()
                    .is_some_and(|label| label.starts_with(&name))
            })
            .unwrap();
        let at = tab.rect().center();
        h.event(Event::PointerMoved(at));
        h.step();
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0., 1.),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(3);
    }
    assert_eq!(h.state().session.active_index(), Some(0));
}

#[test]
fn panel_tabs_close_on_the_right_and_remember_their_own_button_visibility() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::{dock, menus};

    let editor = app();
    let ctx = editor.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(6);
    let check_close_button = |h: &Harness<'_, Box<PhotocraftApp>>, name: &str| {
        let tab = h.get_by_role_and_label(Role::Tab, name).rect();
        let close = h
            .get_by_role_and_label(Role::Button, &format!("Close {name}"))
            .rect();
        assert_tab_close_geometry(tab, close);
    };
    for name in ["Navigator", "History", "Properties", "Layers"] {
        check_close_button(&h, name);
    }
    h.get_by_role_and_label(Role::Button, "Close Properties")
        .click();
    h.run_steps(5);
    assert!(h.query_by_role_and_label(Role::Tab, "Properties").is_none());
    assert!(h.query_by_role_and_label(Role::Tab, "History").is_some());
    menus::invoke(
        h.state_mut(),
        &ctx,
        "window.panel.activate",
        json!({"panel": "properties"}),
    )
    .unwrap();
    menus::invoke(
        h.state_mut(),
        &ctx,
        "window.panel.activate",
        json!({"panel": "history"}),
    )
    .unwrap();
    h.run_steps(3);
    let tab_menu = |h: &mut Harness<'_, Box<PhotocraftApp>>, name: &str, toggle: &str| {
        h.get_by_role_and_label(Role::Tab, name).hover();
        h.run_steps(2);
        h.get_by_role_and_label(Role::Tab, name).click_secondary();
        h.run_steps(5);
        let labels: Vec<_> = h
            .query_all_by_role(Role::MenuItem)
            .filter(|row| !in_menu_bar(row))
            .filter_map(|row| row.accesskit_node().label())
            .collect();
        assert_eq!(
            labels,
            ["Float", "Close", toggle],
            "{name} tab at {:?}",
            h.get_by_role_and_label(Role::Tab, name).rect()
        );
    };
    tab_menu(&mut h, "Navigator", "Hide Close Button");
    h.key_press(Key::Escape);
    h.run_steps(3);
    tab_menu(&mut h, "Properties", "Hide Close Button");
    h.get_by_label("Hide Close Button").click();
    h.run_steps(5);
    assert!(
        h.query_by_role_and_label(Role::Button, "Close Properties")
            .is_none()
    );
    assert!(h.query_by_role_and_label(Role::Tab, "Properties").is_some());
    assert!(
        h.query_by_role_and_label(Role::Button, "Close History")
            .is_some()
    );

    assert!(
        h.query_all_by_role(Role::MenuItem)
            .all(|row| in_menu_bar(&row)),
        "choosing the toggle dismisses the menu"
    );
    let saved = dock::snapshot(h.state());
    let mut restored = app();
    dock::apply(&mut restored, &saved);
    assert!(
        restored
            .ui
            .panels
            .hidden_tab_close_buttons
            .contains("properties")
    );
    assert!(
        !restored
            .ui
            .panels
            .hidden_tab_close_buttons
            .contains("history")
    );

    tab_menu(&mut h, "Properties", "Show Close Button");
    h.get_by_role_and_label(Role::MenuItem, "Float").click();
    h.run_steps(5);
    let layout = h.state().ui.docking.layout();
    assert_eq!(layout.floating.len(), 1);
    assert!(
        layout.floating[0]
            .panels()
            .map(String::as_str)
            .eq(["properties"])
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "Close Properties")
            .is_none()
    );
    assert!(h.query_by_role_and_label(Role::Button, "Close").is_some());
    assert!(
        h.query_by_role_and_label(Role::Button, "Panel Menu")
            .is_none()
    );
    tab_menu(&mut h, "Properties", "Show Close Button");
    h.get_by_label("Show Close Button").click();
    h.run_steps(5);
    check_close_button(&h, "Properties");
    tab_menu(&mut h, "Properties", "Hide Close Button");
    h.get_by_role_and_label(Role::MenuItem, "Close").click();
    h.run_steps(5);
    assert!(
        !h.state()
            .ui
            .docking
            .layout()
            .contains(&"properties".to_owned())
    );
    assert!(h.query_by_role_and_label(Role::Tab, "History").is_some());
    menus::invoke(
        h.state_mut(),
        &ctx,
        "window.panel.activate",
        json!({"panel": "properties"}),
    )
    .unwrap();
    h.run_steps(5);
    assert!(
        h.query_by_role_and_label(Role::Button, "Close Properties")
            .is_some()
    );
}

#[test]
fn panel_tabs_dock_around_the_entire_document_area() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    for side in ["left", "right", "top", "bottom"] {
        let mut editor = app();
        editor
            .run("file.new", json!({"name":"Ink", "width":64, "height":48}))
            .unwrap();
        let mut h = Harness::builder()
            .with_context(editor.ctx().clone())
            .with_size(egui::vec2(1380., 900.))
            .build_eframe(move |_| editor);
        h.run_steps(5);
        let from = document_rect(&h, Role::Tab, "Ink").center();
        let canvas = h.state().last_canvas_rect;
        drag(&mut h, from, canvas.right_center() - egui::vec2(12., 0.));
        let canvases = |h: &Harness<'_, Box<PhotocraftApp>>| {
            h.query_all_by_role(Role::Canvas)
                .map(|n| n.rect())
                .reduce(egui::Rect::union)
                .unwrap()
        };
        let before = canvases(&h);
        let to = match side {
            "left" => before.left_center() + egui::vec2(12., 0.),
            "right" => before.right_center() - egui::vec2(12., 0.),
            "top" => before.center_top() + egui::vec2(0., 8.),
            _ => before.center_bottom() - egui::vec2(0., 8.),
        };
        let from = h
            .get_by_role_and_label(Role::Tab, "History")
            .rect()
            .center();
        drag(&mut h, from, to);
        assert!(h.state().ui.docking.layout().floating.is_empty(), "{side}");
        assert_eq!(h.query_all_by_role(Role::Canvas).count(), 2);
        let after = canvases(&h);
        let status = h.get_by_role_and_label(Role::Status, "Status");
        let footer = status.rect();
        let zoom = status
            .get_by_role_and_label(Role::SpinButton, "Zoom")
            .rect();
        assert!(
            (footer.left() - after.left()).abs() <= 1.
                && (zoom.left() - after.left()).abs() <= 1.
                && (footer.right() - after.right()).abs() <= 1.
                && (footer.top() - after.bottom()).abs() <= 1.,
            "{side}: footer {footer:?}, zoom {zoom:?}, document panes {after:?}"
        );
        let history = h
            .get_by_role_and_label(Role::Tab, "History")
            .rect()
            .center();
        assert!(
            match side {
                "left" => history.x < after.left() && after.left() > before.left(),
                "right" => history.x > after.right() && after.right() < before.right(),
                "top" => history.y < after.top() && after.top() > before.top(),
                _ => history.y > footer.bottom() && after.bottom() < before.bottom(),
            },
            "{side}: {history:?}, {before:?} -> {after:?}"
        );
    }
}

#[test]
fn dragging_the_dock_moves_only_the_named_tab() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let tab = |h: &Harness<'_, Box<PhotocraftApp>>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == Role::Tab)
            .unwrap_or_else(|| panic!("Missing panel tab {name}"))
            .rect()
    };
    assert!(h.query_all_by_label("Move tab group").next().is_none());
    assert!(
        h.query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .all(|name| !name.starts_with("Move panel column"))
    );
    let navigator = tab(&h, "Navigator");
    assert!(
        h.query_by_role_and_label(Role::Button, "Panel Menu")
            .is_none()
    );
    let group = h.get_by_role_and_label(Role::TabPanel, "Navigator").rect();
    let empty_header = egui::pos2(
        (navigator.right() + group.right()) / 2.,
        navigator.center().y,
    );
    let original = h.state().ui.docking.clone();
    let host = craft_ui::runtime::windows::WindowHost::of(&h.ctx);
    host.inject_click(
        egui::ViewportId::ROOT,
        empty_header,
        PointerButton::Primary,
        2,
        Default::default(),
        false,
    );
    h.run_steps(8);
    host.end_injection();
    assert_eq!(
        h.state().ui.docking.layout(),
        original.layout(),
        "Double-clicking the blank Navigator header changed the layout"
    );
    let edge = h
        .query_all_by_label("Resize panels")
        .map(|node| node.rect())
        .filter(|r| r.height() > r.width() && r.center().x > h.state().last_canvas_rect.center().x)
        .max_by(|a, b| a.center().x.total_cmp(&b.center().x))
        .expect("the dock edge is resizable");
    let width = |app: &PhotocraftApp| {
        let layout = app.ui.docking.layout();
        let place = layout.place(&"history".to_owned()).unwrap();
        layout.column(&place).unwrap().width.unwrap()
    };
    let old_width = width(h.state());
    drag(&mut h, edge.center(), edge.center() - egui::vec2(42., 0.));
    assert!(
        width(h.state()) > old_width + 20.,
        "Dragging the inner edge should widen the dock"
    );
    let properties = tab(&h, "Properties");
    let canvas = h.state().last_canvas_rect.center();
    let original = h.state().ui.docking.clone();
    drag(
        &mut h,
        properties.right_center() + egui::vec2(22., 0.),
        canvas,
    );
    assert_eq!(
        h.state().ui.docking.layout(),
        original.layout(),
        "Dragging empty tab-strip space moved the dock"
    );

    let ctx = h.ctx.clone();
    for (id, params) in [
        (
            "window.panel.float",
            json!({"panel":"history","group":true}),
        ),
        (
            "window.panel.float",
            json!({"panel":"navigator","column":true}),
        ),
        (
            "window.panel.group",
            json!({"panel":"history","operation":"move","anchor":"layers"}),
        ),
        (
            "ui.dock",
            json!({"action":{"MoveGroup":{"panel":"history","to":{"Float":{"rect":[100,100,300,400]}}}}}),
        ),
    ] {
        let error = photocraft_ui_egui::menus::invoke(h.state_mut(), &ctx, id, params).unwrap_err();
        assert!(error.contains("Move one panel at a time"), "{id}: {error}");
        assert_eq!(h.state().ui.docking.layout(), original.layout());
    }

    let history = tab(&h, "History").center();
    drag(&mut h, history, canvas);
    let layout = h.state().ui.docking.layout();
    assert_eq!(layout.floating.len(), 1);
    assert_eq!(
        layout.floating[0]
            .panels()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["history"]
    );
    let place = layout.place(&"properties".to_owned()).unwrap();
    assert_eq!(layout.group(&place).unwrap().panels, ["properties"]);
    assert_eq!(layout.column(&place).unwrap().groups.len(), 3);

    let history = tab(&h, "History").center();
    let properties = h
        .get_by_role_and_label(Role::TabPanel, "Properties")
        .rect()
        .center();
    drag(&mut h, history, properties);
    let layout = h.state().ui.docking.layout();
    assert!(
        layout.floating.is_empty(),
        "The individual tab should dock again"
    );
    let place = layout.place(&"properties".to_owned()).unwrap();
    assert_eq!(layout.group(&place).unwrap().panels.len(), 2);
    assert!(
        layout
            .group(&place)
            .unwrap()
            .panels
            .iter()
            .any(|p| p == "history")
    );
    h.get_by_role_and_label(Role::Tab, "History")
        .click_secondary();
    h.run_steps(5);
    let labels: Vec<_> = h
        .query_all_by_role(Role::MenuItem)
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert!(
        h.query_all_by_label("Float").next().is_some(),
        "Expected the panel menu, found {labels:?}"
    );
    for label in [
        "Minimize",
        "Float Tab Group",
        "Move Group Up",
        "Move Group Down",
    ] {
        assert!(h.query_all_by_label(label).next().is_none(), "{label}");
    }
}

#[test]
fn a_floating_window_with_two_panels_can_only_redock_one_tab_at_a_time() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::menus::invoke;

    let mut app = app();
    let ctx = app.ctx().clone();
    invoke(
        &mut app,
        &ctx,
        "window.panel.float",
        json!({"panel":"history","x":220,"y":180,"width":320,"height":260}),
    )
    .unwrap();
    invoke(
        &mut app,
        &ctx,
        "window.panel.move",
        json!({"panel":"properties","anchor":"history"}),
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(8);
    let before = h.state().ui.docking.layout().floating[0].rect;
    let from = egui::pos2(before.center().x, before.top() + 10.);
    let layers = h
        .query_all_by_label("Layers")
        .find(|n| n.accesskit_node().role() == Role::Tab)
        .unwrap()
        .rect()
        .center();
    drag(&mut h, from, layers);
    let layout = h.state().ui.docking.layout();
    assert_eq!(layout.floating.len(), 1);
    assert_eq!(layout.floating[0].panels().count(), 2);
    assert_ne!(
        layout.floating[0].rect.min, before.min,
        "The title bar should reposition its existing window"
    );
    invoke(
        h.state_mut(),
        &ctx,
        "window.panel.dock",
        json!({"panel":"properties","anchor":"layers"}),
    )
    .unwrap();
    let layout = h.state().ui.docking.layout();
    assert_eq!(
        layout.floating[0]
            .panels()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["history"]
    );
    let place = layout.place(&"layers".to_string()).unwrap();
    assert_eq!(
        layout.group(&place).unwrap().panels,
        ["layers", "properties"]
    );
}

#[test]
fn shape_tools_draw_separate_layers_with_legacy_path_settings() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.run("file.new", json!({"width":320,"height":200}))
        .unwrap();
    *app.ui.tool_options = serde_json::from_value(json!({
        "shape_mode": "path", "shape_path_op": "subtract"
    }))
    .unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    let mut previous = None;
    for (tool, offset) in [
        (Tool::Rectangle, egui::vec2(-35., -25.)),
        (Tool::EllipseShape, egui::vec2(-10., -45.)),
        (Tool::Line, egui::vec2(-45., 5.)),
    ] {
        h.state_mut().ui.tool = tool;
        h.run_steps(6);
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .find(|bar| bar.query_all_by_label("Align Edges").next().is_some())
            .expect("shape options bar");
        for label in ["Path operations", "Path alignment", "Path arrangement"] {
            assert!(bar.query_by_label(label).is_none(), "{tool:?}: {label}");
        }
        for paint in ["Fill", "Stroke"] {
            assert!(
                bar.query_by_role_and_label(Role::ColorWell, paint)
                    .is_some()
            );
            assert!(bar.query_by_role_and_label(Role::CheckBox, paint).is_none());
        }
        let count = h.state().session.active().unwrap().doc.layer_count();
        let start = h.state().last_canvas_rect.center() + offset;
        drag(&mut h, start, start + egui::vec2(50., 42.));
        let st = h.state().session.active().unwrap();
        assert_eq!(st.doc.layer_count(), count + 1, "{tool:?}");
        assert!(st.doc.work_path.is_none());
        if let Some((id, ref original)) = previous {
            assert!(
                matches!(&st.doc.layer(id).unwrap().content, LayerContent::Shape(s) if &s.path == original)
            );
        }
        let id = st.active_layer.unwrap();
        let LayerContent::Shape(shape) = &st.doc.layer(id).unwrap().content else {
            panic!("expected a new {tool:?} layer");
        };
        previous = Some((id, shape.path.clone()));
    }
}

#[test]
fn line_toolbar_edits_the_drawn_layer_and_follows_layer_selection() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_doc::{LayerId, LiveShape};
    use photocraft_ui_egui::Tool;

    type Editor = Harness<'static, Box<PhotocraftApp>>;
    fn set_number(h: &mut Editor, label: &str, value: &str) {
        h.get_by_role_and_label(Role::SpinButton, label).click();
        h.run_steps(1);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text(value.into()));
        h.run_steps(1);
        h.key_press(Key::Tab);
        h.run_steps(3);
    }
    fn number(h: &Editor, label: &str) -> f64 {
        h.get_by_role_and_label(Role::SpinButton, label)
            .value()
            .unwrap()
            .trim_end_matches("px")
            .trim()
            .parse()
            .unwrap()
    }
    fn live(h: &Editor, id: LayerId) -> LiveShape {
        let layer = h.state().session.active().unwrap().doc.layer(id).unwrap();
        let LayerContent::Shape(shape) = &layer.content else {
            panic!("expected a shape layer")
        };
        shape.live.clone().unwrap()
    }
    let mut app = app();
    app.ui.tool = Tool::Line;
    let raster = app.session.active().unwrap().active_layer.unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1600., 850.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    let center = h.state().last_canvas_rect.center();
    drag(
        &mut h,
        center - egui::vec2(20., 0.),
        center + egui::vec2(20., 0.),
    );
    let state = h.state().session.active().unwrap();
    let id = state.active_layer.unwrap();
    let steps = state.history.past_len();
    let count = state.doc.layer_count();
    let initial = live(&h, id);
    let initial_pixels = pixels(h.state());
    let LiveShape::ArrowLine { from, to, .. } = initial else {
        panic!("expected a drawn line")
    };
    set_number(&mut h, "Weight", "3");
    let thicker = live(&h, id);
    assert!(
        matches!(thicker, LiveShape::ArrowLine { from: a, to: b, weight: 3., .. } if (a, b) == (from, to))
    );
    let thicker_pixels = pixels(h.state());
    assert_ne!(thicker_pixels, initial_pixels);

    h.get_by_role_and_label(Role::Button, "Arrowheads").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "End").click();
    h.run_steps(3);
    set_number(&mut h, "Width", "12");
    set_number(&mut h, "Length", "8");
    set_number(&mut h, "Concavity", "25");
    let arrow = live(&h, id);
    assert!(matches!(arrow, LiveShape::ArrowLine {
        from: a, to: b, weight: 3., start: false, end: true, width: 12., length: 8., concavity: 25.
    } if (a, b) == (from, to)));
    let state = h.state().session.active().unwrap();
    assert_eq!(state.doc.layer_count(), count);
    assert_eq!(state.history.past_len(), steps + 5);
    assert_ne!(pixels(h.state()), thicker_pixels);
    h.key_press(Key::Escape);
    h.run_steps(3);
    for _ in 0..5 {
        h.state_mut().session.undo();
    }
    h.run_steps(3);
    assert_eq!(live(&h, id), initial);
    assert_eq!(number(&h, "Weight"), 1.);
    assert_eq!(pixels(h.state()), initial_pixels);
    for _ in 0..5 {
        h.state_mut().session.redo();
    }
    h.run_steps(3);
    assert_eq!(live(&h, id), arrow);

    let length = number(&h, "W:");
    assert_eq!(number(&h, "H:"), 12.);
    h.get_by_role_and_label(Role::Button, "Maintain aspect ratio")
        .click();
    h.run_steps(2);
    set_number(&mut h, "H:", "24");
    assert_eq!(number(&h, "W:"), length * 2.);
    assert_eq!(number(&h, "Weight"), 6.);
    h.state_mut().session.undo();
    h.run_steps(2);
    assert_eq!(live(&h, id), arrow);

    h.state_mut()
        .run("layer.select", json!({"layer": raster.0}))
        .unwrap();
    h.run_steps(3);
    set_number(&mut h, "Weight", "7");
    assert_eq!(live(&h, id), arrow);
    drag(
        &mut h,
        center - egui::vec2(18., 10.),
        center + egui::vec2(18., 10.),
    );
    let second = h.state().session.active().unwrap().active_layer.unwrap();
    assert_ne!(second, id);
    assert!(matches!(
        live(&h, second),
        LiveShape::ArrowLine {
            weight: 7.,
            end: true,
            ..
        }
    ));
    h.state_mut()
        .run("layer.select", json!({"layer": id.0}))
        .unwrap();
    h.run_steps(3);
    assert_eq!(number(&h, "Weight"), 3.);
    h.get_by_role_and_label(Role::Button, "Arrowheads").click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_role_and_label(Role::CheckBox, "End")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    h.get_by_role_and_label(Role::CheckBox, "End").click();
    h.run_steps(3);
    assert!(matches!(
        live(&h, id),
        LiveShape::ArrowLine { end: false, .. }
    ));
    assert!(matches!(
        live(&h, second),
        LiveShape::ArrowLine { end: true, .. }
    ));
}

#[test]
fn line_toolbar_preserves_legacy_and_scaled_arrow_geometry() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_doc::LiveShape;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::Line;
    app.ui.tool_options.arrow_end = true;
    app.run(
        "shape.create",
        json!({"kind":"line","from":[8,24],"to":[48,24],"weight":4}),
    )
    .unwrap();
    let id = app.session.active().unwrap().active_layer.unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1600., 850.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    h.get_by_role_and_label(Role::Button, "Arrowheads").click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_role_and_label(Role::CheckBox, "End")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    h.get_by_role_and_label(Role::CheckBox, "Start").click();
    h.run_steps(3);
    let geometry = |app: &PhotocraftApp| {
        let LayerContent::Shape(shape) =
            &app.session.active().unwrap().doc.layer(id).unwrap().content
        else {
            panic!("expected a line")
        };
        shape.live.clone().unwrap()
    };
    assert!(matches!(
        geometry(h.state()),
        LiveShape::ArrowLine {
            start: true,
            end: false,
            weight: 4.,
            width: 5.,
            length: 10.,
            ..
        }
    ));
    h.state_mut()
        .run("shape.edit", json!({"layer":id.0,"arrowWidth":3000}))
        .unwrap();
    h.state_mut()
        .run(
            "shape.edit",
            json!({"layer":id.0,"transform":[1.,0.,0.,2.,0.,0.]}),
        )
        .unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "Start").click();
    h.run_steps(3);
    assert!(matches!(
        geometry(h.state()),
        LiveShape::ArrowLine {
            start: false,
            end: false,
            weight: 8.,
            width: 6000.,
            ..
        }
    ));
    h.state_mut()
        .run("layer.lockLayers", json!({"all":true}))
        .unwrap();
    h.run_steps(3);
    assert!(
        h.get_by_role_and_label(Role::Button, "Arrowheads")
            .accesskit_node()
            .is_disabled()
    );
    for label in ["Weight", "W:", "H:"] {
        assert!(
            h.get_by_role_and_label(Role::SpinButton, label)
                .accesskit_node()
                .is_disabled(),
            "{label}"
        );
    }
}

#[test]
fn shape_toolbar_popups_toggle_fill_and_stroke_independently() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::Tool;

    fn shape(app: &PhotocraftApp) -> &photocraft_doc::ShapeLayer {
        let state = app.session.active().unwrap();
        let layer = state.doc.layer(state.active_layer.unwrap()).unwrap();
        let LayerContent::Shape(shape) = &layer.content else {
            panic!("expected a shape")
        };
        shape
    }

    let mut app = app();
    let foreground = [0.25, 0.5, 0.0, 0.75];
    let background = [0.75, 0.0, 0.5, 0.5];
    let solid = |[r, g, b, a]: [f32; 4]| {
        photocraft_doc::Fill::Solid(photocraft_color::Color::rgba(r, g, b, a))
    };
    app.run(
        "shape.create",
        json!({
            "kind": "rect", "rect": [4, 4, 48, 32], "fill": "#409aca",
            "stroke": {"color": "#ffffff", "width": 3}
        }),
    )
    .unwrap();
    app.ui.tool = Tool::Rectangle;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    for paint in ["Fill", "Stroke"] {
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .find(|bar| {
                bar.query_by_role_and_label(Role::ColorWell, paint)
                    .is_some()
            })
            .expect("shape options bar");
        bar.get_by_role_and_label(Role::ColorWell, paint).click();
        h.run_steps(3);
        let choices = h
            .query_all_by_role(Role::RadioGroup)
            .find(|group| {
                group
                    .query_by_role_and_label(Role::RadioButton, "No Color")
                    .is_some()
            })
            .expect("paint choices");
        let labels: Vec<_> = choices
            .query_all_by_role(Role::RadioButton)
            .filter_map(|node| node.accesskit_node().label())
            .collect();
        assert_eq!(
            labels,
            ["No Color", "Foreground", "Background", "Solid", "Gradient"]
        );
        assert!(
            h.query_by_role_and_label(Role::Button, "Color Picker…")
                .is_none()
        );
        let pick = |h: &mut Harness<'_, Box<PhotocraftApp>>, choice| {
            h.get_by_role_and_label(Role::RadioButton, choice).click();
            h.run_steps(4);
        };
        pick(&mut h, "No Color");
        assert_eq!(shape(h.state()).fill.is_some(), paint != "Fill");
        assert_eq!(shape(h.state()).stroke.is_some(), paint != "Stroke");
        pick(&mut h, "Solid");
        assert!(h.query_by_label("Swatches").is_none());
        h.get_by_role_and_label(Role::TextInput, "Hex color")
            .click();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Paste("12abef".into()));
        h.key_press(Key::Enter);
        h.run_steps(3);
        let selected = shape(h.state());
        let color = if paint == "Fill" {
            selected.fill.as_ref()
        } else {
            selected.stroke.as_ref().map(|s| &s.paint)
        };
        assert_eq!(
            color,
            Some(&solid([18. / 255., 171. / 255., 239. / 255., 1.]))
        );
        pick(&mut h, "Gradient");
        h.state_mut()
            .run(
                "tools.setColors",
                json!({"foreground": foreground, "background": background}),
            )
            .unwrap();
        h.run_steps(3);
        let mut swatches = [("Foreground", foreground), ("Background", background)];
        if paint == "Stroke" {
            swatches.reverse();
            pick(&mut h, "No Color");
        }
        for (choice, expected) in swatches {
            pick(&mut h, choice);
            let selected = shape(h.state());
            let color = if paint == "Fill" {
                selected.fill.as_ref()
            } else {
                selected.stroke.as_ref().map(|s| &s.paint)
            };
            assert_eq!(color, Some(&solid(expected)));
            assert_eq!(h.state().session.tools.foreground, foreground);
            assert_eq!(h.state().session.tools.background, background);
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
    let count = h.state().session.active().unwrap().doc.layer_count();
    let center = h.state().last_canvas_rect.center();
    drag(&mut h, center, center + egui::vec2(18., 12.));
    assert_eq!(
        h.state().session.active().unwrap().doc.layer_count(),
        count + 1
    );
    assert_eq!(shape(h.state()).fill, Some(solid(background)));
    assert_eq!(
        shape(h.state()).stroke.as_ref().unwrap().paint,
        solid(foreground)
    );
}

#[test]
fn shape_color_pickers_follow_a_held_mouse() {
    use craft_ui::runtime::windows::{Released, WindowHost};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.run(
        "shape.create",
        json!({"rect":[4,4,48,32],"fill":"#339966","stroke":{"color":"#884422","width":3}}),
    )
    .unwrap();
    app.ui.tool = Tool::Rectangle;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .with_step_dt(1. / 60.)
        .build_eframe(move |_| app);
    h.run_steps(6);
    let host = WindowHost::of(&h.ctx);
    let viewport = egui::ViewportId::ROOT;
    for (paint, control) in [
        ("Fill", "Saturation and brightness"),
        ("Stroke", "Saturation and brightness"),
        ("Fill", "Hue"),
        ("Stroke", "Hue"),
    ] {
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .find(|bar| {
                bar.query_by_role_and_label(Role::ColorWell, paint)
                    .is_some()
            })
            .expect("shape options bar");
        bar.get_by_role_and_label(Role::ColorWell, paint).click();
        h.run_steps(6);
        let color = |app: &PhotocraftApp| {
            let st = app.session.active().unwrap();
            let layer = st.doc.layer(st.active_layer.unwrap()).unwrap();
            let LayerContent::Shape(shape) = &layer.content else {
                panic!("expected a shape");
            };
            if paint == "Fill" {
                shape.fill.clone()
            } else {
                shape.stroke.as_ref().map(|s| s.paint.clone())
            }
        };
        let rect = h.query_all_by_label(control).next().expect(control).rect();
        let positions =
            [(0.2, 0.7), (0.5, 0.45), (0.82, 0.2)].map(|(x, y)| rect.lerp_inside(egui::vec2(x, y)));
        let start = color(h.state());
        let before = h.state().session.active().unwrap().history.past_len();
        let mut last = start.clone();
        for (step, pos) in positions.into_iter().enumerate() {
            if step == 0 {
                host.inject_click(
                    viewport,
                    pos,
                    PointerButton::Primary,
                    1,
                    Default::default(),
                    true,
                );
            } else {
                host.inject_move(viewport, pos, Default::default(), 0.);
            }
            h.run_steps(4);
            let current = color(h.state());
            assert_ne!(current, last, "{paint} {control} at drag step {step}");
            last = current;
        }
        host.inject_release(
            viewport,
            Some(positions[2]),
            Released::Button(PointerButton::Primary),
        );
        h.run_steps(3);
        host.end_injection();
        assert_eq!(color(h.state()), last);
        assert_eq!(
            h.state().session.active().unwrap().history.past_len(),
            before + 1
        );
        h.key_press(Key::Escape);
        h.run_steps(3);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(color(h.state()), start);
        h.run_steps(3);
    }
}

#[test]
fn layer_eye_draws_distinct_icons_after_toggling_and_undo() {
    use egui_kittest::kittest::Queryable;

    let mut app = app();
    app.run("edit.fill", json!({"color":"#57ae99"})).unwrap();
    let state = app.session.active().unwrap();
    let id = state.active_layer.unwrap();
    let label = format!("Visibility {}", state.doc.layer(id).unwrap().name);
    let painted = pixels(&app);
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    let eye = |h: &Harness<'_, Box<PhotocraftApp>>| {
        let cell = h.get_by_label(&label).rect();
        let frame = h.output();
        h.ctx
            .tessellate(frame.shapes.clone(), frame.pixels_per_point)
            .iter()
            .find_map(|item| {
                let egui::epaint::Primitive::Mesh(mesh) = &item.primitive else {
                    return None;
                };
                let area = cell.intersect(item.clip_rect);
                (mesh.texture_id != egui::TextureId::default()
                    && mesh.indices.chunks_exact(3).any(|tri| {
                        tri.iter()
                            .all(|&i| area.contains(mesh.vertices[i as usize].pos))
                    }))
                .then_some(mesh.texture_id)
            })
            .expect("the visibility cell paints an icon")
    };
    let open = eye(&h);
    h.get_by_label(&label).click();
    h.run_steps(3);
    let closed = eye(&h);
    assert_ne!(open, closed);
    assert!(pixels(h.state()).chunks_exact(4).all(|p| p[3] == 0));
    h.event(Event::PointerMoved(h.state().last_canvas_rect.center()));
    h.run_steps(3);
    assert_eq!(eye(&h), closed, "the closed eye stays visible at rest");
    h.get_by_label(&label).click();
    h.run_steps(3);
    assert_eq!(eye(&h), open);
    assert_eq!(pixels(h.state()), painted);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(eye(&h), closed);
}

#[test]
fn rasterize_shape_from_menus_preserves_pixels_and_undo() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, menus};

    fn layer(app: &PhotocraftApp, id: photocraft_doc::LayerId) -> &photocraft_doc::Layer {
        app.session.active().unwrap().doc.layer(id).unwrap()
    }

    let mut app = app();
    let pixel = app.session.active().unwrap().active_layer.unwrap();
    let mut create = |kind: &str, name: &str, rect, color: &str| {
        app.run(
            "shape.create",
            json!({"kind":kind,"name":name,"rect":rect,"fill":color}),
        )
        .unwrap();
        app.session.active().unwrap().active_layer.unwrap()
    };
    let corner = create("rect", "Corner", [1, 1, 5, 5], "#ff6600");
    let badge = create("ellipse", "Badge", [8, 3, 52, 43], "#409aca");
    app.run(
        "layer.layerStyle.dropShadow",
        json!({"distance":2,"size":2}),
    )
    .unwrap();
    app.ui.tool = Tool::EllipseShape;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let before = pixels(h.state());
    assert!(before.chunks_exact(4).any(|p| p[3] == 255));
    let original = layer(h.state(), badge).clone();
    let rasterize_menu = |app: &PhotocraftApp| {
        menus::menu_rows(app)
            .into_iter()
            .find(|r| r.command.id == "layer.rasterize.layer")
            .unwrap()
    };
    let secondary = |h: &mut Harness<'_, Box<PhotocraftApp>>, pos| {
        h.event(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.run_steps(1);
        }
        h.run_steps(4);
    };
    for (route, tool) in [
        ("Layer menu", Tool::Move),
        ("layer row", Tool::Move),
        ("thumbnail", Tool::Move),
        ("canvas", Tool::Rectangle),
        ("canvas", Tool::EllipseShape),
        ("canvas", Tool::Line),
    ] {
        h.state_mut().ui.tool = tool;
        let command = rasterize_menu(h.state());
        assert_eq!(command.path, ["Layer"]);
        assert_eq!(command.label, "Rasterize");
        assert!(command.enabled);
        if route == "Layer menu" {
            let ctx = h.state().ctx().clone();
            menus::invoke(h.state_mut(), &ctx, &command.command.id, json!({})).unwrap();
        } else {
            if route == "canvas" {
                h.state_mut()
                    .run("select.deselectLayers", json!({}))
                    .unwrap();
            } else {
                h.state_mut()
                    .run("layer.select", json!({"layer":pixel.0}))
                    .unwrap();
            }
            h.run_steps(5);
            assert!(!rasterize_menu(h.state()).enabled);
            let pos = if route == "canvas" {
                h.state().last_canvas_rect.center()
            } else {
                let layers = h.get_by_role_and_label(Role::TabPanel, "Layers");
                let name = layers.get_by_role_and_label(Role::TreeItem, "Badge").rect();
                if route == "thumbnail" {
                    let eye = layers.get_by_label("Visibility Badge").rect();
                    egui::pos2(eye.right() + 16., name.center().y)
                } else {
                    name.center()
                }
            };
            secondary(&mut h, pos);
            if route == "thumbnail" {
                assert!(h.query_all_by_label("Select Pixels").next().is_some());
            }
            h.get_by_role_and_label(Role::MenuItem, "Rasterize Layer")
                .click();
        }
        h.run_steps(6);
        let st = h.state().session.active().unwrap();
        assert_eq!(st.active_layer, Some(badge), "{route}");
        let rasterized = st.doc.layer(badge).unwrap();
        assert!(
            matches!(rasterized.content, LayerContent::Raster(_)),
            "{route}"
        );
        assert_eq!(rasterized.effects, original.effects);
        assert!(matches!(
            st.doc.layer(corner).unwrap().content,
            LayerContent::Shape(_)
        ));
        assert!(pixels(h.state()) == before, "{route} changed the image");
        assert!(!rasterize_menu(h.state()).enabled);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(5);
        assert_eq!(layer(h.state(), badge).content, original.content);
    }

    h.state_mut()
        .run("layer.select", json!({"layers":[corner.0,badge.0,pixel.0]}))
        .unwrap();
    h.run_steps(5);
    let layers = h.get_by_role_and_label(Role::TabPanel, "Layers");
    layers
        .get_by_role_and_label(Role::TreeItem, "Corner")
        .click_secondary();
    h.run_steps(5);
    h.get_by_role_and_label(Role::MenuItem, "Rasterize Layers")
        .click();
    h.run_steps(5);
    for id in [corner, badge] {
        assert!(matches!(
            layer(h.state(), id).content,
            LayerContent::Raster(_)
        ));
    }
    assert!(pixels(h.state()) == before);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    for id in [corner, badge] {
        assert!(matches!(
            layer(h.state(), id).content,
            LayerContent::Shape(_)
        ));
    }
}

#[test]
fn layer_menu_rasterizes_text_and_mixed_selections_in_one_step() {
    use craft_ui::runtime::commands::{FireSource, fire};
    use photocraft_ui_egui::menus;

    let mut app = app();
    let pixel = app.session.active().unwrap().active_layer.unwrap();
    app.run(
        "shape.create",
        json!({"kind":"rect","rect":[1,1,8,8],"fill":"#ff6600"}),
    )
    .unwrap();
    let shape = app.session.active().unwrap().active_layer.unwrap();
    app.run("type.create", json!({"text":"Ink","x":12,"y":26,"size":16}))
        .unwrap();
    let text = app.session.active().unwrap().active_layer.unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .build_eframe(move |_| app);
    let ctx = h.ctx.clone();
    let before = pixels(h.state());
    for selected in [vec![text.0], vec![text.0, shape.0, pixel.0]] {
        h.state_mut()
            .run("layer.select", json!({"layers":selected}))
            .unwrap();
        h.run_steps(3);
        let model = menus::model(h.state_mut(), &ctx);
        assert!(
            model
                .rows()
                .iter()
                .all(|r| r.path != ["Layer", "Rasterize"])
        );
        let item = model
            .rows()
            .iter()
            .find(|r| r.path == ["Layer"] && r.label == "Rasterize")
            .unwrap();
        assert!(item.enabled);
        assert!(fire(&ctx, item.command.clone(), FireSource::Menu));
        h.run_steps(3);
        let doc = &h.state().session.active().unwrap().doc;
        assert!(matches!(
            doc.layer(text).unwrap().content,
            LayerContent::Raster(_)
        ));
        assert_eq!(
            matches!(doc.layer(shape).unwrap().content, LayerContent::Raster(_)),
            selected.contains(&shape.0)
        );
        assert!(pixels(h.state()) == before);
        h.state_mut().run("edit.undo", json!({})).unwrap();
        let doc = &h.state().session.active().unwrap().doc;
        assert!(matches!(
            doc.layer(text).unwrap().content,
            LayerContent::Text(_)
        ));
        assert!(matches!(
            doc.layer(shape).unwrap().content,
            LayerContent::Shape(_)
        ));
    }
}

#[test]
fn text_menu_tool_and_history_use_text_labels() {
    use craft_ui::runtime::commands::{FireSource, fire};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, menus};

    let mut app = app();
    app.run("type.create", json!({"text":"Ink","x":12,"y":26,"size":16}))
        .unwrap();
    assert_eq!(
        app.session.active().unwrap().history.undo_label(),
        Some("New Text Layer")
    );
    assert_eq!(Tool::Type.label(), "Horizontal Text Tool");
    assert_eq!(Tool::from_name("Horizontal Type Tool"), Some(Tool::Type));
    assert_eq!(Tool::from_name("Horizontal Text Tool"), Some(Tool::Type));

    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let st = h.state().session.active().unwrap();
    let content = &st.doc.layer(st.active_layer.unwrap()).unwrap().content;
    assert_eq!(photocraft_engine::layer_kind_label(content), "Text");
    menus::invoke(h.state_mut(), &ctx, "filter.blur.gaussianBlur", json!({})).unwrap();
    h.run_steps(3);
    h.get_by_label_contains("Rasterize this text layer to continue?");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    let model = menus::model(h.state_mut(), &ctx);
    for bar in [model.source(), &*model.bar] {
        assert!(bar.menus.iter().any(|m| m.title == "Text"));
        assert!(bar.menus.iter().all(|m| m.title != "Type"));
    }
    let row = model
        .rows()
        .iter()
        .find(|row| row.command.id == "type.rasterizeTypeLayer")
        .unwrap();
    assert_eq!(row.path, ["Text"]);
    assert_eq!(row.label, "Rasterize Text Layer");
    assert!(fire(&ctx, row.command.clone(), FireSource::Menu));
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert!(matches!(
        st.doc.layer(st.active_layer.unwrap()).unwrap().content,
        LayerContent::Raster(_)
    ));
    assert_eq!(st.history.undo_label(), Some("Rasterize Text Layer"));
}

#[test]
fn options_bar_starts_with_the_active_tools_settings() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    for (tool, gear) in [
        (Tool::Move, Some("Options")),
        (Tool::Crop, Some("Set additional Crop options")),
        (Tool::Brush, Some("Smoothing options")),
        (Tool::Eraser, Some("Smoothing options")),
        (
            Tool::Rectangle,
            Some("Set additional shape and path options"),
        ),
        (Tool::Line, Some("Arrowheads")),
        (Tool::Pen, Some("Path Options")),
        (Tool::ObjectSelection, Some("Set additional options")),
        (Tool::RectMarquee, None),
        (Tool::Eyedropper, None),
    ] {
        h.state_mut().ui.tool = tool;
        h.run_steps(4);
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .next()
            .unwrap();
        assert!(bar.query_by_label("Home").is_none());
        assert!(bar.query_by_label(tool.label()).is_none());
        if let Some(gear) = gear {
            let settings = bar.get_by_role_and_label(Role::Button, gear).rect();
            assert!(
                settings.left() - bar.rect().left() < 20.,
                "{tool:?} gear at {settings:?}"
            );
            if tool == Tool::Crop {
                let grid = bar
                    .get_by_label("Set the overlay options for the Crop tool")
                    .rect();
                let ratio = bar.get_by_label("Crop ratio").rect();
                assert!(grid.left() >= settings.right() && grid.left() - settings.right() < 15.);
                assert!(ratio.left() >= grid.right());
            }
        }
        if tool == Tool::Move {
            let settings = bar.get_by_role_and_label(Role::Button, "Options");
            let select = bar.get_by_role_and_label(Role::CheckBox, "Auto-Select:");
            let controls = bar.get_by_role_and_label(Role::CheckBox, "Show Controls");
            assert!(settings.rect().right() <= select.rect().left());
            assert!(select.rect().right() <= controls.rect().left());
        }
    }
}

#[test]
fn crop_toolbar_edits_settings_grid_and_fill() {
    use craft_behavior::geometry::CropGuide;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::Crop;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(900., 700.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let classic = h.state().ui.tool_options.crop.shield.classic_mode;
    h.get_by_role_and_label(Role::Button, "Set additional Crop options")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "Use Classic Mode")
        .click();
    h.run_steps(3);
    assert_ne!(h.state().ui.tool_options.crop.shield.classic_mode, classic);
    key(&mut h, Key::Escape, Modifiers::NONE);

    h.get_by_label("Set the overlay options for the Crop tool")
        .click();
    h.run_steps(3);
    h.get_by_label("Grid").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.tool_options.crop.guide, CropGuide::Grid);

    let bar = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .next()
        .unwrap();
    assert!(
        bar.query_by_label("Displays pop-up help for the fill methods")
            .is_none()
    );
    let original_fill = h.state().ui.tool_options.crop.fill;
    bar.get_by_role_and_label(Role::ComboBox, "Fill").click();
    h.run_steps(3);
    h.get_by_label("Content-Aware Fill").click();
    h.run_steps(3);
    assert_ne!(h.state().ui.tool_options.crop.fill, original_fill);
}

#[test]
fn brush_tip_picker_fits_the_displayed_size() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::Brush;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(900., 700.))
        .build_eframe(move |_| app);
    let mut width_at = |size: u32| {
        h.state_mut()
            .run("tools.setBrush", json!({"brush":{"size":size}}))
            .unwrap();
        h.run_steps(4);
        h.get_by_role_and_label(Role::ComboBox, "Brush Preset picker")
            .rect()
            .width()
    };
    let small = width_at(20);
    let large = width_at(5000);
    assert!(
        large >= small + 8.,
        "20 px tip {small} pt, 5000 px tip {large} pt"
    );
    assert_eq!(width_at(20), small);
}

#[test]
fn brush_and_eraser_gears_edit_the_current_brush() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(900., 700.))
        .build_eframe(move |_| app);
    for tool in [Tool::Brush, Tool::Eraser] {
        h.state_mut().ui.tool = tool;
        h.run_steps(4);
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .next()
            .unwrap();
        let gear = bar
            .get_by_role_and_label(Role::Button, "Smoothing options")
            .rect();
        let tip = bar
            .get_by_role_and_label(Role::ComboBox, "Brush Preset picker")
            .rect();
        let settings = bar.get_by_label("Toggle the Brush Settings panel").rect();
        for control in [tip, settings] {
            assert!(
                (control.center().y - gear.center().y).abs() <= 1.,
                "{tool:?}: gear {gear:?}, tip {tip:?}, settings {settings:?}"
            );
        }
        h.state_mut()
            .run(
                "tools.setBrush",
                json!({"brush":{"smoothing":{"amount":0.5}}}),
            )
            .unwrap();
        h.run_steps(3);
        let before = h.state().session.tools.brush.smoothing.pulled_string;
        let edits = h.state().session.journal.len();
        h.get_by_role_and_label(Role::Button, "Smoothing options")
            .click();
        h.run_steps(3);
        h.get_by_role_and_label(Role::CheckBox, "Pulled String Mode")
            .click();
        h.run_steps(3);
        assert_ne!(
            h.state().session.tools.brush.smoothing.pulled_string,
            before
        );
        assert_eq!(h.state().session.journal.len(), edits + 1);
        key(&mut h, Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn brush_settings_closes_at_the_right_edge_of_the_panel() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::Brush;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    h.get_by_label("Toggle the Brush Settings panel").click();
    h.run_steps(5);
    let window = h
        .state()
        .ui
        .docking
        .layout()
        .floating
        .iter()
        .find(|w| w.panels().any(|id| id == "brushSettings"))
        .unwrap()
        .rect;
    let close = h
        .query_all_by_role_and_label(Role::Button, "Close")
        .find(|button| window.contains(button.rect().center()))
        .unwrap();
    let hit = close.rect();
    assert!(window.contains_rect(hit));
    assert!(
        window.right() - hit.right() <= 6.,
        "window {window:?}, close {hit:?}"
    );
    close.click();
    h.run_steps(4);
    assert!(
        h.state()
            .ui
            .docking
            .layout()
            .floating
            .iter()
            .all(|w| w.panels().all(|id| id != "brushSettings"))
    );
}

#[test]
fn warp_text_changes_the_selected_text_layers_pixels() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    struct CanvasUpload {
        ctx: egui::Context,
        image: Rc<RefCell<Option<Arc<egui::ColorImage>>>>,
    }
    impl egui_kittest::TestRenderer for CanvasUpload {
        fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
            let manager = self.ctx.tex_manager();
            let manager = manager.read();
            for (id, updates) in &delta.set {
                if manager
                    .meta(*id)
                    .is_some_and(|meta| meta.name.starts_with("navigator-"))
                {
                    continue;
                }
                for update in updates {
                    if update.pos.is_none() && update.image.size() == [340, 180] {
                        let egui::ImageData::Color(image) = &update.image;
                        self.image.replace(Some(image.clone()));
                    }
                }
            }
            delta.clear();
        }
    }

    let mut app = app();
    app.run(
        "file.new",
        json!({"width":340,"height":180,"background":"transparent"}),
    )
    .unwrap();
    app.run(
        "type.create",
        json!({"text":"Keep flat","x":12,"y":30,"size":18}),
    )
    .unwrap();
    let other = app.session.active().unwrap().active_layer.unwrap();
    app.run(
        "type.create",
        json!({"text":"Warp this","x":24,"y":95,"size":44}),
    )
    .unwrap();
    let target = app.session.active().unwrap().active_layer.unwrap();
    app.ui.tool = photocraft_ui_egui::Tool::Type;
    let original = pixels(&app);
    let image = Rc::new(RefCell::new(None));
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .renderer(CanvasUpload {
            ctx: app.ctx().clone(),
            image: image.clone(),
        })
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let flat = image.borrow().clone().expect("canvas texture");
    h.get_by_role_and_label(Role::Button, "Create warped text")
        .click();
    h.run_steps(4);
    let bent = image.borrow().clone().unwrap();
    assert!(
        bent.pixels != flat.pixels,
        "opening Warp Text should bend the live canvas"
    );
    assert!(pixels(h.state()) == original, "preview edited the document");
    for expected in [&flat, &bent] {
        h.get_by_role(Role::Dialog).get_by_label("Preview").click();
        h.run_steps(4);
        assert!(
            image.borrow().as_ref().unwrap().pixels == expected.pixels,
            "Preview toggle"
        );
    }
    let slider = h.get_by_role_and_label(Role::Slider, "Bend").rect();
    let pos = egui::pos2(slider.left() + 0.85 * slider.width(), slider.center().y);
    h.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(4);
    let adjusted = image.borrow().clone().unwrap();
    assert!(
        adjusted.pixels != bent.pixels,
        "moving Bend should update the canvas preview"
    );
    h.get_by_role(Role::Dialog).get_by_label("OK").click();
    h.run_steps(5);
    let st = h.state().session.active().unwrap();
    let LayerContent::Text(text) = &st.doc.layer(target).unwrap().content else {
        panic!("expected editable text")
    };
    assert_eq!(
        text.warp.as_ref().map(|w| w.style.as_str()),
        Some("warpArc")
    );
    assert!(
        matches!(&st.doc.layer(other).unwrap().content, LayerContent::Text(t) if t.warp.is_none())
    );
    assert!(
        pixels(h.state()) != original,
        "the rendered text should bend"
    );
    assert!(
        image.borrow().as_ref().unwrap().pixels == adjusted.pixels,
        "OK should match the preview"
    );
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert!(
        pixels(h.state()) == original,
        "Undo should restore the original pixels"
    );
}

#[test]
fn warp_text_can_be_removed_while_editing_the_text() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let mut app = app();
    app.run("type.create", json!({"text":"Edit","x":3,"y":28,"size":22}))
        .unwrap();
    let flat = pixels(&app);
    app.run("type.warpText", json!({"style":"wave","bend":65}))
        .unwrap();
    let wave = pixels(&app);
    assert!(wave != flat);
    let ctx = app.ctx().clone();
    photocraft_ui_egui::type_tool::edit_active(&mut app, &ctx).unwrap();
    let mut h = Harness::builder()
        .with_context(ctx)
        .with_size(egui::vec2(1000., 700.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    for (button, expected) in [("Cancel", &wave), ("OK", &flat)] {
        h.get_by_role_and_label(Role::Button, "Create warped text")
            .click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::ComboBox, "Style").click();
        h.run_steps(4);
        h.get_by_label("None").click();
        h.run_steps(4);
        h.get_by_role(Role::Dialog).get_by_label(button).click();
        h.run_steps(4);
        assert!(
            pixels(h.state()).as_slice() == expected.as_slice(),
            "{button}"
        );
    }
    photocraft_ui_egui::type_tool::commit(h.state_mut());
    assert!(pixels(h.state()) == flat);
}

#[test]
fn warp_text_uses_a_square_frame_and_closes_from_its_title_bar() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let mut app = app();
    app.run("type.create", json!({"text":"Warp","x":4,"y":20,"size":18}))
        .unwrap();
    app.ui.tool = photocraft_ui_egui::Tool::Type;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1000., 700.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    assert!(
        h.query_by_label("Toggle Character and Paragraph panels")
            .is_none()
    );
    h.get_by_role_and_label(Role::Button, "Create warped text")
        .click();
    h.run_steps(5);
    assert_dialog_title_bar(&h, "Warp Text");
    let dialog = h.get_by_role(Role::Dialog);
    let frame = dialog.rect();
    let close = dialog.get_by_role_and_label(Role::Button, "Close");

    fn square_fill(shape: &egui::Shape, frame: egui::Rect) -> bool {
        match shape {
            egui::Shape::Vec(parts) => parts.iter().any(|part| square_fill(part, frame)),
            egui::Shape::Rect(r) => {
                r.fill.a() == 255
                    && r.corner_radius == egui::CornerRadius::ZERO
                    && r.rect.min.distance(frame.min) <= 2.
                    && r.rect.max.distance(frame.max) <= 2.
            }
            _ => false,
        }
    }
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|s| square_fill(&s.shape, frame)),
        "no square dialog fill at {frame:?}"
    );
    close.click();
    h.run_steps(4);
    assert!(h.query_by_role(Role::Dialog).is_none());
    h.get_by_label("Text color").click();
    h.run_steps(4);
    assert!(
        h.query_by_role_and_label(Role::Dialog, "Color Picker (Text Color)")
            .is_some()
    );
}

#[test]
fn startup_uses_soft_dark_and_honors_a_saved_window_color() {
    use photocraft_engine::prefs::SavedPrefsExt;
    use photocraft_ui_egui::theme::AppTheme;

    for (saved, expected) in [
        (None, AppTheme::soft_dark()),
        (Some("craft.artcraft"), AppTheme::pro_medium()),
    ] {
        let mut session = Session::new();
        if let Some(id) = saved {
            session
                .load_prefs_json(&json!({"interface": {"darkTheme": id}}).to_string())
                .unwrap();
        }
        let editor = PhotocraftApp::new(session, Services::default());
        let mut h = Harness::builder()
            .with_context(editor.ctx().clone())
            .build_eframe(move |_| editor);
        h.run_steps(3);
        assert_eq!(h.state().ui.theme, expected);
        assert_eq!(
            h.state().session.prefs().interface.dark_theme,
            expected.id().as_str()
        );
    }
}

#[test]
fn canvas_tool_cursor_art_stays_monochrome_across_themes() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, theme::AppTheme};

    let mut editor = app();
    editor.ui.panels.context_task_bar = false;
    let ctx = editor.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1000., 700.))
        .build_eframe(move |_| editor);
    h.run_steps(5);
    for theme in [AppTheme::pro_medium(), AppTheme::pro_light()] {
        h.state_mut().set_theme(&ctx, theme.clone());
        h.run_steps(3);
        assert_eq!(h.state().ui.theme, theme);
        for tool in [Tool::Hand, Tool::Zoom, Tool::Eyedropper] {
            h.state_mut().ui.tool = tool;
            let at = h.get_by_role(Role::Canvas).rect().center();
            h.event(Event::PointerMoved(at));
            h.run_steps(3);
            let image = h
                .output()
                .platform_output
                .cursor_image
                .as_ref()
                .expect("canvas tool cursor");
            let pixels = image.rgba.chunks_exact(4);
            assert!(
                pixels.clone().any(|p| p == [255, 255, 255, 255]),
                "{tool:?} needs a white fill"
            );
            assert!(
                pixels.clone().any(|p| p[3] > 0 && p[0] == 0),
                "{tool:?} needs a dark outline"
            );
            assert!(
                pixels
                    .filter(|p| p[3] > 0)
                    .all(|p| p[0] == p[1] && p[1] == p[2]),
                "{tool:?} is tinted"
            );
        }
    }
}

#[test]
fn tool_cursor_leaves_the_canvas_at_editor_controls() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::EllipseMarquee;
    app.ui.panels.context_task_bar = false;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1000., 700.))
        .build_eframe(move |_| app);
    h.run_steps(5);

    let canvas = h.get_by_role(Role::Canvas).rect();
    let checkbox = h
        .get_by_role_and_label(Role::CheckBox, "Anti-alias")
        .rect()
        .center();
    let layers = h
        .get_by_role_and_label(Role::TabPanel, "Layers")
        .rect()
        .center();
    let assert_arrow = |h: &Harness<'_, Box<PhotocraftApp>>| {
        let out = &h.output().platform_output;
        assert_eq!(out.cursor_icon, egui::CursorIcon::Default);
        assert!(out.cursor_image.is_none());
    };
    h.event(Event::PointerMoved(canvas.center()));
    h.run_steps(2);
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Crosshair
    );

    // Model a cached canvas replay requesting its cursor while another widget has the pointer.
    h.ctx.on_begin_pass(
        "replay tool cursor",
        std::sync::Arc::new(|ctx| {
            craft_ui::runtime::cursor::request(
                ctx,
                craft_behavior::CursorIcon::Crosshair.into(),
                craft_behavior::CursorPriority::Tool,
            );
        }),
    );
    for pos in [layers, checkbox] {
        h.event(Event::PointerMoved(pos));
        h.step();
        assert_arrow(&h);
    }
    let before = h.state().ui.tool_options.anti_alias;
    h.get_by_role_and_label(Role::CheckBox, "Anti-alias")
        .click();
    h.run_steps(2);
    assert_arrow(&h);
    assert_ne!(h.state().ui.tool_options.anti_alias, before);

    h.event(Event::PointerMoved(canvas.center()));
    h.step();
    h.event(Event::PointerButton {
        pos: canvas.center(),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    h.event(Event::PointerMoved(canvas.center() + egui::vec2(10., 10.)));
    h.step();
    h.event(Event::PointerMoved(checkbox));
    h.step();
    assert_arrow(&h);
    h.event(Event::PointerButton {
        pos: checkbox,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert_arrow(&h);

    h.get_by_role(Role::Canvas).click_secondary();
    h.run_steps(3);
    let row = h
        .query_all_by_role(Role::MenuItem)
        .find(|row| !in_menu_bar(row))
        .expect("selection context menu");
    assert!(canvas.contains(row.rect().center()));
    row.hover();
    h.run_steps(2);
    assert_arrow(&h);
}

#[test]
fn marquee_toolbar_keeps_the_selection_modes_square_and_fields_compact() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::RectMarquee;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(800., 620.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    let group = h.get_by_role_and_label(Role::RadioGroup, "Selection mode");
    let buttons: Vec<_> = group
        .query_all_by_role(Role::RadioButton)
        .map(|n| n.rect())
        .collect();
    assert_eq!(buttons.len(), 4);
    for button in &buttons {
        assert!((button.width() - button.height()).abs() <= 1.);
    }
    for pair in buttons.windows(2) {
        assert!((0.0..=3.0).contains(&(pair[1].left() - pair[0].right())));
    }
    for (label, mode) in [
        ("Add to selection", 1),
        ("Subtract from selection", 2),
        ("Intersect with selection", 3),
        ("New selection", 0),
    ] {
        h.get_by_role_and_label(Role::RadioButton, label).click();
        h.run_steps(3);
        assert_eq!(h.state().ui.selection_mode, mode);
    }
    h.get_by_role_and_label(Role::RadioButton, "New selection")
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().ui.selection_mode, 1);

    for style in ["normal", "fixedRatio", "fixedSize"] {
        h.state_mut().ui.tool_options.marquee_style = style.into();
        h.run_steps(4);
        let bar = h
            .query_all_by_role_and_label(Role::Group, "Options")
            .next()
            .unwrap();
        for name in ["Feather", "Width", "Height"] {
            let field = bar.get_by_role_and_label(Role::SpinButton, name);
            assert!(
                field.rect().width() <= 62.,
                "{style} {name}: {:?}",
                field.rect()
            );
            assert_eq!(
                field.accesskit_node().is_disabled(),
                style == "normal" && name != "Feather",
            );
        }
    }
}

#[test]
fn hand_drag_pans_one_document_with_legacy_scroll_all_enabled() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::{Tool, menus};

    let mut editor = app();
    *editor.ui.tool_options = serde_json::from_value(json!({"hand_scroll_all": true})).unwrap();
    editor
        .run(
            "file.new",
            json!({"width": 900, "height": 600, "name": "Study"}),
        )
        .unwrap();
    editor.ui.tool = Tool::Hand;
    let ctx = editor.ctx().clone();
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| editor);
    h.run_steps(4);
    menus::invoke(
        h.state_mut(),
        &ctx,
        "window.arrange.twoUpVertical",
        json!({}),
    )
    .unwrap();
    h.run_steps(4);

    let bar = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .find(|bar| {
            bar.query_by_role_and_label(Role::Button, "Fit Screen")
                .is_some()
        })
        .unwrap();
    assert!(bar.query_all_by_role(Role::CheckBox).next().is_none());
    bar.get_by_role_and_label(Role::Button, "Fill Screen");
    bar.get_by_role_and_label(Role::Button, "100%").click();
    h.run_steps(6);
    let start = h
        .query_all_by_role(Role::Canvas)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|s| s.starts_with("Study"))
        })
        .unwrap()
        .rect()
        .center();
    let other = h.state().ui.views[0].center;
    let study = h.state().ui.views[1].center;
    drag(&mut h, start, start + egui::vec2(40., 0.));
    assert_ne!(h.state().ui.views[1].center, study);
    assert_eq!(h.state().ui.views[0].center, other);
}

#[test]
fn zoom_toolbar_groups_square_direction_buttons_and_switches_canvas_zoom() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::Tool;

    let mut app = app();
    app.ui.tool = Tool::Zoom;
    app.run(
        "prefs.set",
        json!({"values": {"general.animatedZoom": false}}),
    )
    .unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    for width in [1280., 800.] {
        h.set_size(egui::vec2(width, 820.));
        h.run_steps(4);
        let group = h.get_by_role_and_label(Role::RadioGroup, "Zoom direction");
        let plus = group
            .get_by_role_and_label(Role::RadioButton, "Zoom In")
            .rect();
        let minus = group
            .get_by_role_and_label(Role::RadioButton, "Zoom Out")
            .rect();
        assert_eq!(plus.size(), minus.size());
        assert!((plus.width() - plus.height()).abs() <= 1., "{plus:?}");
        assert_eq!(plus.top(), minus.top());
        let gap = minus.left() - plus.right();
        assert!((0.0..=3.0).contains(&gap), "gap {gap}");
    }
    let zoom = h.state().ui.views[0].zoom;
    h.get_by_role_and_label(Role::RadioButton, "Zoom Out")
        .click();
    h.run_steps(2);
    h.get_by_role(Role::Canvas).click();
    h.run_steps(3);
    let smaller = h.state().ui.views[0].zoom;
    assert!(smaller < zoom);
    h.get_by_role_and_label(Role::RadioButton, "Zoom Out")
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().ui.tool_options.zoom_in);
    h.get_by_role(Role::Canvas).click();
    h.run_steps(3);
    assert!(h.state().ui.views[0].zoom > smaller);

    let bar = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .find(|bar| {
            bar.query_by_role_and_label(Role::RadioGroup, "Zoom direction")
                .is_some()
        })
        .unwrap();
    bar.get_by_role_and_label(Role::SpinButton, "Zoom").click();
    h.run_steps(1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("150".into()));
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!((h.state().ui.views[0].zoom - 1.5).abs() < 0.001);
}

#[test]
fn properties_omits_quick_actions_and_alignment_for_layers_and_documents() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let mut session = Session::new();
    session
        .execute(
            "file.new",
            json!({"width": 120, "height": 90, "background": "white"}),
        )
        .unwrap();
    let background = session.active().unwrap().active_layer.unwrap();
    session
        .execute("layer.new.layer", json!({"name": "Ink"}))
        .unwrap();
    let app = PhotocraftApp::new(session, Services::default());
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 900.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Tab, "Properties").click();
    h.run_steps(4);
    let check = |h: &Harness<'_, Box<PhotocraftApp>>, expected: &str| {
        let panel = h.get_by_role_and_label(Role::TabPanel, "Properties");
        assert!(
            panel.query_all_by_label(expected).next().is_some(),
            "expected {expected}"
        );
        for removed in [
            "Quick Actions",
            "Select Subject",
            "Align and Distribute",
            "Align and distribute",
            "Align Horizontal Centers",
        ] {
            assert!(
                panel.query_all_by_label(removed).next().is_none(),
                "unexpected {removed}"
            );
        }
    };
    check(&h, "Transform");
    h.state_mut()
        .run(
            "layer.select",
            json!({"layer": background.0, "mode": "add"}),
        )
        .unwrap();
    h.run_steps(4);
    let state = h.state().session.active().unwrap();
    assert_eq!(state.active_layer, Some(background));
    assert_eq!(state.selected_layers().len(), 2);
    check(&h, "Canvas");
}

#[test]
fn move_alignment_overflow_tracks_the_available_width() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    let buttons = |h: &Harness<'_, Box<PhotocraftApp>>| {
        h.get_by_role_and_label(Role::Group, "Align and distribute")
            .query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .collect::<Vec<_>>()
    };
    h.run_steps(5);
    let all = buttons(&h);
    assert_eq!(all.len(), 14, "{all:?}");
    assert!(!all.iter().any(|label| label == "More"));

    let wide_strip = h.get_by_role_and_label(Role::Group, "Align and distribute");
    let rects: Vec<_> = wide_strip
        .query_all_by_role(Role::Button)
        .map(|button| button.rect())
        .collect();
    let gap = rects[1].left() - rects[0].right();
    let options = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .next()
        .unwrap();
    let search = options.get_by_role_and_label(Role::Button, "Search").rect();
    let end_gap = craft_ui::runtime::env::Env::of_root(&h.ctx)
        .tokens
        .space
        .gap
        .stack;
    let reserved = options.rect().right() - search.left() + end_gap;
    let full_width = (rects.last().unwrap().right() + reserved).ceil();
    for width in [390., 480., 580., 610., 640., 655., 730., full_width - 1.] {
        h.set_size(egui::vec2(width, 820.));
        h.run_steps(4);
        let mut visible = buttons(&h);
        assert_eq!(
            visible.pop().as_deref(),
            Some("More"),
            "{width}: {visible:?}"
        );
        assert_eq!(visible, all[..visible.len()]);
        let strip = h.get_by_role_and_label(Role::Group, "Align and distribute");
        let more = strip.get_by_role_and_label(Role::Button, "More");
        let right = width - reserved;
        assert!(more.rect().right() <= right);
        let fitting = rects
            .iter()
            .take_while(|rect| rect.right() + gap + more.rect().width() <= right)
            .count();
        assert_eq!(visible.len(), fitting, "at {width} px");
        more.click();
        h.run_steps(3);
        let overflow: Vec<_> = h
            .query_all_by_role(Role::MenuItem)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|label| all.contains(label))
            .collect();
        assert_eq!(overflow, all[visible.len()..], "at {width} px");
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    h.set_size(egui::vec2(full_width, 820.));
    h.run_steps(4);
    assert_eq!(buttons(&h), all);
}

#[test]
fn document_footer_offers_four_readouts() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let mut app = app();
    app.ui.chrome.status_info = "profile".into();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1050., 700.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let footer = h.get_by_role_and_label(Role::Status, "Status");
    footer.get_by_label_contains("ppi)");
    footer.get_by_role_and_label(Role::Button, "Show").click();
    h.run_steps(4);
    let choices: Vec<_> = h
        .query_all_by_role(Role::MenuItemRadio)
        .filter_map(|row| row.accesskit_node().label())
        .collect();
    assert_eq!(
        choices,
        [
            "Document Sizes",
            "Document Dimensions",
            "Current Tool",
            "Layer Count"
        ]
    );
    h.get_by_role_and_label(Role::MenuItemRadio, "Layer Count")
        .click();
    h.run_steps(4);
    assert_eq!(h.state().ui.chrome.status_info, "layers");
}

#[test]
fn footer_tracks_canvas_pixels_and_live_selection_bounds() {
    use craft_behavior::kurbo::Point;
    use craft_ui::runtime::windows::{Released, WindowHost};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, canvas};

    let mut app = app();
    app.ui.tool = Tool::RectMarquee;
    app.ui.extras.snap = false;
    app.ui.panels.context_task_bar = false;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_pixels_per_point(2.0)
        .with_size(egui::vec2(1200., 800.))
        .build_eframe(move |_| app);
    h.run_steps(5);
    h.state_mut().ui.views[0].zoom = 5.0;
    h.state_mut().ui.views[0].center = [28.0, 19.0];
    h.run_steps(4);
    let view = canvas::active_view(h.state()).unwrap();
    let screen = |x, y| view.to_screen(Point::new(x, y));
    let readout = |h: &Harness<'_, Box<PhotocraftApp>>, text: &str| {
        let footer = h.get_by_role_and_label(Role::Status, "Status");
        let label = footer.get_by_label(text).rect();
        let menu = footer.get_by_role_and_label(Role::Button, "Show").rect();
        let hint = footer.get_by_label_contains("rectangular selection").rect();
        assert!(menu.right() <= label.left() && label.right() <= hint.left());
    };
    let host = WindowHost::of(&h.ctx);
    let viewport = egui::ViewportId::ROOT;
    h.event(Event::PointerMoved(screen(0.5, 0.5)));
    h.run_steps(4);
    readout(&h, "X 0  Y 0");
    let start = screen(20.25, 16.25);
    let end = screen(5.25, 7.25);
    h.event(Event::PointerMoved(start));
    h.run_steps(2);
    host.inject_click(
        viewport,
        start,
        PointerButton::Primary,
        1,
        Default::default(),
        true,
    );
    h.run_steps(3);
    h.event(Event::PointerMoved(end));
    host.inject_move(viewport, end, Default::default(), 0.);
    h.run_steps(4);
    readout(&h, "X 5  Y 7   W 16  H 10");
    host.inject_release(
        viewport,
        Some(end),
        Released::Button(PointerButton::Primary),
    );
    h.run_steps(4);
    host.end_injection();
    readout(&h, "X 5  Y 7   W 16  H 10");
    h.event(Event::PointerGone);
    h.run_steps(4);
    readout(&h, "X —  Y —   W 16  H 10");
    h.state_mut().run("select.deselect", json!({})).unwrap();
    h.run_steps(4);
    readout(&h, "X —  Y —");
}

#[test]
fn tool_instructions_follow_the_active_tool_in_the_footer() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use photocraft_ui_egui::Tool;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1050., 700.))
        .build_eframe(move |_| app);
    let tools = [
        (Tool::Move, "Drag to move"),
        (Tool::RectMarquee, "rectangular selection"),
        (Tool::EllipseMarquee, "elliptical selection"),
        (Tool::Lasso, "straight segments"),
        (Tool::PolygonLasso, "first corner"),
        (Tool::MagicWand, "select similar colors"),
        (Tool::Crop, "area you want to keep"),
        (Tool::Eyedropper, "foreground color"),
        (Tool::Brush, "Drag to paint"),
        (Tool::Pencil, "hard-edged stroke"),
        (Tool::CloneStamp, "clone source"),
        (Tool::Eraser, "pixels you want to erase"),
        (Tool::Gradient, "gradient"),
        (Tool::PaintBucket, "fill similar colors"),
        (Tool::Smudge, "smear"),
        (Tool::Dodge, "lighten"),
        (Tool::Burn, "darken"),
        (Tool::Type, "text box"),
        (Tool::Rectangle, "rectangle"),
        (Tool::EllipseShape, "ellipse"),
        (Tool::Line, "arrowheads"),
        (Tool::Hand, "pan the canvas"),
        (Tool::Zoom, "Click to zoom"),
    ];
    for (tool, phrase) in tools {
        h.state_mut().ui.tool = tool;
        h.run_steps(4);
        let footer = h.get_by_role_and_label(Role::Status, "Status");
        let hint = footer.get_by_label_contains(phrase);
        assert!(footer.rect().contains(hint.rect().center()), "{tool:?}");
        for bar in h.query_all_by_role_and_label(Role::Group, "Options") {
            for label in bar
                .query_all_by_role(Role::Label)
                .filter_map(|n| n.accesskit_node().label())
            {
                assert!(
                    !label.to_lowercase().contains("click") && !label.contains("while drawing"),
                    "{tool:?}: {label}"
                );
            }
        }
    }

    h.state_mut().ui.status = "File saved".into();
    key(&mut h, Key::I, Modifiers::NONE);
    let footer = h.get_by_role_and_label(Role::Status, "Status");
    let modifier = if h.ctx.os() == egui::os::OperatingSystem::Mac {
        "Option"
    } else {
        "Alt"
    };
    footer.get_by_label_contains(&format!("{modifier}-click for the background color"));
    footer.get_by_label("File saved");
    let ring = h.state().ui.tool_options.eyedropper.show_ring;
    h.get_by_role_and_label(Role::CheckBox, "Show Sampling Ring")
        .click();
    h.run_steps(3);
    assert_ne!(h.state().ui.tool_options.eyedropper.show_ring, ring);

    h.state_mut().ui.tool = Tool::PolygonLasso;
    h.run_steps(4);
    h.get_by_role(Role::Canvas).click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Status, "Status")
        .get_by_label_contains("to close");
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.get_by_role_and_label(Role::Status, "Status")
        .get_by_label_contains("first corner");

    h.set_size(egui::vec2(640., 700.));
    h.state_mut().ui.status = "A long filename ".repeat(35);
    h.state_mut().ui.status_error = true;
    h.run_steps(4);
    let footer = h.get_by_role_and_label(Role::Status, "Status");
    let notice = footer.get_by_label_contains("A long filename").rect();
    let hint = footer.get_by_label_contains("first corner").rect();
    assert!(
        notice.width() >= 24. && hint.width() >= 80.,
        "{notice:?} {hint:?}"
    );
    assert!(
        hint.right() <= notice.left() && notice.right() <= footer.rect().right(),
        "{notice:?} {hint:?} {:?}",
        footer.rect()
    );
}

#[test]
fn toolbar_drag_snaps_to_three_widths_and_fits_the_color_controls() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    for scale in [1.0, 2.0] {
        let app = app();
        let mut h = Harness::builder()
            .with_context(app.ctx().clone())
            .with_size(egui::vec2(1280., 900.))
            .with_pixels_per_point(scale)
            .build_eframe(move |_| app);
        h.run_steps(5);
        let rail = |h: &Harness<'_, Box<PhotocraftApp>>| {
            h.get_by_role_and_label(Role::Toolbar, "Tools").rect()
        };
        let columns = |h: &Harness<'_, Box<PhotocraftApp>>| {
            let toolbar = h.get_by_role_and_label(Role::Toolbar, "Tools");
            let mut xs: Vec<_> = ["Brush Tool", "Clone Stamp Tool", "Eraser Tool"]
                .map(|name| toolbar.get_by_label(name).rect().left().round() as i32)
                .to_vec();
            xs.sort_unstable();
            xs.dedup();
            xs.len()
        };
        let start = rail(&h);
        assert_eq!(columns(&h), 1);
        for name in [
            "Set foreground color",
            "Set background color",
            "Switch Foreground and Background Colors (X)",
            "Default Foreground and Background Colors (D)",
        ] {
            let rect = h.get_by_label(name).rect();
            assert!(
                start.shrink(1.).contains_rect(rect),
                "{name} {rect:?}, rail {start:?}"
            );
        }
        let pair = h.get_by_role_and_label(Role::Group, "Colors").rect();
        assert!(
            (pair.center().x - start.center().x).abs() <= 1.,
            "pair {pair:?}, rail {start:?}"
        );
        use craft_ui::runtime::windows::{Released, WindowHost};
        let host = WindowHost::of(&h.ctx);
        let viewport = egui::ViewportId::ROOT;
        for (name, title, inset) in [
            (
                "Set foreground color",
                "Color Picker (Foreground Color)",
                0.25,
            ),
            (
                "Set background color",
                "Color Picker (Background Color)",
                0.75,
            ),
        ] {
            let at = h
                .get_by_label(name)
                .rect()
                .lerp_inside(egui::Vec2::splat(inset));
            host.inject_click(
                viewport,
                at,
                PointerButton::Primary,
                1,
                Default::default(),
                false,
            );
            h.run_steps(6);
            h.get_by_role_and_label(Role::Dialog, title)
                .get_by_label("Cancel")
                .click();
            h.run_steps(4);
        }
        let grab_y = if scale == 1.0 {
            start.bottom() - 25.
        } else {
            h.get_by_role_and_label(Role::Toolbar, "Tools")
                .get_by_label("Brush Tool")
                .rect()
                .center()
                .y
        };
        let grab = egui::pos2(start.right() - 1., grab_y);
        host.inject_click(
            viewport,
            grab,
            PointerButton::Primary,
            1,
            Default::default(),
            true,
        );
        h.run_steps(3);
        let mut widths = [None; 3];
        for offset in (0..190).step_by(5).chain((0..190).rev().step_by(7)) {
            host.inject_move(
                viewport,
                grab + egui::vec2(offset as f32, 0.),
                Default::default(),
                0.,
            );
            h.run_steps(2);
            let count = columns(&h);
            let width = rail(&h).width();
            let expected = widths[count - 1].get_or_insert(width);
            assert_eq!(width, *expected, "{count} columns at offset {offset}");
        }
        host.inject_release(
            viewport,
            Some(grab),
            Released::Button(PointerButton::Primary),
        );
        h.run_steps(3);
        assert!(
            matches!(widths, [Some(a), Some(b), Some(c)] if a < b && b < c),
            "{widths:?}"
        );
        assert_eq!(rail(&h), start);
        host.end_injection();

        // Older versions persisted a free-form panel width in points.
        h.ctx.data_mut(|data| {
            data.remove::<u16>(egui::Id::unique("pixelplacer.tools"));
            let panel = data
                .iter_mut_temp_by_type::<egui::PanelState>()
                .find(|p| p.outer_rect == start)
                .unwrap();
            panel.outer_rect.set_width(widths[1].unwrap() + 3.);
        });
        h.run_steps(3);
        assert_eq!(columns(&h), 2);
        assert_eq!(Some(rail(&h).width()), widths[1]);
    }
}

#[test]
fn modal_backdrop_reaches_the_footer_at_the_monitor_edge() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::menus;

    let app = app();
    let ctx = app.ctx().clone();
    let size = egui::vec2(1000., 700.);
    let mut h = Harness::builder()
        .with_context(ctx.clone())
        .with_size(size)
        .build_eframe(move |_| app);
    let viewport = h
        .input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap();
    viewport.monitor_size = Some(egui::vec2(1200., 800.));
    viewport.inner_rect = Some(egui::Rect::from_min_size(egui::pos2(100., 100.), size));
    h.run_steps(4);
    let window = ctx.content_rect();
    let footer = h.get_by_role_and_label(Role::Status, "Status").rect();
    menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
    h.run_steps(12);

    let has_backdrop = |h: &Harness<'_, Box<PhotocraftApp>>| {
        h.output().shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(r)
                if r.fill.r() == 0 && r.fill.g() == 0 && r.fill.b() == 0
                    && (1..255).contains(&r.fill.a())
                    && r.rect.intersect(shape.clip_rect).contains_rect(window))
        })
    };
    assert!(
        window.contains(footer.center()) && has_backdrop(&h),
        "modal should dim through {footer:?}"
    );
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(12);
    assert!(!has_backdrop(&h));
}

#[test]
fn workspace_meets_the_status_bar() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    for pixels_per_point in [1.0, 2.0] {
        let mut app = app();
        app.ui.panels.menu_bar = false;
        app.ui.panels.context_task_bar = false;
        let mut h = Harness::builder()
            .with_context(app.ctx().clone())
            .with_pixels_per_point(pixels_per_point)
            .with_size(egui::vec2(1280., 820.))
            .build_eframe(move |_| app);
        for (size, show_status) in [
            (egui::vec2(1280., 820.), true),
            (egui::vec2(900., 640.), true),
            (egui::vec2(900., 640.), false),
        ] {
            h.state_mut().ui.panels.status_bar = show_status;
            h.set_size(size);
            h.run_steps(6);
            let rail = h.get_by_role_and_label(Role::Toolbar, "Tools").rect();
            assert!((rail.bottom() - size.y).abs() <= 1., "{rail:?} in {size:?}");
            let canvas = h.get_by_role(Role::Canvas).rect();
            let layers = h.get_by_role_and_label(Role::TabPanel, "Layers").rect();
            assert!(
                (size.y - layers.bottom()).abs() <= 1.,
                "Layers {layers:?} in {size:?}"
            );
            let bottom = if show_status {
                let status = h.get_by_role_and_label(Role::Status, "Status");
                let zoom = status
                    .get_by_role_and_label(Role::SpinButton, "Zoom")
                    .rect();
                let footer = status.rect().intersect(h.ctx.content_rect());
                let actions = h
                    .get_by_role_and_label(Role::TabPanel, "Layers")
                    .get_by_role_and_label(Role::Group, "Actions")
                    .rect();
                assert!(
                    (footer.top() - actions.top()).abs() <= 1.,
                    "footer {footer:?}, layer actions {actions:?}"
                );
                assert!(
                    (footer.left() - canvas.left()).abs() <= 1.
                        && (footer.right() - canvas.right()).abs() <= 1.
                        && footer.right() <= layers.left() + 1.
                        && (footer.bottom() - layers.bottom()).abs() <= 1.,
                    "footer {footer:?}, canvas {canvas:?}, Layers {layers:?}"
                );
                assert!(
                    (zoom.left() - canvas.left()).abs() <= 0.5,
                    "zoom {zoom:?}, canvas {canvas:?}"
                );
                assert!(
                    (zoom.left() - rail.right()).abs() <= 2.,
                    "zoom {zoom:?}, rail {rail:?}"
                );
                assert!(
                    ((zoom.center().y - footer.center().y) * pixels_per_point - 1.0).abs() <= 0.25,
                    "zoom {zoom:?}, footer {footer:?}"
                );
                footer.top()
            } else {
                size.y
            };
            assert!(
                (bottom - canvas.bottom()).abs() <= 1.,
                "canvas {canvas:?}, expected bottom {bottom}"
            );
            assert!(h.query_by_role_and_label(Role::Group, "Colors").is_some());
            assert!(h.query_by_label("Choose a Workspace").is_none());
            let search = h.get_by_role_and_label(Role::Button, "Search").rect();
            assert!(
                (0.0..=32.0).contains(&(size.x - search.right())),
                "search {search:?} in {size:?}"
            );
            assert!(
                h.query_all_by_label_contains("Screen Mode")
                    .next()
                    .is_none()
            );
        }
    }
}

#[test]
fn rulers_control_guide_drags_and_visibility() {
    use craft_behavior::kurbo::Point;
    use craft_ui::runtime::windows::{KeyEquivalent, WindowHost};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use photocraft_ui_egui::{Tool, canvas, menus};

    let mut app = app();
    let before = pixels(&app);
    app.ui.tool = Tool::Brush;
    app.ui.extras.snap = false;
    app.ui.panels.context_task_bar = false;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_os(egui::os::OperatingSystem::Mac)
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let full = canvas::active_view(h.state()).unwrap().rect;
    let row = menus::menu_rows(h.state())
        .into_iter()
        .find(|r| r.command.id == "view.rulers")
        .unwrap();
    assert_eq!(row.path, ["View"]);
    assert_eq!(row.label, "Rulers");
    let ctx = h.ctx.clone();
    menus::invoke(h.state_mut(), &ctx, "view.rulers", json!({})).unwrap();
    h.run_steps(4);
    let view = canvas::active_view(h.state()).unwrap();
    assert!(view.rect.left() > full.left() && view.rect.top() > full.top());
    let at = view.to_screen(Point::new(22., 16.));
    let top = egui::pos2(at.x, view.rect.top() - 4.);
    let left = egui::pos2(view.rect.left() - 4., at.y);
    drag(&mut h, top, at);
    drag(&mut h, left, at);
    assert!(pixels(h.state()) == before, "a ruler drag must not paint");
    let guides = h.state().session.active().unwrap().doc.guides.clone();
    assert_eq!(guides.horizontal.len(), 1);
    assert_eq!(guides.vertical.len(), 1);
    assert!((guides.vertical[0] - 22.).abs() < 1. && (guides.horizontal[0] - 16.).abs() < 1.);

    h.state_mut().ui.tool = Tool::Move;
    menus::invoke(h.state_mut(), &ctx, "view.extras", json!({})).unwrap();
    h.run_steps(3);
    for visible in [true, false, true] {
        if h.state().ui.extras.rulers != visible {
            WindowHost::of(&ctx).key_equivalent(
                egui::ViewportId::ROOT,
                KeyEquivalent::Press(row.shortcut.unwrap()),
            );
            h.run_steps(4);
        }
        assert_eq!(
            h.state().session.prefs().units_and_rulers.show_rulers,
            visible
        );
        assert_eq!(
            canvas::active_view(h.state()).unwrap().rect != full,
            visible
        );
        for label in ["Horizontal guide", "Vertical guide"] {
            assert_eq!(
                h.query_by_role_and_label(Role::Slider, label).is_some(),
                visible
            );
        }
        if !visible {
            let hidden_view = canvas::active_view(h.state()).unwrap();
            let start = hidden_view.to_screen(Point::new(guides.vertical[0], 32.));
            let end = hidden_view.to_screen(Point::new(40., 32.));
            drag(&mut h, start, end);
        }
        assert_eq!(h.state().session.active().unwrap().doc.guides, guides);
    }
    let from = view.to_screen(Point::new(22., 32.));
    let moved = view.to_screen(Point::new(43., 32.));
    drag(&mut h, from, moved);
    assert!((h.state().session.active().unwrap().doc.guides.vertical[0] - 43.).abs() < 1.);
    drag(&mut h, moved, egui::pos2(left.x, moved.y));
    assert!(
        h.state()
            .session
            .active()
            .unwrap()
            .doc
            .guides
            .vertical
            .is_empty()
    );
    menus::invoke(h.state_mut(), &ctx, "edit.undo", json!({})).unwrap();
    let doc = &h.state().session.active().unwrap().doc;
    assert!((doc.guides.vertical[0] - 43.).abs() < 1.);
    let (bytes, _) = engine_project::save(doc, "guides.pp", &Default::default()).unwrap();
    let (reopened, _) = engine_project::load("guides.pp", &bytes, &Default::default()).unwrap();
    assert_eq!(reopened.guides, doc.guides);
}

#[test]
fn only_visible_document_guides_snap_a_selection() {
    use craft_behavior::kurbo::Point;
    use photocraft_ui_egui::{Tool, canvas, menus};

    let mut app = app();
    app.run("file.new", json!({"width":400,"height":300}))
        .unwrap();
    app.run(
        "view.newGuide",
        json!({"orientation":"vertical","position":180}),
    )
    .unwrap();
    app.ui.tool = Tool::RectMarquee;
    app.ui.panels.context_task_bar = false;
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1200., 800.))
        .build_eframe(move |_| app);
    h.run_steps(6);
    let ctx = h.ctx.clone();
    for (visible, right) in [(false, 177), (true, 180), (false, 177)] {
        menus::invoke(h.state_mut(), &ctx, "view.rulers", json!({"on":visible})).unwrap();
        h.state_mut()
            .run(
                "select.rect",
                json!({"x":52,"y":52,"width":100,"height":50}),
            )
            .unwrap();
        h.run_steps(3);
        let view = canvas::active_view(h.state()).unwrap();
        let from = view.to_screen(Point::new(100., 80.));
        let to = view.to_screen(Point::new(125., 80.));
        drag(&mut h, from, to);
        let doc = &h.state().session.active().unwrap().doc;
        assert_eq!(doc.selection.as_ref().unwrap().content_bounds().x1, right);
    }
    assert!(
        h.state().session.documents()[0]
            .doc
            .guides
            .vertical
            .is_empty()
    );
}

#[test]
fn toolbar_search_opens_the_command_palette() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    let app = app();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(4);
    let search = h.get_by_role_and_label(Role::Button, "Search");
    let options = h
        .query_all_by_role_and_label(Role::Group, "Options")
        .next()
        .expect("tool options bar");
    assert_eq!(
        options
            .query_by_role_and_label(Role::Button, "Search")
            .is_some(),
        !cfg!(target_arch = "wasm32")
    );
    search.click();
    h.run_steps(4);
    assert!(h.state().ui.palette.open);
    h.event(Event::Text("crop".into()));
    h.run_steps(3);
    assert_eq!(
        h.get_by_label("Search commands").value().as_deref(),
        Some("crop")
    );
    h.get_by_role_and_label(Role::Button, "Search").click();
    h.run_steps(4);
    assert!(!h.state().ui.palette.open);
    let modifiers = Modifiers {
        command: true,
        mac_cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::NONE
    };
    key(&mut h, Key::F, modifiers);
    assert!(h.state().ui.palette.open);
    h.get_by_label("Search commands");
}

#[test]
fn history_rows_jump_without_extra_controls_and_layer_actions_stay_compact() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    let mut app = app();
    app.run("layer.new.layer", json!({})).unwrap();
    app.run("layer.duplicate", json!({})).unwrap();
    let states = app.session.active().unwrap().history.entries();
    let initial = states.first().unwrap();
    let newest = states.last().unwrap();
    let mut h = Harness::builder()
        .with_context(app.ctx().clone())
        .with_size(egui::vec2(1280., 820.))
        .build_eframe(move |_| app);
    h.run_steps(6);

    let history = h.get_by_role_and_label(Role::TabPanel, "History");
    assert!(history.query_all_by_role(Role::CheckBox).next().is_none());
    assert!(
        history
            .query_all_by_label_contains("History Brush Source")
            .next()
            .is_none()
    );
    assert!(history.query_by_label("Actions").is_none());
    let list = history.get_by_role_and_label(Role::List, "History");
    assert!((0.0..=8.0).contains(&(history.rect().bottom() - list.rect().bottom())));
    history
        .get_by_role_and_label(Role::ListItem, initial)
        .click();
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), 0);

    let history = h.get_by_role_and_label(Role::TabPanel, "History");
    assert_eq!(
        history
            .get_by_role_and_label(Role::ListItem, initial)
            .accesskit_node()
            .is_selected(),
        Some(true)
    );
    history
        .get_by_role_and_label(Role::ListItem, newest)
        .click();
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), 2);
    let layers = h.get_by_role_and_label(Role::TabPanel, "Layers");
    let actions = layers.get_by_role_and_label(Role::Group, "Actions");
    let duplicate = actions.get_by_label("Duplicate layer");
    let padding = actions.rect().height() - duplicate.rect().height();
    assert!(
        (0.0..=4.0).contains(&padding),
        "footer padding is {padding}"
    );
    duplicate.click();
    h.run_steps(5);
    assert_eq!(h.state().session.active().unwrap().doc.layers.len(), 4);
}
