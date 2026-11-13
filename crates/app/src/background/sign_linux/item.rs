//! The sign on the bus: `org.kde.StatusNotifierItem` (what the tray reads, and its clicks) and its
//! menu, `com.canonical.dbusmenu`: first the line of what keeps a1pa working (shown, not clicked:
//! GNOME's tray shows no tooltip), then Open and Quit.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, StructureBuilder, Value};

use super::super::Asked;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
/// The menu's items (0 is its root).
const LINE: i32 = 1;
const OPEN: i32 = 2;
const QUIT: i32 = 3;

/// The item and its menu on the connection being built, the item saying `line`.
pub(super) fn serve(
    builder: zbus::connection::Builder<'_>,
    line: String,
) -> zbus::Result<zbus::connection::Builder<'_>> {
    // Copied: the item's tooltip and the menu's first line each keep it (a few words).
    let menu = Menu {
        line: line.clone(),
        revision: AtomicU32::new(1),
    };
    builder
        .serve_at(ITEM_PATH, Item { line })?
        .serve_at(MENU_PATH, menu)
}

/// The item and its menu say `line` now, told to the tray.
pub(super) async fn retell(conn: &zbus::Connection, line: String) -> zbus::Result<()> {
    let server = conn.object_server();
    let menu = server.interface::<_, Menu>(MENU_PATH).await?;
    let revision = {
        let mut menu = menu.get_mut().await;
        // Copied: as above.
        menu.line = line.clone();
        menu.revision.fetch_add(1, Ordering::Relaxed) + 1
    };
    Menu::layout_updated(menu.signal_emitter(), revision, 0).await?;
    let item = server.interface::<_, Item>(ITEM_PATH).await?;
    item.get_mut().await.line = line;
    Item::new_tool_tip(item.signal_emitter()).await
}

/// `org.kde.StatusNotifierItem`.
struct Item {
    /// What keeps a1pa working, as the tooltip says it.
    line: String,
}

/// An icon as the specification carries it: width, height, ARGB32 in network byte order.
type Pixmap = (i32, i32, Vec<u8>);

/// a1pa's icon at the sizes a tray draws (the same files the desktop entry installs), decoded once
/// for the process.
fn icons() -> &'static [Pixmap] {
    static ICONS: OnceLock<Vec<Pixmap>> = OnceLock::new();
    ICONS.get_or_init(|| {
        const SIZES: [&[u8]; 3] = [
            include_bytes!("../../../../../packaging/linux/icons/hicolor/24x24/apps/a1pa.png"),
            include_bytes!("../../../../../packaging/linux/icons/hicolor/32x32/apps/a1pa.png"),
            include_bytes!("../../../../../packaging/linux/icons/hicolor/48x48/apps/a1pa.png"),
        ];
        // Allocated: the three sizes, once for the process.
        SIZES
            .iter()
            .filter_map(|png| {
                image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()
            })
            .map(|img| {
                // Allocated: the pixels as RGBA, once per size, to reorder them.
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                (w as i32, h as i32, argb(rgba.as_raw()))
            })
            .collect()
    })
}

/// The icon's name where the desktop entry's icons are installed, else none (the tray then draws
/// the pixmaps, never a missing icon): looked for once in the XDG data folders.
fn icon_name() -> &'static str {
    static NAME: OnceLock<&'static str> = OnceLock::new();
    NAME.get_or_init(|| {
        // Allocated: a few paths, once for the process, to look for the icon file.
        let home = std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")));
        let dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|d| !d.is_empty())
            // Owned: the default folders, as the specification gives them.
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        let installed = home
            .into_iter()
            .chain(dirs.split(':').map(std::path::PathBuf::from))
            .any(|d| d.join("icons/hicolor/48x48/apps/a1pa.png").is_file());
        if installed { "a1pa" } else { "" }
    })
}

/// RGBA pixels as the specification's ARGB32 in network byte order (alpha first).
fn argb(rgba: &[u8]) -> Vec<u8> {
    // Allocated: the icon's bytes in the tray's order, once per size.
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    out
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    /// A click on the icon: a1pa opens.
    fn activate(&self, _x: i32, _y: i32) {
        open();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        open();
    }

    /// The tray shows the menu itself (`Menu`): nothing to do here.
    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: String) {}

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "a1pa"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "a1pa"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        icon_name()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        // Copied: the reply owns what the tray reads (a few KB, read rarely).
        icons().to_vec()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    /// Its title is what keeps a1pa working.
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        // Owned: the reply's fields (the line, a few words).
        (String::new(), Vec::new(), self.line.clone(), String::new())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Open: the window comes back, never quit under it meanwhile.
fn open() {
    super::super::opening();
    let _ = super::channel().0.send(Asked::Open);
}

/// `com.canonical.dbusmenu`.
struct Menu {
    /// What keeps a1pa working, the menu's first line.
    line: String,
    /// Raised each time the line changes: the tray reads the layout again.
    revision: AtomicU32,
}

/// A menu item as the specification lays it out: its id, its properties, its children.
type Laid = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

impl Menu {
    /// The menu's layout under `parent` (only the root has children).
    fn layout(&self, parent: i32) -> Laid {
        match parent {
            0 => {
                // Allocated: the three items, once per layout asked.
                let children = [LINE, OPEN, QUIT]
                    .into_iter()
                    .filter_map(|id| self.child(id).ok())
                    .collect();
                (0, self.properties(0), children)
            }
            id => (id, self.properties(id), Vec::new()),
        }
    }

    fn child(&self, id: i32) -> zbus::zvariant::Result<OwnedValue> {
        let laid = StructureBuilder::new()
            .add_field(id)
            .add_field(self.properties(id))
            .add_field(Vec::<Value>::new())
            .build()?;
        OwnedValue::try_from(Value::from(laid))
    }

    /// An item's properties: the line (shown, not clicked), Open and Quit with their labels, the
    /// root's way of showing its children.
    fn properties(&self, id: i32) -> HashMap<String, OwnedValue> {
        use alpaa_engine::background::said;
        let value = |v: Value<'_>| OwnedValue::try_from(v).ok();
        // Allocated: a few properties, once per item asked.
        let mut out = HashMap::new();
        let mut put = |k: &str, v: Option<OwnedValue>| {
            if let Some(v) = v {
                // Owned: the reply's keys.
                out.insert(k.to_string(), v);
            }
        };
        let label = match id {
            0 => {
                put("children-display", value(Value::from("submenu")));
                return out;
            }
            LINE => self.line.as_str(),
            OPEN => said::bg_open(),
            QUIT => said::bg_quit(),
            _ => return out,
        };
        put("label", value(Value::from(label)));
        put("enabled", value(Value::from(id != LINE)));
        out
    }
}

/// A menu item clicked: Open as a click on the icon, Quit to the app.
fn pick(id: i32) {
    match id {
        OPEN => open(),
        QUIT => {
            let _ = super::channel().0.send(Asked::Quit);
        }
        _ => {}
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, Laid) {
        (
            self.revision.load(Ordering::Relaxed),
            self.layout(parent_id),
        )
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        // Allocated: the reply, the few items asked.
        ids.into_iter()
            .filter(|id| (0..=QUIT).contains(id))
            .map(|id| (id, self.properties(id)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        self.properties(id)
            .remove(&name)
            .ok_or(zbus::fdo::Error::InvalidArgs(name))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        if event_id == "clicked" {
            pick(id);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in &events {
            if event_id == "clicked" {
                pick(*id);
            }
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Type;

    /// The tray reads the icon alpha first, and the menu as the specification lays it out: the
    /// line first, not clickable, then Open and Quit.
    #[test]
    fn the_sign_speaks_the_trays_language() {
        use alpaa_engine::background::said;
        // The menu's words and the ones compared, in one language whatever the other tests set.
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
        assert_eq!(
            argb(&[1, 2, 3, 4, 5, 6, 7, 8]),
            vec![4, 1, 2, 3, 8, 5, 6, 7]
        );
        assert_eq!(<(u32, Laid)>::SIGNATURE.to_string(), "(u(ia{sv}av))");
        let menu = Menu {
            line: "a1pa works: 1 conversation".into(),
            revision: AtomicU32::new(1),
        };
        let (id, props, children) = menu.layout(0);
        assert_eq!(id, 0);
        assert!(props.contains_key("children-display"));
        let items: Vec<(i32, String, bool)> = children
            .iter()
            .map(|child| {
                assert_eq!(child.value_signature().to_string(), "(ia{sv}av)");
                let s: zbus::zvariant::Structure = child.try_clone().unwrap().try_into().unwrap();
                let fields = s.into_fields();
                let id: i32 = fields[0].try_clone().unwrap().try_into().unwrap();
                let props: HashMap<String, OwnedValue> =
                    fields[1].try_clone().unwrap().try_into().unwrap();
                let label: String = props["label"].try_clone().unwrap().try_into().unwrap();
                let enabled: bool = props["enabled"].try_clone().unwrap().try_into().unwrap();
                (id, label, enabled)
            })
            .collect();
        assert_eq!(
            items,
            vec![
                (LINE, "a1pa works: 1 conversation".to_string(), false),
                (OPEN, said::bg_open().to_string(), true),
                (QUIT, said::bg_quit().to_string(), true),
            ]
        );
    }
}
