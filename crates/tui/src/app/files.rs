//! The files joined to the draft in the terminal (`alpaa_engine::clip`): paths pasted (what a
//! terminal makes of a drag and drop, or of a file manager's copy) and an image on the clipboard
//! (Ctrl+V, or a paste that brings no text) become attachments; they show above the field, and
//! Backspace in an empty field takes the last one back out.

use alpaa_engine::clip::{self, Clip};
use alpaa_engine::conversations::Attachment;

use super::App;
use crate::port::Port;

impl<P: Port> App<P> {
    /// The files joined to the shown conversation's draft.
    pub fn files(&self) -> &[Attachment] {
        self.current.as_deref().map_or(&[], |id| self.files_of(id))
    }

    /// The files joined to conversation `id`'s draft.
    pub(super) fn files_of(&self, id: &str) -> &[Attachment] {
        self.meta(id).map_or(&[], |m| m.files.as_slice())
    }

    /// How many files are being kept for the shown conversation.
    pub fn joining(&self) -> usize {
        self.current
            .as_deref()
            .and_then(|id| self.joining.get(id))
            .copied()
            .unwrap_or(0)
    }

    /// Joins `clips` to the shown conversation's draft: kept off the screen's thread.
    fn join(&mut self, clips: Vec<Clip>) {
        if let Some(id) = self.current.clone() {
            self.join_to(id, clips);
        }
    }

    /// Joins `clips` to conversation `id`'s draft.
    pub(super) fn join_to(&mut self, id: String, clips: Vec<Clip>) {
        *self.joining.entry(id.clone()).or_default() += clip::count(&clips);
        self.join_failed = None;
        self.editor_miss = None;
        self.port.join(&id, clips);
    }

    /// Ctrl+E: what is selected in the editor open beside a1pa, joined to the shown
    /// conversation's draft once read (`editor_read`); a chip on its way meanwhile.
    pub(super) fn attach_editor(&mut self) {
        // One read at a time: the editor keeps one client, a second would cut the first.
        if self.editor_reading.is_some() {
            return;
        }
        let Some(id) = self.current.clone() else {
            return;
        };
        // Copied: the status line names the conversation read for.
        self.editor_reading = Some(id.clone());
        *self.joining.entry(id.clone()).or_default() += 1;
        self.join_failed = None;
        self.editor_miss = None;
        // Copied: the read runs on another thread.
        let folders = self.folders().to_vec();
        self.port.read_editor(&id, folders);
    }

    /// What the editor brought for conversation `id`: joined, or why nothing is said under
    /// the composer.
    pub(super) fn editor_read(
        &mut self,
        id: String,
        picked: Result<Vec<Clip>, alpaa_engine::editor::Miss>,
    ) {
        self.editor_reading = None;
        if let Some(left) = self.joining.get_mut(&id) {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.joining.remove(&id);
            }
        }
        match picked {
            Ok(clips) => self.join_to(id, clips),
            Err(miss) => {
                self.editor_miss = Some((id.clone(), miss));
                // A send that waited for the selection does not go without it: the message
                // stays in the field, and the line says why.
                if self
                    .send_when_joined
                    .as_ref()
                    .is_some_and(|(held, _)| *held == id)
                {
                    self.send_when_joined = None;
                }
                self.joined(&id, Vec::new(), 0);
            }
        }
    }

    /// A line that starts with `!`: where Enter runs it (`alpaa_engine::bang`); none in a room,
    /// which runs nothing, nor with files joined (the line goes as a message).
    pub fn command_hint(&self) -> Option<String> {
        let text = self.composer()?.text.as_str();
        if !text.trim_start().starts_with('!') {
            return None;
        }
        let meta = self.current.as_deref().and_then(|id| self.meta(id));
        if meta.is_some_and(|m| m.room.is_some()) {
            return None;
        }
        let files = meta.is_some_and(|m| !m.files.is_empty());
        alpaa_engine::bang::hint(text, files, self.folders().first().map(|f| f.as_path()))
    }

    /// Why the editor's selection asked last for the conversation shown brought nothing.
    /// Allocated: the line, with the editor's name.
    pub fn editor_line(&self) -> Option<String> {
        let current = self.current.as_deref()?;
        if self.editor_reading.as_deref() == Some(current) {
            return Some(crate::texts::editor_reading().to_string());
        }
        let (of, miss) = self.editor_miss.as_ref()?;
        (current == of).then(|| miss.said())
    }

    /// How many files are on their way to the shown conversation's draft, shown as such: the
    /// editor being read is said on the status line instead.
    pub fn joining_shown(&self) -> usize {
        let reading = self.editor_reading.is_some() && self.editor_reading == self.current;
        self.joining().saturating_sub(usize::from(reading))
    }

    /// Files kept for conversation `id`: listed after those already there.
    pub(super) fn joined(&mut self, id: &str, kept: Vec<Attachment>, failed: usize) {
        if let Some(left) = self.joining.get_mut(id) {
            *left = left.saturating_sub(kept.len() + failed);
            if *left == 0 {
                self.joining.remove(id);
            }
        }
        if failed > 0 {
            self.join_failed = Some(id.to_string());
        }
        // Those it gains, shown at once and handed to the engine, which adds them to its own
        // list (another front end may add some at once).
        let added: Vec<Attachment> = kept
            .into_iter()
            .filter(|a| !self.files_of(id).iter().any(|f| f.id == a.id))
            .collect();
        if !added.is_empty() {
            if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
                // Copied: the list shows them now; the engine keeps its own.
                m.files.extend_from_slice(&added);
            }
            self.port.add_files(id, added);
        }
        // The last one kept: a send that waited for them goes, if its conversation is shown.
        if self.joining.contains_key(id)
            || self
                .send_when_joined
                .as_ref()
                .is_none_or(|(held, _)| held != id)
        {
            return;
        }
        let now = self.send_when_joined.take().is_some_and(|(_, now)| now);
        if self.current.as_deref() == Some(id) {
            if now {
                self.send_now();
            } else {
                self.send();
            }
        }
    }

    fn set_files(&mut self, id: &str, files: Vec<Attachment>) {
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            // Copied: the list shows them now; the engine keeps its own.
            m.files = files.clone();
        }
        self.port.attach(id, files);
    }

    /// The draft's files, taken to be sent with the message.
    pub(super) fn take_files(&mut self, id: &str) -> Vec<Attachment> {
        // Sent: an editor that had nothing is said no more.
        if self.editor_miss.as_ref().is_some_and(|(of, _)| of == id) {
            self.editor_miss = None;
        }
        // And a `/wake` that set nothing.
        self.said_line = None;
        self.list
            .iter_mut()
            .find(|m| m.id == id)
            .map(|m| std::mem::take(&mut m.files))
            .unwrap_or_default()
    }

    /// A paste into the composer: files it names are joined, and an empty paste (an image the
    /// terminal could not paste) asks the clipboard (true); any other text is the field's.
    pub(super) fn paste_files(&mut self, text: &str) -> bool {
        if let Some(paths) = clip::parse::pasted_paths(text, |p| p.is_file()) {
            self.join(vec![Clip::Files(paths)]);
            return true;
        }
        if text.trim().is_empty() {
            self.clipboard_files();
            return true;
        }
        false
    }

    /// Ctrl+V: the clipboard's image or files, if it may hold some (a text alone is the
    /// terminal's own paste): read off the screen's thread, answered by `clipboard_read`.
    pub(super) fn clipboard_files(&mut self) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        if clip::joinable() {
            self.port.read_clipboard(id);
        }
    }

    /// What the clipboard brought to a paste into conversation `id`: files joined, words into
    /// its field (a copy that held words beside a picture of them).
    pub(super) fn clipboard_read(&mut self, id: String, pasted: clip::Pasted) {
        match pasted {
            clip::Pasted::Join(clips) => self.join_to(id, clips),
            clip::Pasted::Text(text) => {
                self.drafts.entry(id.clone()).or_default().insert(&text);
                self.typed(&id);
            }
            clip::Pasted::Nothing => {}
        }
    }

    /// Backspace in an empty field: the last file out of the draft; Ctrl+Z brings it back.
    pub(super) fn drop_last_file(&mut self) -> bool {
        let Some(id) = self.current.clone() else {
            return false;
        };
        // Allocated: the draft's list as it will be.
        let mut files = self.files().to_vec();
        let Some(file) = files.pop() else {
            return false;
        };
        let at = files.len();
        // Copied: the engine is told the file by its id; the offer to undo keeps the file.
        let file_id = file.id.clone();
        // Copied: the offer to undo names its conversation.
        self.undo = Some((
            super::list::Undo::File {
                id: id.clone(),
                at,
                file,
            },
            self.now,
        ));
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.files = files;
        }
        self.port.remove_file(&id, &file_id);
        true
    }

    /// A file taken out of conversation `id`'s draft, back at its place (Ctrl+Z).
    pub(super) fn put_file_back(&mut self, id: &str, at: usize, file: Attachment) {
        // Allocated: the draft's list as it will be.
        let mut files = self.meta(id).map(|m| m.files.clone()).unwrap_or_default();
        if files.iter().any(|f| f.id == file.id) {
            return;
        }
        files.insert(at.min(files.len()), file);
        self.set_files(id, files);
    }

    /// A send while files are still being kept: it waits for them, the text in the field, and
    /// goes once the last is kept (`joined`). True: held.
    pub(super) fn hold_for_files(&mut self, now: bool) -> bool {
        let Some(id) = self.current.as_deref() else {
            return false;
        };
        if self.joining.get(id).is_none_or(|n| *n == 0) {
            return false;
        }
        // Copied: the hold names its conversation, the screen may show another meanwhile.
        let id = id.to_string();
        // The cards it answers are decided now, as Enter was pressed.
        self.decide_cards(&id, std::time::Instant::now());
        self.send_when_joined = Some((id, now));
        true
    }

    /// Whether a send waits for the shown conversation's files.
    pub fn sends_after_files(&self) -> bool {
        self.send_when_joined
            .as_ref()
            .is_some_and(|(id, _)| Some(id) == self.current.as_ref())
    }
}
