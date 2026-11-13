//! The images an agent names to start from (`images`, or one `image` of a schema of before): each
//! found where it may be, and read only once it shows as an image.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_connectors::image_gen;
use alpaa_core::Img;
use serde_json::Value;

use crate::Inner;

/// The names of the images `input` starts from: `images`, 1 to `MOST_IMAGES` paths (a blank one
/// left out), or one as `image` (a schema of before); none for neither. Why not, said to the
/// agent.
pub(super) fn starts(input: &Value) -> Result<Vec<&str>, &'static str> {
    const LIST: &str =
        "error: give the images to start from in images, as a list of 1 to 16 paths.";
    let named: Vec<&str> = match (&input["images"], &input["image"]) {
        (Value::Array(list), _) => {
            // Borrowed: the names stay in the input.
            let names: Option<Vec<&str>> = list.iter().map(Value::as_str).collect();
            names.ok_or(LIST)?
        }
        (Value::Null, Value::String(one)) => vec![one.as_str()],
        (Value::Null, Value::Null) => Vec::new(),
        _ => return Err(LIST),
    };
    let named: Vec<&str> = named
        .into_iter()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if named.len() > image_gen::MOST_IMAGES {
        return Err(LIST);
    }
    Ok(named)
}

/// What a path an agent names to start from holds.
enum Found {
    /// No file there.
    Nowhere,
    /// A file that is not an image.
    Other,
    /// An image: its media type, its bytes (none when they were not asked for), and where it is.
    Image(&'static str, Vec<u8>, PathBuf),
}

impl Inner {
    /// The image an agent names to start from: a file of the store as the journal names it
    /// (`files/<id>.png`), a path on this machine, or one in a folder of conversation `id`; read
    /// off the async threads, and only once it shows as an image; with where it is. `whole`: its
    /// bytes are read (an API takes them; an account's Codex reads the file itself, so its type
    /// alone is read then). Why not, in an error the agent reads.
    pub(super) async fn image_named(
        &self,
        id: &str,
        named: &str,
        whole: bool,
    ) -> Result<(Img, PathBuf), String> {
        let stored = crate::files::on_machine(&self.paths.data, named);
        // Cloned: the conversation's folders outlive the list's lock, a few paths.
        let folders = self
            .convs
            .lock()
            .get(id)
            .map(|m| m.folders.clone())
            .unwrap_or_default();
        // Where it may be, in order: the store, then each folder for a name that is relative (a
        // project's own `files/logo.png` among them). Allocated: a few paths, once per call.
        let mut places = vec![stored];
        if Path::new(named).is_relative() {
            places.extend(folders.iter().map(|f| f.join(named)));
        }
        let folders_empty = folders.is_empty();
        // The first bytes tell an image apart: a large file of another kind is never read whole.
        let read = tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let Some(path) = places.into_iter().find(|p| p.is_absolute() && p.is_file()) else {
                return Ok(Found::Nowhere);
            };
            let mut file = std::fs::File::open(&path)?;
            let mut head = [0u8; 16];
            let n = file.read(&mut head)?;
            let crate::files::Sort::Image(mime) = crate::files::sort(&head[..n]) else {
                return Ok(Found::Other);
            };
            // Allocated: the image's bytes, read once and shared with each request.
            let mut bytes = Vec::new();
            if whole {
                bytes.extend_from_slice(&head[..n]);
                file.read_to_end(&mut bytes)?;
            }
            Ok::<_, std::io::Error>(Found::Image(mime, bytes, path))
        })
        .await;
        let relative = Path::new(named).is_relative();
        // Allocated: each answer, once.
        match read {
            Ok(Ok(Found::Image(mime, bytes, path))) => Ok((
                Img {
                    mime: mime.into(),
                    // Shared: the bytes go to the fitting as they are.
                    data: Arc::from(bytes),
                },
                path,
            )),
            Ok(Ok(Found::Nowhere)) if relative && folders_empty => Err(format!(
                "error: {named} is not in the files of this conversation, and it has no folder: give its full path."
            )),
            Ok(Ok(Found::Nowhere)) => Err(format!("error: no image file at {named}.")),
            Ok(Ok(Found::Other)) => Err(format!(
                "error: {named} is not a PNG, JPEG, WebP, GIF, BMP or TIFF image."
            )),
            Ok(Err(e)) => Err(format!("error: {named} could not be read: {}", e.kind())),
            Err(e) => Err(format!("error: {named} could not be read: {e}")),
        }
    }
}
