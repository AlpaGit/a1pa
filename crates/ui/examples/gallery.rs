//! Every `alpaa_ui` component in one window, for visual review.
//!
//! Environment: `A1PA_THEME` (`dark` | `light`, default dark), `A1PA_WINDOW` (`WxH`,
//! default 1200x800), `A1PA_SCENARIO` (`gallery` | `components` | `text`, optionally
//! followed by `:<pixels>` to start scrolled down).

use alpaa_ui::{
    ActiveTheme, Appearance, Button, ButtonSize, ButtonVariant, FocusNavigation, Gauge, Icon,
    IconButton, IconButtonShape, IconName, Kbd, Markdown, Menu, MenuEntry, MenuItem, ScrollArea,
    StyledExt, TextArea, TextAreaEvent, TextSize, Toast, Tooltip, radius, size as token_size,
    space,
};
use gpui::{
    AnyView, App, AppContext, Application, Bounds, Context, Div, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, Styled,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div, point,
    prelude::FluentBuilder, px, size,
};

const SAMPLE: &str = r#"## Streaming, explained

A reply arrives in small pieces. The view **parses once per change**, keeps every settled block, and only re-reads the *last one*. Inline `code` stays readable, and links like [the CommonMark spec](https://spec.commonmark.org) open in the browser.

### What changes

1. Text appends at the end.
2. The tail is parsed again:
   - settled blocks are kept,
   - the last block is rebuilt.
3. Nothing above it moves.

- [x] Tables and quotes
- [ ] Syntax highlighting

> Calm interfaces separate with space and type first, and with lines last.

```rust
fn reparse_tail(&mut self, source: &str) {
    let first = self.first_unsettled(source);
    self.blocks.truncate(first);
}
```

| Block | Re-parsed while streaming | Cost |
|:--|:--|--:|
| Settled | Never | 0 |
| Last | On every delta | O(block) |

---

Plain URLs work too: https://zed.dev/docs."#;

const FILLED: &str = "Draft a short release note for the new composer.\nIt grows with the text, wraps long lines at the edge of the field, and scrolls once it reaches twelve lines.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Components,
    Text,
}

struct Gallery {
    page: Page,
    empty_input: Entity<TextArea>,
    filled_input: Entity<TextArea>,
    markdown: Entity<Markdown>,
    menu: Entity<Menu>,
    tooltips: Vec<AnyView>,
    left_scroll: ScrollHandle,
    right_scroll: ScrollHandle,
    last_event: SharedString,
    last_key: SharedString,
    _subscriptions: Vec<Subscription>,
}

impl Gallery {
    fn new(page: Page, scroll: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| Menu::new(menu_entries(), window, cx));
        let empty_input = cx.new(|cx| TextArea::new(window, cx).placeholder("Message a1pa"));
        let filled_input = cx.new(|cx| {
            let mut input = TextArea::new(window, cx).max_lines(4);
            input.set_text(FILLED, cx);
            input
        });
        let markdown = cx.new(|_| Markdown::new(SAMPLE));
        let mut subscriptions: Vec<Subscription> = [&empty_input, &filled_input]
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |this, _, event: &TextAreaEvent, cx| {
                    this.last_event = format!("{event:?}").into();
                    cx.notify();
                })
            })
            .collect();
        // Shows the last keystroke, to check scripted input reaches the window.
        subscriptions.push(cx.observe_keystrokes(|this, event, _, cx| {
            this.last_key = event.keystroke.unparse().into();
            cx.notify();
        }));
        empty_input.read(cx).focus(window);

        let left_scroll = ScrollHandle::new();
        let right_scroll = ScrollHandle::new();
        for handle in [&left_scroll, &right_scroll] {
            handle.set_offset(point(px(0.), px(-scroll)));
        }
        Self {
            page,
            empty_input,
            filled_input,
            markdown,
            menu,
            tooltips: vec![
                Tooltip::text("Copy code")(window, cx),
                Tooltip::with_shortcut("New chat", "secondary-n")(window, cx),
            ],
            left_scroll,
            right_scroll,
            last_event: "none".into(),
            last_key: "none".into(),
            _subscriptions: subscriptions,
        }
    }
}

fn menu_entries() -> Vec<MenuEntry> {
    let gauge = |value: f32| {
        move |_: &mut Window, _: &mut App| Gauge::new(value).width(px(48.)).into_any_element()
    };
    vec![
        MenuEntry::Header("Anthropic API".into()),
        MenuItem::new("Claude Opus")
            .detail("Work")
            .checked(true)
            .trailing(gauge(0.42))
            .into(),
        MenuItem::new("Claude Sonnet")
            .detail("Work")
            .trailing(gauge(0.12))
            .into(),
        MenuEntry::Separator,
        MenuEntry::Header("ChatGPT account".into()),
        MenuItem::new("GPT-5")
            .detail("Personal")
            .trailing(gauge(0.93))
            .into(),
        MenuItem::new("o3").detail("Personal").disabled(true).into(),
        MenuEntry::Separator,
        MenuItem::new("Connectors")
            .icon(IconName::Settings)
            .shortcut("secondary-,")
            .into(),
    ]
}

fn section(title: &'static str, cx: &App) -> Div {
    div().flex().flex_col().gap(space::S3).child(
        div()
            .text_scale(TextSize::Xs)
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().text_muted)
            .child(title),
    )
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(space::S2)
}

impl Gallery {
    fn components(&self, cx: &App) -> Div {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_col()
            .gap(space::S8)
            .p(space::S8)
            .child(
                section("Buttons", cx)
                    .child(
                        row()
                            .child(Button::new("b-send", "Send").primary())
                            .child(Button::new("b-cancel", "Cancel"))
                            .child(Button::new("b-skip", "Skip").ghost())
                            .child(Button::new("b-undo", "Undo").link()),
                    )
                    .child(
                        row()
                            .child(
                                Button::new("b-new", "New chat")
                                    .icon(IconName::Plus)
                                    .small(),
                            )
                            .child(
                                Button::new("b-retry", "Retry")
                                    .icon(IconName::RefreshCw)
                                    .ghost()
                                    .small(),
                            )
                            .child(Button::new("b-off", "Unavailable").small().disabled(true)),
                    ),
            )
            .child(
                section("Icon buttons", cx)
                    .child(
                        row()
                            .child(
                                IconButton::new("i-side", IconName::PanelLeft, "Toggle sidebar")
                                    .shortcut("secondary-b")
                                    .selected(true),
                            )
                            .child(IconButton::new("i-search", IconName::Search, "Search"))
                            .child(IconButton::new("i-new", IconName::Plus, "New chat"))
                            .child(IconButton::new("i-branch", IconName::GitBranch, "Branch"))
                            .child(IconButton::new("i-copy", IconName::Copy, "Copy"))
                            .child(IconButton::new("i-trash", IconName::Trash, "Delete"))
                            .child(IconButton::new("i-more", IconName::MoreHorizontal, "More"))
                            .child(
                                IconButton::new("i-off", IconName::Settings, "Settings")
                                    .disabled(true),
                            ),
                    )
                    .child(
                        row()
                            .child(
                                IconButton::new("i-send", IconName::ArrowUp, "Send")
                                    .variant(ButtonVariant::Primary)
                                    .shape(IconButtonShape::Circle)
                                    .size(ButtonSize::Md),
                            )
                            .child(
                                IconButton::new("i-stop", IconName::Stop, "Stop")
                                    .shortcut("escape")
                                    .variant(ButtonVariant::Secondary)
                                    .shape(IconButtonShape::Circle)
                                    .size(ButtonSize::Md),
                            ),
                    ),
            )
            .child(
                section("Icons", cx).child(
                    row().gap(space::S4).children(
                        IconName::ALL
                            .iter()
                            .map(|icon| Icon::new(*icon).color(theme.text_muted)),
                    ),
                ),
            )
            .child(
                section("Shortcuts and tooltips", cx)
                    .child(
                        row()
                            .gap(space::S4)
                            .child(Kbd::keystroke("secondary-k"))
                            .child(Kbd::keystroke("shift-enter"))
                            .child(Kbd::keystroke("escape"))
                            .child(Kbd::keystroke("secondary-shift-z")),
                    )
                    .child(row().items_start().children(self.tooltips.iter().cloned())),
            )
            .child(
                section("Usage", cx).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S4)
                        .w(px(320.))
                        .child(Gauge::new(0.32).label("5-hour window").value_label("32 %"))
                        .child(Gauge::new(0.68).label("Weekly").value_label("68 %"))
                        .child(Gauge::new(0.94).label("Monthly budget").value_label("94 %")),
                ),
            )
            .child(
                section("Toast", cx).child(
                    div().w(px(400.)).child(
                        Toast::new("toast", "Conversation moved to trash")
                            .icon(IconName::Trash)
                            .action("Undo", |_, _, _| {})
                            .on_dismiss(|_, _, _| {}),
                    ),
                ),
            )
            .child(section("Menu", cx).child(div().child(self.menu.clone())))
    }

    fn composer(&self, input: &Entity<TextArea>, id: &'static str, cx: &App) -> Div {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .w_full()
            .px(space::S4)
            .pt(space::S3)
            .pb(space::S2)
            .rounded(radius::LG)
            .bg(theme.bg_surface)
            .child(input.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        Button::new((id, 0usize), "Claude Opus")
                            .ghost()
                            .small()
                            .icon(IconName::Sparkles),
                    )
                    .child(
                        IconButton::new((id, 1usize), IconName::ArrowUp, "Send")
                            .shortcut("enter")
                            .variant(ButtonVariant::Primary)
                            .shape(IconButtonShape::Circle)
                            .size(ButtonSize::Md),
                    ),
            )
    }

    fn text(&self, cx: &App) -> Div {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_col()
            .gap(space::S8)
            .p(space::S8)
            .w_full()
            .max_w(token_size::READING_WIDTH + space::S8 * 2.)
            .child(
                section("Composer", cx)
                    .child(self.composer(&self.empty_input, "c-empty", cx))
                    .child(self.composer(&self.filled_input, "c-filled", cx))
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(format!(
                                "Last event: {}, last key: {}",
                                self.last_event, self.last_key
                            )),
                    ),
            )
            .child(section("Markdown", cx).child(self.markdown.clone()))
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // Side by side when there is room, one column otherwise.
        let narrow = window.viewport_size().width < px(1000.);
        let stacked = |this: &Self, cx: &App| {
            div().h_full().flex_1().min_w_0().child(
                ScrollArea::new("stacked")
                    .track_scroll(&this.left_scroll)
                    .child(this.components(cx))
                    .child(div().flex().justify_center().child(this.text(cx))),
            )
        };
        let left = |this: &Self, cx: &App| {
            div().h_full().min_w_0().bg(theme.bg_sidebar).child(
                ScrollArea::new("components")
                    .track_scroll(&this.left_scroll)
                    .child(this.components(cx)),
            )
        };
        let right = |this: &Self, cx: &App| {
            div().h_full().flex_1().min_w_0().child(
                ScrollArea::new("text")
                    .track_scroll(&this.right_scroll)
                    .child(div().flex().justify_center().child(this.text(cx))),
            )
        };
        div()
            .id("gallery")
            .focus_navigation()
            .size_full()
            .flex()
            .bg(theme.bg_app)
            .text_color(theme.text)
            .font_family(theme.font_ui.clone())
            .text_scale(TextSize::Md)
            .map(|root| match self.page {
                Page::Overview if narrow => root.child(stacked(self, cx)),
                Page::Overview => root
                    .child(left(self, cx).w(px(520.)).flex_none())
                    .child(right(self, cx)),
                Page::Components => root.child(left(self, cx).flex_1()),
                Page::Text => root.child(right(self, cx)),
            })
    }
}

fn main() {
    let light = std::env::var("A1PA_THEME").is_ok_and(|theme| theme == "light");
    let (width, height) = std::env::var("A1PA_WINDOW")
        .ok()
        .and_then(|value| {
            let (w, h) = value.split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        })
        .unwrap_or((1200., 800.));
    let scenario = std::env::var("A1PA_SCENARIO").unwrap_or_default();
    let (name, scroll) = scenario.split_once(':').unwrap_or((&scenario, "0"));
    let page = match name {
        "components" => Page::Components,
        "text" => Page::Text,
        _ => Page::Overview,
    };
    let scroll: f32 = scroll.parse().unwrap_or(0.);

    Application::new()
        .with_assets(alpaa_ui::Assets)
        .run(move |cx: &mut App| {
            alpaa_ui::init(cx);
            if light {
                alpaa_ui::theme::set_appearance(Appearance::Light, cx);
            }
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(480.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("a1pa UI".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            if let Err(error) = cx.open_window(options, |window, cx| {
                cx.new(|cx| Gallery::new(page, scroll, window, cx))
            }) {
                eprintln!("could not open the gallery window: {error}");
                cx.quit();
            }
            cx.activate(true);
        });
}
