//! The "+" button at the composer's bottom left and its "Add" menu (`alpaa_engine::plus`): files,
//! the editor's selection, another conversation's context (`context`), the folder the
//! conversation works in (`folder`, also the chip over the field), Plan mode. Only what applies
//! shows. One menu at a time above the field; each takes the focus while it is open (arrows,
//! Enter, Escape) and gives it back where it was.

mod context;
mod folder;
mod track;

use std::time::{Duration, Instant};

use alpaa_core::Mode;
use alpaa_engine::plus::{Entry, Facts, entries, label};
use alpaa_ui::{
    ButtonSize, IconButton, IconName, Menu, MenuDismissed, MenuEntry, MenuItem, size, space,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Subscription,
    Window,
};

pub use folder::FOLDER_KEYS;
pub(crate) use track::{children_of, state_of};

use super::Composer;
use super::floats::above;
use crate::actions::{ATTACH_KEYS, EDITOR_KEYS};

/// The keys that open the "+" menu ("A" for add), as the keymap binds them.
pub const PLUS_KEYS: &str = "secondary-shift-a";

/// A click on a button right after a click outside closed its menu does not open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

/// The menus of the "+" button and of the folder chip, and the conversation picker.
#[derive(Default)]
pub(super) struct Adds {
    plus: Option<Open>,
    plus_closed: Option<Instant>,
    folder: Option<Open>,
    folder_closed: Option<Instant>,
    context: Option<context::Picker>,
    /// The track's menu (`track`).
    track: Option<Open>,
    track_closed: Option<Instant>,
}

/// A menu open: the conversation it was made for, where the focus goes back, and its dismissal
/// heard.
struct Open {
    /// The conversation shown when it opened: its rows act on that one, so it closes once
    /// another is shown (`close_stale_adds`).
    conv: Option<String>,
    menu: Entity<Menu>,
    /// The menu's focus, kept apart: a row's handler closes the menu while the menu is being
    /// updated, when it can't be read.
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    _dismissed: Subscription,
}

/// Opens `entries` as a menu that takes the focus (given back to `restore` when it closes); its
/// dismissal runs `closed` on the composer.
fn open_menu(
    entries: Vec<MenuEntry>,
    conv: Option<String>,
    restore: Option<FocusHandle>,
    closed: fn(&mut Composer, &mut Window, &mut Context<Composer>),
    window: &mut Window,
    cx: &mut Context<Composer>,
) -> Open {
    let menu = cx.new(|cx| Menu::new(entries, window, cx).width(size::PICKER_WIDTH));
    let dismissed = cx.subscribe_in(
        &menu,
        window,
        move |this: &mut Composer, _, _: &MenuDismissed, window, cx| closed(this, window, cx),
    );
    let focus = menu.read(cx).focus_handle(cx);
    Open {
        conv,
        menu,
        focus,
        restore,
        _dismissed: dismissed,
    }
}

impl Composer {
    /// Whether the conversation's agent works in Plan mode there, and whether it does now.
    fn plan_here(&self, cx: &gpui::App) -> (bool, bool) {
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return (false, false);
        };
        let offered = model.modes_offered(id).contains(&Mode::Plan);
        (offered, offered && model.mode_of(id).0 == Mode::Plan)
    }

    /// The "+" button, where the paperclip was.
    pub(crate) fn render_plus_button(&self, cx: &mut Context<Self>) -> AnyElement {
        IconButton::new(
            "plus-menu",
            IconName::Plus,
            alpaa_engine::plus::plus_title(),
        )
        .size(ButtonSize::Sm)
        .selected(self.adds.plus.is_some())
        .shortcut(PLUS_KEYS)
        // Its keys are wider than it: they end where it ends, clear of the model button's.
        .hint_end(true)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_plus(window, cx)))
        .into_any_element()
    }

    /// The "+" button and its keys: the menu opens, or closes.
    pub fn toggle_plus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .adds
            .plus_closed
            .take()
            .is_some_and(|t| t.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.adds.plus.is_some() {
            self.close_plus(window, cx);
            return;
        }
        let restore = self.close_others_for(window, cx);
        let entries = self.plus_entries(window, cx);
        // Copied: the menu outlives the model's borrow.
        let conv = self.draft_of.clone();
        self.adds.plus = Some(open_menu(
            entries,
            conv,
            restore,
            Self::close_plus,
            window,
            cx,
        ));
        cx.notify();
    }

    fn plus_entries(&self, window: &Window, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let model = self.model.read(cx);
        let here = self.draft_of.as_deref();
        let others = !alpaa_engine::plus::context::others(&model.list, here, "", 1).is_empty();
        let (plan, plan_on) = self.plan_here(cx);
        let facts = Facts {
            editor: true,
            others,
            plan,
        };
        // The chip's words, in the menu when the window is too narrow for the chip.
        let chip = (!folder::chip_shown(window)).then(|| self.folder_words(cx));
        let weak = cx.weak_entity();
        entries(facts)
            .into_iter()
            .map(|entry| {
                // Weak: a row's handler must not keep the composer alive.
                let weak = weak.clone();
                let item = MenuItem::new(label(entry));
                let item = match entry {
                    Entry::Files => item.icon(IconName::Paperclip).shortcut(ATTACH_KEYS),
                    Entry::Editor => item.icon(IconName::FileText).shortcut(EDITOR_KEYS),
                    Entry::Context => item.icon(IconName::MessageSquare),
                    // Too narrow a window for the chip: the folder says itself here, in the
                    // room its keys would take.
                    // Copied: one short line per menu opened, the row owns its words.
                    Entry::Folder => match chip.clone() {
                        Some(words) => item.icon(IconName::FolderOpen).detail(words),
                        None => item.icon(IconName::FolderOpen).shortcut(FOLDER_KEYS),
                    },
                    Entry::Goal => item.icon(IconName::Flag),
                    Entry::Browser => item
                        .icon(IconName::Link)
                        .shortcut(crate::browser_panel::TOGGLE_KEYS),
                    Entry::Plan => item.icon(IconName::Eye).checked(plan_on),
                };
                item.on_select(move |window, cx| {
                    weak.update(cx, |c, cx| c.run_plus(entry, window, cx)).ok();
                })
                .into()
            })
            .collect()
    }

    /// What a row of the "+" menu does.
    fn run_plus(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        match entry {
            Entry::Files => self.pick_files(window, cx),
            Entry::Editor => self.join_editor(cx),
            Entry::Context => self.open_context(window, cx),
            Entry::Folder => self.open_folder_menu(window, cx),
            Entry::Goal => self.open_goal(window, cx),
            Entry::Browser => window.defer(cx, |window, cx| {
                window.dispatch_action(Box::new(crate::actions::ToggleBrowser), cx)
            }),
            // Plan, or back to the mode before it: a shortcut, the mode's menu keeps the mode.
            Entry::Plan => self.act(cx, |m, cx| m.toggle_plan(cx)),
        }
    }

    fn close_plus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.adds.plus.take() {
            self.adds.plus_closed = Some(Instant::now());
            self.give_focus_back(open, window, cx);
            cx.notify();
        }
    }

    /// Every menu above the field but the one opening: one at a time.
    pub(super) fn close_other_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_model_menus(window, cx);
        self.close_mode_menu(window, cx);
        self.close_stash(cx);
        self.close_adds(window, cx);
        self.close_recall(window, cx);
        self.close_goto(window, cx);
    }

    /// The "+" menu, the folder menu and the conversation picker, closed.
    pub(super) fn close_adds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_plus(window, cx);
        self.close_folder_menu(window, cx);
        self.close_context(window, cx);
        self.close_track(window, cx);
    }

    /// What floats above the card from here, added to `out`: the "+" menu, the conversation
    /// picker, the folder menu when the chip has no room (it floats above the chip otherwise),
    /// each over the whole composer, never over what is being written.
    pub(super) fn adds_floats(
        &mut self,
        out: &mut Vec<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_stale_adds(window, cx) {
            return;
        }
        let lift = self.float_lift(window);
        // Shared, not copied: an entity's handle, the menu drawn where it floats.
        if let Some(open) = &self.adds.plus {
            out.push(above(open.menu.clone(), lift));
        }
        if !folder::chip_shown(window)
            && let Some(open) = &self.adds.folder
        {
            out.push(above(open.menu.clone(), lift));
        }
        if let Some(picker) = self.render_context(window, cx) {
            out.push(above(picker, lift));
        }
    }

    /// How far above the card's top what floats over the composer is anchored: over the folder
    /// chip too while it shows (its row's height), so that nothing peeks out from under a menu.
    pub(crate) fn float_lift(&self, window: &Window) -> gpui::Pixels {
        if folder::chip_shown(window) {
            -(size::CONTROL_SM + space::S1)
        } else {
            gpui::px(0.)
        }
    }
}

impl Composer {
    /// Closes every other menu, and says where the focus goes back once the one opening closes:
    /// where it was before the "+" menu when a row of it opens this one (that menu has it now),
    /// else where the others left it as they closed (each gives its own back).
    fn close_others_for(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<FocusHandle> {
        // Copied: a focus handle, kept past the "+" menu's closing.
        let handed = self.adds.plus.as_ref().map(|o| o.restore.clone());
        self.close_other_menus(window, cx);
        match handed {
            Some(restore) => restore,
            None => window.focused(cx),
        }
    }

    /// Whether what the "+" button opened was made for another conversation than the one shown
    /// (switched here or from another interface): then it closes, after this frame, and none of
    /// it is drawn.
    pub(super) fn close_stale_adds(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        let current = self.draft_of.as_deref();
        let stale = |conv: &Option<String>| conv.as_deref() != current;
        let adds = &self.adds;
        let gone = adds.plus.as_ref().is_some_and(|o| stale(&o.conv))
            || adds.folder.as_ref().is_some_and(|o| stale(&o.conv))
            || adds.track.as_ref().is_some_and(|o| {
                // Its last child detached or tidied elsewhere, and no subagent of its CLI to
                // show: the menu goes with the track.
                stale(&o.conv)
                    || current.is_none_or(|id| {
                        let model = self.model.read(cx);
                        alpaa_engine::subchats::track::children(&model.list, id).is_empty()
                            && model.agents_shown(id).is_empty()
                    })
            })
            || adds.context.as_ref().is_some_and(|p| stale(p.conv()));
        if gone {
            cx.defer_in(window, |this, window, cx| this.close_adds(window, cx));
        }
        gone
    }

    /// The focus back where it was when a menu opened, unless it moved on meanwhile (a row
    /// that opened another menu, which has it now).
    fn give_focus_back(&self, open: Open, window: &mut Window, cx: &mut Context<Self>) {
        if !open.focus.contains_focused(window, cx) {
            return;
        }
        match open.restore {
            Some(f) => window.focus(&f),
            None => self.focus(window, cx),
        }
    }
}
