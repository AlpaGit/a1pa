//! A connector head's menu in the model list (a right click on it): the account taken out of
//! the automatic switch's rotation, or put back (docs/CONNECTORS.md §4). The same gesture is in
//! the settings and the palette.

use alpaa_ui::{IconName, MenuItem, PointerMenu};
use gpui::{Context, Pixels, Point, Window};

use super::Composer;
use crate::strings as s;

impl Composer {
    /// Opens the menu of connector `id`'s head where the pointer is: its one item takes the
    /// account out of the rotation (`out` false), or puts it back.
    pub(super) fn open_rotation_menu(
        &mut self,
        id: &str,
        out: bool,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.rotation_menu.take() {
            open.close(window, cx);
        }
        alpaa_ui::focus::note_pointer(window, cx);
        // Short: the head it opens on names the account.
        let label = match out {
            true => s::switch_put_back(),
            false => s::switch_take_out(),
        };
        // Owned by the item's handler: the connector it acts on and a handle back.
        let (connector, weak) = (id.to_string(), cx.entity().downgrade());
        let item = MenuItem::new(label)
            .icon(IconName::RefreshCw)
            .on_select(move |_, cx| {
                // Cloned: the change names the connector, the handler keeps its own.
                let change = alpaa_engine::setting_list::SwitchChange::Out {
                    connector: connector.clone(),
                    out: !out,
                };
                weak.update(cx, |this, cx| {
                    this.model.read(cx).engine.switch_change(change);
                    cx.notify();
                })
                .ok();
            });
        self.rotation_menu = Some(PointerMenu::open(
            vec![item.into()],
            Some(at),
            window,
            cx,
            |this: &mut Composer, window, cx| {
                if let Some(menu) = this.rotation_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }
}
