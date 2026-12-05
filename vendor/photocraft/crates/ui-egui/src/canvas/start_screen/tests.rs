//! File actions and returning from an explicitly opened start screen.

use crate::{PhotocraftApp, Services};
use craft::host::{Picked, ScriptedFiles};
use std::sync::Arc;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

#[test]
fn back_to_document_dismisses_the_start_screen() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    app.run("file.new", json!({"width": 32, "height": 32})).unwrap();
    super::toggle_home(&mut app);
    let mut h = Harness::builder().with_size(egui::vec2(800.0, 600.0)).with_context(app.ctx().clone()).build_eframe(move |_| app);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Back to document").click();
    h.run_steps(4);
    assert!(!h.state_mut().home_screen_up());
    assert_eq!(h.state().session.documents().len(), 1);
}

#[test]
fn both_open_controls_respect_file_command_authorization() {
    let files = Arc::new(ScriptedFiles::answering([Picked::Cancelled, Picked::Cancelled]));
    let services = Services {
        files: Some(files.clone()),
        automation_command: Some(Box::new(|id, _| Err(format!("Denied {id}")))),
        ..Default::default()
    };
    let app = PhotocraftApp::new(photocraft_engine::Session::new(), services);
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 760.0)).with_context(app.ctx().clone()).build_ui_state(
        |ui, app: &mut Box<PhotocraftApp>| {
            app.poll_file_dialog();
            super::start_screen(app, ui);
        },
        app,
    );
    h.run_steps(4);
    for (i, label) in ["Open", "Drop an image or PSD anywhere to open it."].into_iter().enumerate() {
        h.state_mut().automation_input = true;
        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(2);
        assert_eq!(h.state().ui.status, "Denied file.open");
        assert_eq!(files.requests().len(), i);
        h.state_mut().automation_input = false;
        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(4);
        assert_eq!(files.requests().len(), i + 1);
    }
}
