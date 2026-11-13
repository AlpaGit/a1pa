//! What a view asks of the one that holds it: the workspace answers (open the settings, branch a
//! conversation…). Named once, so the views read plainly.

use alpaa_core::Pick;
use alpaa_engine::conversations::Out;
use gpui::{App, Window};

/// Asks for something with no argument: open the settings, the model picker.
pub type Hook = Option<Box<dyn Fn(&mut Window, &mut App)>>;
/// About a conversation: open it.
pub type IdHook = Option<Box<dyn Fn(String, &mut Window, &mut App)>>;
/// About a provider: open its row in the settings.
pub type ProviderHook =
    Option<Box<dyn Fn(&alpaa_engine::providers::ProviderId, &mut Window, &mut App)>>;
/// About a message and a text: edit it, ask for a new answer to it.
pub type MessageHook = Option<Box<dyn Fn(u64, String, &mut Window, &mut App)>>;
/// A branch of a conversation at a message, with the edited message there (words and chips).
pub type BranchHook = Option<Box<dyn Fn(String, u64, Out, Vec<Pick>, &mut Window, &mut App)>>;

/// What text selected in a reply is used for, from its menu: quoted in the composer, asked about
/// on the side, searched for in the conversations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionUse {
    Quote,
    Ask,
    Search,
    /// A command a reply writes, put at the start of the field (never sent).
    Command,
}

/// Text selected in a reply, used as its menu says. Shared (`Rc`, one thread): the menu takes it
/// out of the thread to call it once no view is being updated, since what it opens (the palette,
/// the side question) updates the thread in turn.
pub type SelectionHook = Option<SelectionUser>;
/// What takes text selected in a reply (a command it writes too), once taken out of its thread.
pub type SelectionUser = std::rc::Rc<dyn Fn(SelectionUse, String, &mut Window, &mut App)>;
