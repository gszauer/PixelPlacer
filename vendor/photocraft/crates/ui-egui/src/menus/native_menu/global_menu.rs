//! Linux: the menus in the desktop's global menu bar (Moonlighter's), the way global-menu desktops do it.
//! The menus are exported over the session bus as `com.canonical.dbusmenu` at `/MenuBar` (the tree and its
//! diffs are [`super::dbusmenu`]), and the window is announced through
//! `com.canonical.AppMenu.Registrar.RegisterWindow(window id, "/MenuBar")`; the registrar knows the bus name
//! from the call's sender. A click comes back as `Event(id, "clicked")` and becomes the driver's
//! [`Event::Click`], which the app fires like a click in the in-window bar.
//!
//! Wayland has no window ids, so the window id is the process id; the shell matches it to the toplevel by
//! the Wayland client's pid. PixelPlacer has one main window per process.
//!
//! When: `MOONUI_GLOBAL_MENU=0` never exports; `=1` exports and takes the menus out of the window even before
//! a registrar shows up; unset (the default) exports, and the menus leave the window only while a registrar
//! owns its bus name. Without one (no global menu bar, or the shell restarting) the in-window bar stays.
//! Keys stay with the window: the exported shortcuts are only shown.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use craft::keymap::Mods;
use craft::menu::{Backend, Dispatch, Event, MenuBar};
use serde::ser::{Serialize, SerializeStruct, Serializer};
use zbus::blocking::Connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Signature, Type, Value};

use super::dbusmenu::{Choice, Prop, Props, Tree};

const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const REGISTRAR_PATH: &str = "/com/canonical/AppMenu/Registrar";
const MENU_PATH: &str = "/MenuBar";
const IFACE: &str = "com.canonical.dbusmenu";

/// A registrar has the window (or `MOONUI_GLOBAL_MENU=1`): the in-window bar leaves its menus to the shell.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Whether the desktop's menu bar shows the menus now.
pub(super) fn shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// What the bus thread hands the driver: a chosen item, or a menu opening.
enum Pending {
    Chosen(Choice),
    Opened,
}

/// The tree and the events, shared with zbus's thread, which answers the shell's calls.
#[derive(Default)]
struct Shared {
    tree: Tree,
    pending: Vec<Pending>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn owned(p: &Prop) -> Option<OwnedValue> {
    let v = match p {
        Prop::Str(s) => Value::from(s.as_str()),
        Prop::Bool(b) => Value::from(*b),
        Prop::Int(i) => Value::from(*i),
        Prop::Keys(k) => Value::from(k.clone()),
    };
    v.try_to_owned().ok()
}

/// The properties named (none: all).
fn props_dict(props: &Props, names: &[String]) -> HashMap<String, OwnedValue> {
    props.iter().filter(|(k, _)| names.is_empty() || names.iter().any(|n| n == *k)).filter_map(|(k, v)| Some(((*k).to_owned(), owned(v)?))).collect()
}

/// A layout item, `(ia{sv}av)`: the children are variants holding the same structure.
struct LayoutItem {
    id: i32,
    props: HashMap<String, OwnedValue>,
    children: Vec<LayoutItem>,
}

impl Type for LayoutItem {
    const SIGNATURE: &'static Signature = &Signature::static_structure(&[i32::SIGNATURE, <HashMap<String, OwnedValue>>::SIGNATURE, <Vec<OwnedValue>>::SIGNATURE]);
}

impl Serialize for LayoutItem {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let kids: Vec<zbus::zvariant::SerializeValue<'_, LayoutItem>> = self.children.iter().map(zbus::zvariant::SerializeValue).collect();
        let mut st = s.serialize_struct("LayoutItem", 3)?;
        st.serialize_field("id", &self.id)?;
        st.serialize_field("props", &self.props)?;
        st.serialize_field("children", &kids)?;
        st.end()
    }
}

/// `depth` -1: everything below `id`; 0: the item alone.
fn layout(tree: &Tree, id: i32, depth: i32, names: &[String]) -> Option<LayoutItem> {
    let entry = tree.nodes.get(&id)?;
    let children = if depth == 0 { Vec::new() } else { entry.children.iter().filter_map(|c| layout(tree, *c, depth - 1, names)).collect() };
    Some(LayoutItem { id, props: props_dict(&entry.props, names), children })
}

struct DbusMenu {
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenu {
    fn get_layout(&self, parent_id: i32, recursion_depth: i32, property_names: Vec<String>) -> zbus::fdo::Result<(u32, LayoutItem)> {
        let shared = lock(&self.shared);
        let item = layout(&shared.tree, parent_id, recursion_depth, &property_names).ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no menu item {parent_id}")))?;
        Ok((shared.tree.revision, item))
    }

    fn get_group_properties(&self, ids: Vec<i32>, property_names: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let shared = lock(&self.shared);
        let nodes = &shared.tree.nodes;
        // No ids: every item.
        let ids: Vec<i32> = if ids.is_empty() { nodes.keys().copied().collect() } else { ids };
        ids.iter().filter_map(|id| nodes.get(id).map(|n| (*id, props_dict(&n.props, &property_names)))).collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let shared = lock(&self.shared);
        shared.tree.nodes.get(&id).and_then(|n| n.props.get(name.as_str())).and_then(owned).ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name} on {id}")))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) -> zbus::fdo::Result<()> {
        if self.handle(id, &event_id) { Ok(()) } else { Err(zbus::fdo::Error::InvalidArgs(format!("no menu item {id}"))) }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        events.iter().filter(|(id, event, _, _)| !self.handle(*id, event)).map(|e| e.0).collect()
    }

    /// The tree is synced every frame, so there is nothing to refresh.
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        let shared = lock(&self.shared);
        (Vec::new(), ids.into_iter().filter(|i| !shared.tree.nodes.contains_key(i)).collect())
    }

    #[zbus(signal)]
    async fn layout_updated(e: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn items_properties_updated(
        e: &SignalEmitter<'_>,
        updated_props: Vec<(i32, HashMap<String, OwnedValue>)>,
        removed_props: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_activation_requested(e: &SignalEmitter<'_>, id: i32, timestamp: u32) -> zbus::Result<()>;

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".into()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".into()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
}

impl DbusMenu {
    /// A click on an enabled command item waits for the driver's next poll, and wakes the app for it; an
    /// opening menu is reported once; other events ("closed", "hovered") do nothing. `false`: no such item.
    fn handle(&self, id: i32, event: &str) -> bool {
        let mut shared = lock(&self.shared);
        if !shared.tree.nodes.contains_key(&id) {
            return false;
        }
        let pending = match event {
            "clicked" => shared.tree.clickable(id).cloned().map(Pending::Chosen),
            "opened" => Some(Pending::Opened),
            _ => None,
        };
        if let Some(p) = pending {
            shared.pending.push(p);
            drop(shared);
            self.ctx.request_repaint();
        }
        true
    }
}

/// The dbusmenu export as craft-menu's [`Backend`].
pub(super) struct GlobalMenu {
    conn: Connection,
    shared: Arc<Mutex<Shared>>,
    dispatch: Dispatch,
}

/// Whether to export (`MOONUI_GLOBAL_MENU`): `None` off, `Some(true)` forced on.
fn mode() -> Option<bool> {
    match std::env::var("MOONUI_GLOBAL_MENU").as_deref() {
        Ok("0") => None,
        Ok("1") => Some(true),
        _ => Some(false),
    }
}

fn register(conn: &Connection, window_id: u32) -> bool {
    let path = ObjectPath::from_static_str_unchecked(MENU_PATH);
    conn.call_method(Some(REGISTRAR), REGISTRAR_PATH, Some(REGISTRAR), "RegisterWindow", &(window_id, path)).is_ok()
}

fn registrar_present(conn: &Connection) -> bool {
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else { return false };
    REGISTRAR.try_into().ok().and_then(|name| dbus.name_has_owner(name).ok()).unwrap_or(false)
}

impl GlobalMenu {
    /// Exports the menus and announces the window, now and whenever a registrar appears later. `None` when
    /// it is turned off or there is no session bus.
    pub(super) fn start(ctx: &egui::Context) -> Option<GlobalMenu> {
        let forced = mode()?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let menu = DbusMenu { shared: shared.clone(), ctx: ctx.clone() };
        let conn = zbus::blocking::connection::Builder::session().ok()?.serve_at(MENU_PATH, menu).ok()?.build().ok()?;
        let window_id = std::process::id();
        let shown = move |registered: bool| {
            SHOWN.store(forced || registered, Ordering::SeqCst);
        };
        // Watch the registrar's name before asking, so one that starts in between isn't missed.
        let changes = zbus::blocking::fdo::DBusProxy::new(&conn).and_then(|d| d.receive_name_owner_changed_with_args(&[(0, REGISTRAR)]));
        if let Ok(changes) = changes {
            let (conn, ctx) = (conn.clone(), ctx.clone());
            let watch = move || {
                for signal in changes {
                    let Ok(args) = signal.args() else { continue };
                    shown(args.new_owner().is_some() && register(&conn, window_id));
                    ctx.request_repaint();
                }
            };
            if let Err(e) = std::thread::Builder::new().name("global-menu".into()).spawn(watch) {
                log::warn!("menu: no registrar watch: {e}");
            }
        }
        shown(registrar_present(&conn) && register(&conn, window_id));
        Some(GlobalMenu { conn, shared, dispatch: Dispatch::default() })
    }
}

impl Backend for GlobalMenu {
    /// Brings the export up to date with `bar`; the changes go out as signals.
    fn sync(&mut self, bar: &MenuBar) {
        let changes = lock(&self.shared).tree.update(bar, &crate::menus::bar::TOP_PREFERRED);
        if !changes.updated.is_empty() || !changes.removed.is_empty() {
            let updated: Vec<(i32, HashMap<String, OwnedValue>)> = changes.updated.iter().map(|(id, p)| (*id, props_dict(p, &[]))).collect();
            let removed: Vec<(i32, Vec<String>)> = changes.removed.iter().map(|(id, r)| (*id, r.iter().map(|s| (*s).to_owned()).collect())).collect();
            let _ = self.conn.emit_signal(None::<&str>, MENU_PATH, IFACE, "ItemsPropertiesUpdated", &(updated, removed));
        }
        if let Some((revision, parent)) = changes.layout {
            let _ = self.conn.emit_signal(None::<&str>, MENU_PATH, IFACE, "LayoutUpdated", &(revision, parent));
        }
    }

    /// The clicks since the last call, as the driver judges them now: a mouse click with no modifiers.
    fn drain(&mut self) -> Vec<Event> {
        let pending = std::mem::take(&mut lock(&self.shared).pending);
        pending
            .into_iter()
            .map(|p| match p {
                Pending::Chosen(c) => self.dispatch.chosen(&c.command, c.shortcut.as_ref(), c.layout_shortcut, false, Mods::NONE, c.alternate.as_ref()),
                Pending::Opened => Event::Opened,
            })
            .collect()
    }

    fn attach(&mut self, dispatch: Dispatch) {
        self.dispatch = dispatch;
    }
}
