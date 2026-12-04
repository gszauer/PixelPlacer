//! Window menu layout as documents open.

use craft::menu::{MenuBar, MenuRole, Node};
use serde_json::json;

use super::*;

#[test]
fn window_omits_arrange_in_both_menu_layouts() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    let ctx = app.ctx().clone();
    let check = |bar: &MenuBar| {
        let window = bar.menu(MenuRole::Window).unwrap();
        assert!(window.children.iter().all(|node| !matches!(node, Node::Submenu { label, .. } if label == "Arrange")));
    };
    for name in [None, Some("W1"), Some("W2")] {
        if let Some(name) = name {
            app.run("file.new", json!({"width": 64, "height": 64, "name": name})).unwrap();
        }
        check(&model(&mut app, &ctx).bar);
        check(&crate::native_menu::laid_out(&mut app, &ctx).bar);
    }
}
