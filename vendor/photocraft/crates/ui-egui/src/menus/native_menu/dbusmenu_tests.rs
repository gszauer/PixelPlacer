use craft::keymap::Mods;
use craft::menu::{Item, Menu};

use super::*;

fn bar(rulers: bool, tiles: bool) -> MenuBar {
    MenuBar::new(vec![
        Menu::new("File", vec![
            Item::new("file.save", "Save").shortcut(Chord::new(Mods::CMD, Key::S)).into(),
            Item::new("file.save_as", "Save As…").shortcut(Chord::new(Mods { cmd: true, shift: true, ..Mods::NONE }, Key::S)).into(),
            Node::Separator,
            Node::submenu("Open Recent", vec![Item::new("file.recent.0", "a_b.png").into(), Item::new("file.recent.1", "c.pp").enabled(false).into()]),
        ]),
        Menu::new("View", vec![
            Item::new("view.rulers", "Rulers").check(rulers).shortcut(Chord::new(Mods::CMD, Key::R)).into(),
            Node::Separator,
            Item::new("view.tabs", "Tabs").radio(!tiles).into(),
            Item::new("view.tiles", "Tiles").radio(tiles).into(),
            Node::heading("Zoom"),
            Item::new("view.zoomIn", "Zoom In").shortcut(Chord::new(Mods::CMD, Key::Plus)).into(),
        ]),
    ])
}

const MNEMONICS: [(&str, char); 2] = [("File", 'F'), ("View", 'V')];

fn find(t: &Tree, command: &str) -> i32 {
    *t.choices.iter().find(|(_, c)| c.command.id == command).unwrap().0
}

fn prop<'a>(t: &'a Tree, command: &str, name: &str) -> Option<&'a Prop> {
    t.nodes[&find(t, command)].props.get(name)
}

#[test]
fn labels_escape_underscores_and_mark_mnemonics() {
    assert_eq!(label("File", Some('F')), "_File");
    assert_eq!(label("Filter", Some('T')), "Fil_ter");
    assert_eq!(label("a_b.png", None), "a__b.png");
    assert_eq!(label("Bild", Some('V')), "Bild");
}

#[test]
fn shortcuts_are_keysyms_and_linux_text() {
    let keys = |c: Chord| shortcut_keys(&c)[0].join(" ");
    assert_eq!(keys(Chord::new(Mods { cmd: true, shift: true, ..Mods::NONE }, Key::S)), "Control Shift s");
    assert_eq!(keys(Chord::new(Mods::ALT, Key::PageDown)), "Alt Page_Down");
    assert_eq!(keys(Chord::new(Mods::CMD, Key::Plus)), "Control plus");
    assert_eq!(keys(Chord::new(Mods::NONE, Key::F5)), "F5");
    assert_eq!(keys(Chord::new(Mods::NONE, Key::B)), "b");
    let mut t = Tree::new();
    t.update(&bar(false, false), &MNEMONICS);
    assert_eq!(prop(&t, "file.save_as", "x-moonui-shortcut-text"), Some(&Prop::Str("Ctrl+Shift+S".into())));
}

#[test]
fn layout_toggles_and_submenus() {
    let mut t = Tree::new();
    assert_eq!(t.update(&bar(true, false), &MNEMONICS), Changes { layout: Some((1, 0)), ..Changes::default() });
    let root = &t.nodes[&0];
    assert_eq!(root.children.len(), 2);
    let file = &t.nodes[&root.children[0]];
    assert_eq!(file.props.get("label"), Some(&Prop::Str("_File".into())));
    assert_eq!(file.props.get("children-display"), Some(&Prop::Str("submenu".into())));
    assert_eq!(t.nodes[&file.children[2]].props.get("type"), Some(&Prop::Str("separator".into())));
    let recent = &t.nodes[&file.children[3]];
    assert_eq!(recent.props.get("children-display"), Some(&Prop::Str("submenu".into())));
    assert_eq!(recent.children.len(), 2);
    assert_eq!(prop(&t, "file.recent.0", "label"), Some(&Prop::Str("a__b.png".into())));
    assert_eq!(prop(&t, "file.recent.1", "enabled"), Some(&Prop::Bool(false)));
    assert!(t.clickable(find(&t, "file.recent.0")).is_some());
    assert!(t.clickable(find(&t, "file.recent.1")).is_none(), "a disabled item isn't clicked");
    assert!(t.clickable(file.children[3]).is_none(), "a submenu runs nothing");
    assert_eq!(prop(&t, "view.rulers", "toggle-type"), Some(&Prop::Str("checkmark".into())));
    assert_eq!(prop(&t, "view.rulers", "toggle-state"), Some(&Prop::Int(1)));
    assert_eq!(prop(&t, "view.tabs", "toggle-type"), Some(&Prop::Str("radio".into())));
    assert_eq!(prop(&t, "view.tiles", "toggle-state"), Some(&Prop::Int(0)));
    let view = &t.nodes[&root.children[1]];
    let heading = &t.nodes[&view.children[4]];
    assert_eq!(heading.props.get("label"), Some(&Prop::Str("Zoom".into())));
    assert_eq!(heading.props.get("enabled"), Some(&Prop::Bool(false)));
}

#[test]
fn ids_stay_and_changes_are_diffs() {
    let mut t = Tree::new();
    t.update(&bar(false, false), &MNEMONICS);
    let ids: Vec<i32> = ["file.save", "view.rulers", "view.tabs", "view.tiles"].iter().map(|c| find(&t, c)).collect();
    assert!(t.update(&bar(false, false), &MNEMONICS).is_empty(), "nothing changed, nothing to send");
    let changes = t.update(&bar(true, true), &MNEMONICS);
    assert_eq!(changes.layout, None, "only properties changed");
    let updated: HashMap<i32, &Props> = changes.updated.iter().map(|(i, p)| (*i, p)).collect();
    assert_eq!(updated[&ids[1]].get("toggle-state"), Some(&Prop::Int(1)));
    assert_eq!(updated[&ids[2]].get("toggle-state"), Some(&Prop::Int(0)));
    assert_eq!(updated[&ids[3]].get("toggle-state"), Some(&Prop::Int(1)));
    assert_eq!(ids, ["file.save", "view.rulers", "view.tabs", "view.tiles"].iter().map(|c| find(&t, c)).collect::<Vec<_>>());
    // A new item changes the layout of its menu only; it goes and comes back with the same id.
    let mut more = bar(true, true);
    more.menus[0].children.insert(1, Item::new("file.close", "Close").into());
    let file = t.nodes[&0].children[0];
    assert_eq!(t.update(&more, &MNEMONICS).layout, Some((2, file)));
    let close = find(&t, "file.close");
    t.update(&bar(true, true), &MNEMONICS);
    t.update(&more, &MNEMONICS);
    assert_eq!(find(&t, "file.close"), close);
    // Disabling, then enabling: a property update, then a removed property.
    let mut off = more.clone();
    if let Node::Item(item) = &mut off.menus[0].children[0] {
        item.enabled = false;
    }
    assert_eq!(t.update(&off, &MNEMONICS).updated, vec![(ids[0], Props::from([("enabled", Prop::Bool(false))]))]);
    assert_eq!(t.update(&more, &MNEMONICS).removed, vec![(ids[0], vec!["enabled"])]);
}
