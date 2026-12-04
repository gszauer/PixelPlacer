//! Exports made after loading legacy scale rows use the single size in the dialog.

use super::*;
use craft::host::{PickKind, Picked, ScriptedFiles};
use photocraft_doc::{Color, SampleType, Size};
use std::{cell::RefCell, rc::Rc};

type Writes = Rc<RefCell<Vec<(String, Vec<u8>)>>>;

/// A 200 x 150 document named `harbor.psd` with Export As open, its exporter encoding for real and its writer keeping
/// each file. Its file dialogs stay open until the test answers them.
fn opened() -> (Box<PhotocraftApp>, DialogId, Writes, Arc<ScriptedFiles>) {
    let writes = Writes::default();
    let captured = writes.clone();
    let files = Arc::new(ScriptedFiles::held());
    let services = crate::Services {
        files: Some(files.clone()),
        export: Some(Box::new(|doc, path, settings| {
            photocraft_io::export(doc, path, &settings.io_options()).map(|r| (r.bytes, r.warnings)).map_err(|e| e.to_string())
        })),
        write: Some(Box::new(move |path, bytes| {
            captured.borrow_mut().push((path.to_string(), bytes.to_vec()));
            Ok(())
        })),
        ..Default::default()
    };
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), services);
    app.session.add_document(Document::with_background("harbor.psd", Size::new(200, 150), ColorMode::Rgb, SampleType::U8, Color::WHITE), None);
    let id = open(&mut app).unwrap();
    (app, id, writes, files)
}

/// The user answers the open file dialog with `path`, the app takes the answer, and the dialog's next pass exports.
fn answer(app: &mut PhotocraftApp, id: DialogId, files: &ScriptedFiles, path: &std::path::Path) {
    files.answer(Picked::Paths(vec![path.to_path_buf()])).expect("a file dialog is open");
    app.poll_file_dialog();
    let ctx = app.ctx().clone();
    crate::dialogs::confirm(app, &ctx, id).unwrap();
}

#[test]
fn legacy_scale_rows_still_export_one_file_at_the_chosen_size() {
    let (mut app, id, writes, files) = opened();
    let ctx = app.ctx().clone();
    let mut legacy = serde_json::to_value(ExportOptions::default()).unwrap();
    legacy["size"] = json!({"Scale": 50});
    legacy["scale_all"] = json!([{"size": "2x", "suffix": "@2x"}, {"size": "3x", "suffix": "@3x"}]);
    let legacy: ExportOptions = serde_json::from_value(legacy).unwrap();
    app.framework.dialogs.set_json_field(&ctx, id, "size", serde_json::to_value(legacy.size).unwrap()).unwrap();
    crate::dialogs::confirm(&mut app, &ctx, id).unwrap();
    assert_eq!(files.requests().last().map(|r| r.kind), Some(PickKind::Save));
    answer(&mut app, id, &files, std::path::Path::new("harbor.png"));
    let writes = writes.borrow();
    assert_eq!(writes.len(), 1);
    let doc = photocraft_io::import("harbor.png", &writes[0].1).unwrap().document;
    assert_eq!((doc.size.width, doc.size.height), (100, 75));
}
