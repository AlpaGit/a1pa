//! What is left to do in the folders of a conversation (`alpaa_engine::unfinished`): each linked
//! folder's TEMP markers as the engine told them, looked at again when a conversation shows and
//! when the window comes back; a marker opened in the editor its project goes by.

use std::path::{Path, PathBuf};

use alpaa_engine::unfinished::{Mark, Marks};
use gpui::Context;

use super::Model;

impl Model {
    /// A folder's markers found again: kept, none for a folder that has none.
    pub(super) fn unfinished_found(&mut self, marks: Marks, cx: &mut Context<Model>) {
        match marks.count() {
            0 => {
                self.unfinished.remove(&marks.folder);
            }
            // Owned: the map keeps the folder, the list kept with it.
            _ => {
                self.unfinished.insert(marks.folder.clone(), marks);
            }
        }
        cx.notify();
    }

    /// The folders of conversation `id` looked at again for their markers (the engine leaves
    /// alone one it looked at within the last seconds): it shows, or the window came back.
    pub fn look_unfinished(&self, id: Option<&str>) {
        if let Some(id) = id {
            self.engine.look_unfinished(id);
        }
    }

    /// The markers of folder `folder`, when it has some.
    pub fn unfinished_in(&self, folder: &Path) -> Option<&Marks> {
        self.unfinished.get(folder)
    }

    /// How many markers the folders of conversation `id` hold.
    pub fn unfinished_count(&self, id: Option<&str>) -> usize {
        let Some(m) = id.and_then(|id| self.meta(id)) else {
            return 0;
        };
        m.folders
            .iter()
            .filter_map(|f| self.unfinished.get(f))
            .map(Marks::count)
            .sum()
    }

    /// Marker `mark` of folder `folder` opened at its line in the editor its project goes by,
    /// else with the system's app; one that does not start is said by the notice.
    pub fn open_mark(&mut self, folder: &Path, mark: &Mark, cx: &mut Context<Model>) {
        // Owned: the opening runs off the window's thread with its own paths.
        let key: Option<PathBuf> = Some(self.projects.of(folder).to_path_buf());
        let opened = self.engine.open_at(folder.join(&mark.file), mark.line, key);
        cx.spawn(async move |this, cx| {
            let Some((name, why)) = opened.await else {
                return;
            };
            this.update(cx, |_, cx| {
                let line = alpaa_engine::unfinished::said::not_opened_line(&name, &why);
                cx.emit(super::Change::Told(line));
            })
            .ok();
        })
        .detach();
    }
}
