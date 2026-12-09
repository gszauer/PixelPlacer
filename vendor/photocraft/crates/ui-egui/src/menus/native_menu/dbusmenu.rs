//! The menus as a `com.canonical.dbusmenu` tree, the layout global menu bars read over D-Bus (Linux; the
//! export is [`super::global_menu`]). This part is pure: item ids that stay the same while the menus change,
//! the item properties, and the diff that becomes `LayoutUpdated` / `ItemsPropertiesUpdated`.
//!
//! Properties follow the dbusmenu spec, and only values other than the defaults are set (a property going
//! back to its default is listed as removed). `x-moonui-shortcut-text` is the shortcut as the in-window
//! menus write it (`Ctrl+Shift+S`), the extra Moonlighter's menu bar shows, as the spec allows.

use std::collections::{BTreeMap, HashMap};

use craft::keymap::{Key, Platform};
use craft::menu::{Alternate, Chord, CommandRef, ItemKind, MenuBar, Node};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Prop {
    Str(String),
    Bool(bool),
    Int(i32),
    /// `shortcut`: `aas`, e.g. `[["Control", "Shift", "s"]]`.
    Keys(Vec<Vec<String>>),
}

pub(super) type Props = BTreeMap<&'static str, Prop>;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Entry {
    pub props: Props,
    pub children: Vec<i32>,
}

/// What an item runs when it is clicked: what the driver's [`craft::menu::Dispatch::chosen`] reads.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    pub command: CommandRef,
    pub shortcut: Option<Chord>,
    pub layout_shortcut: bool,
    pub alternate: Option<Alternate>,
}

/// What changed since the last [`Tree::update`].
#[derive(Debug, Default, PartialEq)]
pub(super) struct Changes {
    /// Items were added, removed or moved: `LayoutUpdated(revision, parent)`.
    pub layout: Option<(u32, i32)>,
    /// `ItemsPropertiesUpdated(updated, removed)` for the items that were there before.
    pub updated: Vec<(i32, Props)>,
    pub removed: Vec<(i32, Vec<&'static str>)>,
}

impl Changes {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.layout.is_none() && self.updated.is_empty() && self.removed.is_empty()
    }
}

/// The exported tree. Item 0 is the root; its children are the top-level menus.
#[derive(Debug)]
pub(super) struct Tree {
    /// Stable key → id. Never shrinks, so an item that goes and comes back gets its old id.
    ids: HashMap<String, i32>,
    next: i32,
    pub nodes: BTreeMap<i32, Entry>,
    /// The command items' ids → what they run.
    pub choices: HashMap<i32, Choice>,
    pub revision: u32,
}

impl Default for Tree {
    fn default() -> Tree {
        Tree::new()
    }
}

/// A label for dbusmenu, whose `_` marks the access key: a literal underscore is `__`. `mnemonic` marks the
/// first occurrence of that letter, as the in-window bar underlines it.
pub(super) fn label(text: &str, mnemonic: Option<char>) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    let mut marked = mnemonic.is_none();
    for c in text.chars() {
        if !marked && mnemonic.is_some_and(|m| c.eq_ignore_ascii_case(&m)) {
            out.push('_');
            marked = true;
        }
        if c == '_' {
            out.push('_');
        }
        out.push(c);
    }
    out
}

/// The chord as dbusmenu's `shortcut` property: the modifiers then the key, as X keysym names (`Control`,
/// `Alt`, `Shift`; `s`, `F5`, `Page_Down`). Off macOS ⌃ folds into the command key, which is Control.
pub(super) fn shortcut_keys(chord: &Chord) -> Vec<Vec<String>> {
    let m = chord.mods.effective(Platform::Linux);
    let mut keys: Vec<String> = [(m.cmd, "Control"), (m.alt, "Alt"), (m.shift, "Shift")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n.to_owned()).collect();
    keys.push(keysym(chord.key));
    vec![keys]
}

fn keysym(key: Key) -> String {
    let name = key.name();
    let sym = match key {
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Menu => "Menu",
        Key::Backspace => "BackSpace",
        Key::Enter => "Return",
        Key::Space => "space",
        Key::PageUp => "Page_Up",
        Key::PageDown => "Page_Down",
        Key::Minus => "minus",
        Key::Equals => "equal",
        Key::Plus => "plus",
        Key::OpenBracket => "bracketleft",
        Key::CloseBracket => "bracketright",
        Key::OpenCurlyBracket => "braceleft",
        Key::CloseCurlyBracket => "braceright",
        Key::Backslash => "backslash",
        Key::Pipe => "bar",
        Key::Semicolon => "semicolon",
        Key::Colon => "colon",
        Key::Quote => "apostrophe",
        Key::Backtick => "grave",
        Key::Comma => "comma",
        Key::Period => "period",
        Key::Slash => "slash",
        Key::Questionmark => "question",
        Key::Exclamationmark => "exclam",
        Key::IntlBackslash => "less",
        // Letters are lower case keysyms; digits, F keys, arrows, Home, End, Insert and Delete keep their names.
        _ if name.len() == 1 => return name.to_ascii_lowercase(),
        _ => name,
    };
    sym.to_owned()
}

fn item_props(text: &str, enabled: bool, kind: ItemKind, shortcut: Option<&Chord>) -> Props {
    let mut p = Props::new();
    p.insert("label", Prop::Str(label(text, None)));
    if !enabled {
        p.insert("enabled", Prop::Bool(false));
    }
    let toggle = match kind {
        ItemKind::Check(on) => Some(("checkmark", on)),
        ItemKind::Radio(on) => Some(("radio", on)),
        _ => None,
    };
    if let Some((kind, on)) = toggle {
        p.insert("toggle-type", Prop::Str(kind.into()));
        p.insert("toggle-state", Prop::Int(i32::from(on)));
    }
    if let Some(chord) = shortcut {
        p.insert("shortcut", Prop::Keys(shortcut_keys(chord)));
        p.insert("x-moonui-shortcut-text", Prop::Str(chord.display(Platform::Linux)));
    }
    p
}

fn submenu_props(text: String, enabled: bool) -> Props {
    let mut p = Props::new();
    p.insert("label", Prop::Str(text));
    if !enabled {
        p.insert("enabled", Prop::Bool(false));
    }
    p.insert("children-display", Prop::Str("submenu".into()));
    p
}

/// One update's new tree, built beside the kept one.
#[derive(Default)]
struct Build {
    nodes: BTreeMap<i32, Entry>,
    choices: HashMap<i32, Choice>,
    /// Keys used so far: the same command twice gets a second key.
    seen: HashMap<String, usize>,
}

impl Tree {
    /// An empty menu bar (revision 0), so a client that asks before the first update gets a valid root.
    pub fn new() -> Tree {
        let mut root = Props::new();
        root.insert("children-display", Prop::Str("submenu".into()));
        Tree { ids: HashMap::new(), next: 1, nodes: BTreeMap::from([(0, Entry { props: root, children: Vec::new() })]), choices: HashMap::new(), revision: 0 }
    }

    fn id_for(&mut self, key: String) -> i32 {
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.next;
        self.next += 1;
        self.ids.insert(key, id);
        id
    }

    /// Item keys: a command item is its command (so it keeps its id when relabelled or moved), a submenu its
    /// parent's key and English title, a heading likewise, a separator its parent's key and which one it is.
    fn walk(&mut self, parent: &str, nodes: &[Node], out: &mut Build) -> Vec<i32> {
        let mut kids = Vec::new();
        let mut separators = 0;
        for node in nodes {
            let base = match node {
                Node::Item(item) => format!("c:{}", item.command.key()),
                Node::Separator => {
                    separators += 1;
                    format!("{parent}/-{separators}")
                }
                Node::Submenu { label, english, .. } => format!("{parent}/>{}", english.as_deref().unwrap_or(label)),
                Node::Heading(text) => format!("{parent}/#{text}"),
                // AppKit's own items (Services, Zoom, …) exist only in the macOS layout.
                _ => continue,
            };
            let n = out.seen.entry(base.clone()).or_insert(0);
            *n += 1;
            let key = if *n > 1 { format!("{base}#{n}") } else { base };
            let id = self.id_for(key.clone());
            let entry = match node {
                Node::Item(item) => {
                    out.choices.insert(
                        id,
                        Choice { command: item.command.clone(), shortcut: item.shortcut, layout_shortcut: item.layout_shortcut, alternate: item.alternate.clone() },
                    );
                    Entry { props: item_props(&item.label, item.enabled, item.kind, item.shortcut.as_ref()), children: Vec::new() }
                }
                Node::Separator => Entry { props: Props::from([("type", Prop::Str("separator".into()))]), children: Vec::new() },
                Node::Submenu { label: text, children, enabled, .. } => {
                    let children = self.walk(&key, children, out);
                    Entry { props: submenu_props(label(text, None), *enabled), children }
                }
                // A caption over the rows after it: a disabled item.
                Node::Heading(text) => Entry { props: item_props(text, false, ItemKind::Plain, None), children: Vec::new() },
                _ => continue,
            };
            out.nodes.insert(id, entry);
            kids.push(id);
        }
        kids
    }

    /// Replace the tree with `bar` and say what changed. `mnemonics` gives the top-level menus their access
    /// letters by English title, as the in-window bar does.
    pub fn update(&mut self, bar: &MenuBar, mnemonics: &[(&str, char)]) -> Changes {
        let mut out = Build::default();
        let mut top = Vec::new();
        let mut taken: Vec<char> = Vec::new();
        for menu in &bar.menus {
            let english = menu.english.as_deref().unwrap_or(&menu.title);
            let key = format!("m:{english}");
            let id = self.id_for(key.clone());
            let children = self.walk(&key, &menu.children, &mut out);
            // A title takes its letter only when no earlier title took it, and only when its label has it.
            let letter = mnemonics
                .iter()
                .find(|(title, _)| *title == english)
                .map(|(_, c)| *c)
                .filter(|c| !taken.contains(c) && menu.title.chars().any(|t| t.eq_ignore_ascii_case(c)));
            taken.extend(letter);
            out.nodes.insert(id, Entry { props: submenu_props(label(&menu.title, letter), true), children });
            top.push(id);
        }
        let mut root = Props::new();
        root.insert("children-display", Prop::Str("submenu".into()));
        out.nodes.insert(0, Entry { props: root, children: top });

        let mut changes = Changes::default();
        let mut moved = Vec::new();
        for (id, entry) in &out.nodes {
            let Some(old) = self.nodes.get(id) else { continue };
            if old.children != entry.children {
                moved.push(*id);
            }
            let updated: Props = entry.props.iter().filter(|(k, v)| old.props.get(*k) != Some(*v)).map(|(k, v)| (*k, v.clone())).collect();
            if !updated.is_empty() {
                changes.updated.push((*id, updated));
            }
            let removed: Vec<&'static str> = old.props.keys().filter(|k| !entry.props.contains_key(*k)).copied().collect();
            if !removed.is_empty() {
                changes.removed.push((*id, removed));
            }
        }
        if !moved.is_empty() {
            self.revision += 1;
            // One changed submenu: clients reload only that one; otherwise everything.
            let parent = if moved.len() == 1 { moved[0] } else { 0 };
            changes.layout = Some((self.revision, parent));
        }
        self.nodes = out.nodes;
        self.choices = out.choices;
        changes
    }

    /// The command item `id` when it can be clicked now.
    pub fn clickable(&self, id: i32) -> Option<&Choice> {
        let entry = self.nodes.get(&id)?;
        (entry.props.get("enabled") != Some(&Prop::Bool(false))).then(|| self.choices.get(&id)).flatten()
    }
}

#[cfg(test)]
#[path = "dbusmenu_tests.rs"]
mod tests;
