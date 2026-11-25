//! The images an agent names to start from (`images`, or one `image` of a schema of before), or
//! to show the user (`show_image`): each found where it may be, and read only once it shows as an
//! image.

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

/// An image an agent names, found: its media type, its bytes (none when they were not asked
/// for), and where it is.
pub(crate) struct Found {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    pub path: PathBuf,
}

/// Why a name an agent gives holds no image.
pub(crate) enum Miss {
    /// No file there.
    Nowhere,
    /// A file that is not an image.
    Other,
    /// A file that could not be read, and why.
    Unread(std::io::ErrorKind),
}

/// Where an image an agent names may be, in order: a file of the store as the journal names it
/// (`files/<id>.png`), then, for a name that is relative, each folder of its conversation, the
/// first one first (a project's own `files/logo.png` among them); a path of this machine as it
/// is.
pub(crate) struct Places {
    paths: Vec<PathBuf>,
    /// A relative name in a conversation without a folder: said so when nothing is there.
    pub homeless: bool,
}

impl Places {
    /// The first file of the places, on the calling thread (a blocking one): read only once its
    /// first bytes show an image (a large file of another kind is never read whole), and whole
    /// only when `whole` asks.
    pub(crate) fn find(self, whole: bool) -> Result<Found, Miss> {
        use std::io::Read;
        let unread = |e: std::io::Error| Miss::Unread(e.kind());
        let Some(path) = self
            .paths
            .into_iter()
            .find(|p| p.is_absolute() && p.is_file())
        else {
            return Err(Miss::Nowhere);
        };
        let mut file = std::fs::File::open(&path).map_err(unread)?;
        let mut head = [0u8; 16];
        let n = file.read(&mut head).map_err(unread)?;
        let crate::files::Sort::Image(mime) = crate::files::sort(&head[..n]) else {
            return Err(Miss::Other);
        };
        // Allocated: the image's bytes, read once and shared with each request.
        let mut bytes = Vec::new();
        if whole {
            bytes.extend_from_slice(&head[..n]);
            file.read_to_end(&mut bytes).map_err(unread)?;
        }
        Ok(Found { mime, bytes, path })
    }
}

impl Miss {
    /// Why `named` gives no image, in words the agent reads (no `error:` before them, no full
    /// stop after: the answer that says them puts what it needs around them). `homeless`: a
    /// relative name in a conversation without a folder. Allocated: the words, once.
    pub(crate) fn said(&self, named: &str, homeless: bool) -> String {
        match self {
            Miss::Nowhere if homeless => format!(
                "{named} is not in the files of this conversation, and it has no folder: give its full path"
            ),
            Miss::Nowhere => format!("no image file at {named}"),
            Miss::Other => format!("{named} is not a PNG, JPEG, WebP, GIF, BMP or TIFF image"),
            Miss::Unread(kind) => format!("{named} could not be read: {kind}"),
        }
    }
}

impl Inner {
    /// Where the image `named` may be for conversation `id` (`Places`). Allocated: a few paths,
    /// once per name.
    pub(crate) fn image_places(&self, id: &str, named: &str) -> Places {
        let stored = crate::files::on_machine(&self.paths.data, named);
        let relative = Path::new(named).is_relative();
        let convs = self.convs.lock();
        let folders = convs.get(id).map_or(&[][..], |m| m.folders.as_slice());
        let mut paths = Vec::with_capacity(1 + folders.len());
        paths.push(stored);
        if relative {
            paths.extend(folders.iter().map(|f| f.join(named)));
        }
        Places {
            paths,
            homeless: relative && folders.is_empty(),
        }
    }

    /// The image an agent names to start from (`image_places`), read off the async threads, and
    /// only once it shows as an image; with where it is. `whole`: its bytes are read (an API
    /// takes them; an account's Codex reads the file itself, so its type alone is read then).
    /// Why not, in an error the agent reads.
    pub(super) async fn image_named(
        &self,
        id: &str,
        named: &str,
        whole: bool,
    ) -> Result<(Img, PathBuf), String> {
        let places = self.image_places(id, named);
        let homeless = places.homeless;
        let read = tokio::task::spawn_blocking(move || places.find(whole)).await;
        // Allocated: each answer, once.
        match read {
            Ok(Ok(found)) => Ok((
                Img {
                    mime: found.mime.into(),
                    // Shared: the bytes go to the fitting as they are.
                    data: Arc::from(found.bytes),
                },
                found.path,
            )),
            Ok(Err(miss)) => Err(format!("error: {}.", miss.said(named, homeless))),
            Err(e) => Err(format!("error: {named} could not be read: {e}")),
        }
    }
}
