use super::*;
use serde_json::json;

#[test]
fn new_layer_occupies_the_same_slot_with_or_without_a_background() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    let check = |app: &PhotocraftApp, enabled: bool| {
        let rows = menu_rows(app);
        let first = rows.iter().find(|row| row.path.first().is_some_and(|top| top == "Layer")).unwrap();
        assert_eq!(first.command.id, crate::new_layer_ui::COMMAND);
        assert_eq!(first.path, ["Layer"]);
        assert_eq!(first.label, "New Layer");
        assert_eq!(first.enabled, enabled);
        assert!(rows.iter().all(|row| row.path != ["Layer", "New"]));
    };
    check(&app, false);
    app.run("file.new", json!({"width": 64, "height": 48, "background": "white"})).unwrap();
    check(&app, true);
    app.run("layer.new.layerFromBackground", json!({})).unwrap();
    check(&app, true);
}
