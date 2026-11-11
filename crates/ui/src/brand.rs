//! Providers' brand marks (Simple Icons, CC0, and OpenAI's own mark, `assets/brands/README.md`),
//! beside the one icon set: each names its provider, drawn as one muted color at an icon's size,
//! never in its brand's colors (AGENTS.md §4). A provider with no mark gets a neutral icon of
//! ours, never a lookalike.

use gpui::{App, Hsla, IntoElement, RenderOnce, Styled, Window, svg};

use crate::icon::{Icon, IconName, IconSize};
use crate::theme::ActiveTheme;

macro_rules! brands {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// Every brand mark of the app, named as Simple Icons names it.
        // Copy: a tag, passed by value like an icon's name.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Brand {
            $($variant),*
        }

        impl Brand {
            pub const ALL: &'static [Brand] = &[$(Brand::$variant),*];

            /// Its name in Simple Icons.
            pub const fn slug(self) -> &'static str {
                match self {
                    $(Brand::$variant => $file),*
                }
            }

            /// The asset path served by [`crate::Assets`].
            pub const fn path(self) -> &'static str {
                match self {
                    $(Brand::$variant => concat!("brands/", $file, ".svg")),*
                }
            }

            pub(crate) const fn svg(self) -> &'static [u8] {
                match self {
                    $(Brand::$variant => include_bytes!(concat!("../assets/brands/", $file, ".svg"))),*
                }
            }

            /// A mark by its Simple Icons name.
            pub fn from_slug(slug: &str) -> Option<Brand> {
                Brand::ALL.iter().copied().find(|b| b.slug() == slug)
            }

            pub(crate) fn from_path(path: &str) -> Option<Brand> {
                Brand::ALL.iter().copied().find(|b| b.path() == path)
            }
        }
    };
}

brands! {
    Anthropic => "anthropic",
    Cursor => "cursor",
    DeepSeek => "deepseek",
    GithubCopilot => "githubcopilot",
    Google => "google",
    GoogleGemini => "googlegemini",
    JetBrains => "jetbrains",
    Kimi => "kimi",
    LmStudio => "lmstudio",
    MistralAi => "mistralai",
    Ollama => "ollama",
    OpenAi => "openai",
    OpenCode => "opencode",
    OpenRouter => "openrouter",
    Qwen => "qwen",
    Vllm => "vllm",
}

/// A provider's mark: its brand's when there is one, else `fallback`, an icon of the set.
/// Decorative: the provider's name is always beside it.
#[derive(IntoElement)]
pub struct BrandMark {
    brand: Option<Brand>,
    fallback: IconName,
    size: IconSize,
    color: Option<Hsla>,
}

impl BrandMark {
    /// The mark named `slug` (Simple Icons' name), or `fallback` when there is none.
    pub fn new(slug: Option<&str>, fallback: IconName) -> Self {
        Self {
            brand: slug.and_then(Brand::from_slug),
            fallback,
            size: IconSize::default(),
            color: None,
        }
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// The muted text color unless another is given.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for BrandMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.theme().text_muted);
        match self.brand {
            // Filled shapes where the set draws strokes: a step smaller, so that it weighs as
            // much as an icon beside it.
            // At an icon's size, so that the names beside marks and icons line up.
            Some(brand) => svg()
                .path(brand.path())
                .size(self.size.pixels())
                .flex_none()
                .text_color(color)
                .into_any_element(),
            None => Icon::new(self.fallback)
                .size(self.size)
                .color(color)
                .into_any_element(),
        }
    }
}
