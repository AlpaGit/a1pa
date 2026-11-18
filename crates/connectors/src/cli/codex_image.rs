//! Images a ChatGPT account makes through Codex (docs/CONNECTORS.md §6.19): Codex's own image
//! tool (`image_generation`, stable and on by default; its image extension asks `gpt-image-2` of
//! the account's service with its sign-in, keeps the image under `CODEX_HOME` and tells the app
//! server an `imageGeneration` item), the only one of its tools left on with the code mode that
//! calls it (`codex_args::image_args`), in one turn of its app server whose input asks for the
//! image. Read in Codex 0.166's source: the tool takes a prompt, a transparent background and up
//! to 5 local images to start from (`referenced_image_paths`, PNG, JPEG, WebP or GIF), never a
//! size (always `auto`), so the shape asked goes in the prompt's words; a Free plan has no such
//! tool. Its item tells no failure but a limit: the model says the tool's error, word for word.
//!
//! The call ends once the image is there: the turn would go on (the image sent back to the model,
//! a reply), so it is interrupted and the app server's input closed, which spares the account's
//! usage. The image is read where Codex kept it, else from the item, and the thread's folder of
//! images is removed (an ephemeral thread of a1pa's): a1pa keeps its own copy (the files' store),
//! nothing piles up in the account's folder. Its cost is the subscription's: none is counted, the
//! account's windows move.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use super::codex::Codex;
use super::probe::Probe;
use super::{Scratch, ScratchFor, blocked, codex_args};
use crate::classify::{self, Class};
use crate::gate::Pass;
use crate::image_gen::{self, CODEX_MODEL, CodexImage, Made, Unmade, about_content};

/// How long the app server has to open a thread; the turn then has the image's own time
/// (`image_gen::WAIT`).
const START: Duration = Duration::from_secs(60);

/// The turn's instructions, in place of Codex's own: one image, at once, nothing else (its code
/// mode, through which the tool is called, is no other task); a failure in the tool's own words,
/// which its item does not carry.
const INSTRUCTIONS: &str = "You make images with the image generation tool, and nothing else. \
Each request gives a description, sometimes a shape, and sometimes images to start from. Call the \
image generation tool once, right away, without asking anything and without doing anything else: \
its prompt is the description word for word, followed by the shape when one is given; when images \
to start from are listed, pass their paths as referenced_image_paths. Set transparent_background \
only when the description asks for a transparent background. Once the tool answers, reply with \
one word: done. If it fails, reply with its error message, word for word.";

/// Asks `codex`'s account for the image `ask` describes.
pub(super) async fn make(codex: &Codex, ask: &CodexImage) -> Result<Made, Unmade> {
    let Some(bin) = codex.bin() else {
        // Only the user can act: never asked again, the next connector is. Allocated: the
        // failure's words, once.
        return Err(Unmade::of(
            Class::Auth,
            format!("{} is not installed", codex.config.program("codex")),
        ));
    };
    let status = codex.account.status(codex.check()).await;
    if let Some(why) = blocked(&status, "ChatGPT") {
        return Err(Unmade::of(Class::Auth, why));
    }
    // A call the user waits on, as the turn that asked for it.
    let (_room, mut pass) = codex.account.enter(super::account::Lane::Waiting).await;
    // Allocated below: the failures' words, each once.
    let scratch = Scratch::new(ScratchFor::CodexImage)
        .await
        .map_err(|e| Unmade::none(format!("Could not prepare Codex: {e}")))?;
    let prompt = scratch.path().join("instructions.md");
    tokio::fs::write(&prompt, INSTRUCTIONS)
        .await
        .map_err(|e| Unmade::none(format!("Could not prepare Codex: {e}")))?;
    // The account's MCP servers stay off, as for a chat.
    let config = tokio::fs::read_to_string(codex.home().join("config.toml")).await;
    let theirs = codex_args::their_servers(&config.unwrap_or_default());
    let mut args = codex_args::image_args(&prompt, &theirs);
    // The user's own after ours (`app-server`'s options). Cloned: the command line owns them.
    args.extend(codex.config.args.iter().cloned());
    // Before the app server: dropped after it (a Stop drops the call, and Codex dies first), it
    // removes the thread's folder of images whatever ends the call.
    let mut kept = Clean {
        // Owned: the guard outlives the borrow of the account.
        home: codex.home().to_path_buf(),
        thread: None,
    };
    let mut probe = Probe::start_in(&bin, &args, codex.env(), "Codex", Some(scratch.path()))
        .await
        .map_err(Unmade::none)?;
    let got = turn(&mut probe, ask, scratch.path(), &mut kept.thread, &mut pass).await;
    probe.end().await;
    if matches!(&got, Err(no) if no.class == Some(Class::Auth)) {
        pass.signed_out();
        codex.account.forget_status().await;
    }
    let bytes = match got {
        Ok(image) => read(image).await,
        Err(no) => Err(no),
    };
    drop(kept);
    Ok(Made {
        bytes: bytes?,
        model: CODEX_MODEL,
        text_in: 0,
        image_in: 0,
        out: 0,
        micros: 0,
    })
}

/// The ids of our requests.
const INIT: u64 = 1;
const THREAD: u64 = 2;
const TURN: u64 = 3;
const STOP: u64 = 4;

/// Where Codex put the image an item tells.
enum Kept {
    /// The file it saved (`savedPath`), with the image inline too when the item carries it.
    File(PathBuf, Option<String>),
    /// Only inline (`result`, base64).
    Inline(String),
}

/// What a line of the app server tells the turn.
enum Step {
    /// A request of its own (an approval, a question): refused at once, nothing waits on it.
    Request(Value),
    /// The answer to one of ours: its id, its result or why it failed.
    Answer(u64, Result<Value, String>),
    /// The image item, finished (completed or failed), and the turn it is of.
    Image(Value, Option<String>),
    /// A reply of the model, whole.
    Reply(String),
    /// An error it will not ask again by itself.
    Error(String),
    /// The turn ended: whether it completed, its error's words and Codex's tag on it.
    Ended(bool, String, Value),
}

/// What a line tells. Owned throughout: each step outlives the line it was read from.
fn step(m: &Value) -> Option<Step> {
    if let (Some(_), Some(_)) = (m.get("id"), m["method"].as_str()) {
        // Cloned: the id goes back in the refusal.
        return Some(Step::Request(m["id"].clone()));
    }
    if let Some(id) = m["id"].as_u64() {
        return Some(Step::Answer(
            id,
            match m["error"]["message"].as_str() {
                Some(why) => Err(why.to_string()),
                None => Ok(m["result"].clone()),
            },
        ));
    }
    let p = &m["params"];
    let item = &p["item"];
    match m["method"].as_str()? {
        "item/completed" if item["type"] == "imageGeneration" => Some(Step::Image(
            item.clone(),
            p["turnId"].as_str().map(str::to_string),
        )),
        "item/completed" if item["type"] == "agentMessage" => {
            Some(Step::Reply(item["text"].as_str()?.to_string()))
        }
        "error" if p["willRetry"] != true => {
            Some(Step::Error(p["error"]["message"].as_str()?.to_string()))
        }
        "turn/completed" => {
            let turn = &p["turn"];
            Some(Step::Ended(
                turn["status"] == "completed",
                turn["error"]["message"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                turn["error"]["codexErrorInfo"].clone(),
            ))
        }
        _ => None,
    }
}

/// The exchange, up to the image: a thread that keeps nothing (`START` to open it), then the
/// turn and its items until the image comes or the turn ends (`image_gen::WAIT`). `thread` takes
/// the thread's id; `pass` is told the session works as soon as the account answered, so that its
/// other calls do not wait on the image.
async fn turn(
    probe: &mut Probe,
    ask: &CodexImage,
    cwd: &Path,
    thread: &mut Option<String>,
    pass: &mut Pass,
) -> Result<Kept, Unmade> {
    // Allocated: the folder as the protocol says it, once per image.
    let cwd = cwd.display().to_string();
    let opened = tokio::time::timeout(START, open(probe, ask, &cwd))
        .await
        .unwrap_or_else(|_| {
            // Allocated: the failure's words, once. Never asked again: another try would wait
            // as long (the next connector is asked).
            Err(Unmade::of(
                Class::Reject,
                format!("Codex did not start in {} s", START.as_secs()),
            ))
        })?;
    // Cloned: the caller keeps the id to remove its folder; the turn names it.
    *thread = Some(opened.clone());
    pass.begun();
    tokio::time::timeout(image_gen::WAIT, image(probe, ask, &cwd, &opened))
        .await
        .unwrap_or_else(|_| {
            // Allocated: the failure's words, once. Never asked again, as above.
            Err(Unmade::of(
                Class::Reject,
                format!("Codex made no image in {} s", image_gen::WAIT.as_secs()),
            ))
        })
}

/// `initialize`, `initialized`, then a thread that keeps nothing: its id.
async fn open(probe: &mut Probe, ask: &CodexImage, cwd: &str) -> Result<String, Unmade> {
    let init = json!({
        "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
        "capabilities": {"experimentalApi": true},
    });
    send(probe, INIT, "initialize", init).await?;
    answer(probe, INIT).await?;
    probe
        .send(&json!({"method": "initialized"}))
        .await
        .map_err(Unmade::none)?;
    let thread = json!({
        "cwd": cwd,
        "model": ask.model,
        "ephemeral": true,
        "approvalPolicy": "never",
        "sandbox": "read-only",
    });
    send(probe, THREAD, "thread/start", thread).await?;
    let started = answer(probe, THREAD).await?;
    started["thread"]["id"]
        .as_str()
        // Owned: the id outlives the answer.
        .map(str::to_string)
        .ok_or_else(|| Unmade::none("Codex started no thread".to_string()))
}

/// The turn on thread `thread`, read until the image is there or the turn ends without one.
async fn image(
    probe: &mut Probe,
    ask: &CodexImage,
    cwd: &str,
    thread: &str,
) -> Result<Kept, Unmade> {
    let mut params = json!({
        "threadId": thread,
        "input": [{"type": "text", "text": request(ask), "text_elements": []}],
        "cwd": cwd,
        "model": ask.model,
        "approvalPolicy": "never",
        "sandboxPolicy": {"type": "readOnly"},
        // Said: the account's own `config.toml` may set a faster tier, which costs more usage.
        "serviceTier": "default",
    });
    if let Some(effort) = &ask.effort {
        params["effort"] = json!(effort);
    }
    send(probe, TURN, "turn/start", params).await?;
    // Allocated: the model's words (a failure is said in them) and the last error, a line each.
    let mut reply = String::new();
    let mut error = String::new();
    // The image tool failed: the model's reply says why.
    let mut failed = false;
    let mut turn_id: Option<String> = None;
    loop {
        match probe.until(step).await.map_err(Unmade::none)? {
            Step::Request(id) => {
                let no = json!({"id": id, "error": {"code": -32601, "message": "not here"}});
                probe.send(&no).await.map_err(Unmade::none)?;
            }
            Step::Answer(TURN, Ok(result)) => {
                // Owned: the id outlives the answer.
                turn_id = result["turn"]["id"].as_str().map(str::to_string);
            }
            Step::Answer(TURN, Err(why)) => return Err(failure(&why, &Value::Null)),
            Step::Answer(..) => {}
            Step::Image(item, of) => match item_kept(&item) {
                Ok(kept) => {
                    // The image is there: what the turn would do next only costs usage.
                    if let Some(turn) = turn_id.or(of) {
                        let stop = json!({"threadId": thread, "turnId": turn});
                        let _ = send(probe, STOP, "turn/interrupt", stop).await;
                    }
                    return Ok(kept);
                }
                Err(Some(limit)) => return Err(limit),
                Err(None) => failed = true,
            },
            Step::Reply(text) => {
                reply.push_str(&text);
                reply.push('\n');
            }
            Step::Error(why) => error = why,
            Step::Ended(true, ..) => return Err(no_image(reply.trim(), failed)),
            Step::Ended(false, why, info) => {
                let why = if why.trim().is_empty() { error } else { why };
                return Err(failure(&why, &info));
            }
        }
    }
}

/// A turn that ended without an image, `said` the model's words: a refusal of its content, a
/// failure of the tool (asked again: it may pass), or no image made at all (the tool absent, a
/// model that would not call it, an image to start from it could not read: the next connector).
fn no_image(said: &str, failed: bool) -> Unmade {
    // Allocated below: the words the agent may hear, once.
    let said = classify::clip(said, 600);
    if about_content(&said) {
        return Unmade::refusal(said);
    }
    match failed {
        true => Unmade::of(Class::Down, format!("Codex's image tool failed: {said}")),
        false => Unmade::of(Class::Reject, format!("Codex made no image: {said}")),
    }
}

/// Sends request `id`.
async fn send(probe: &mut Probe, id: u64, method: &str, params: Value) -> Result<(), Unmade> {
    let msg = json!({"id": id, "method": method, "params": params});
    probe.send(&msg).await.map_err(Unmade::none)
}

/// The answer to request `id`; its error as a failure.
async fn answer(probe: &mut Probe, id: u64) -> Result<Value, Unmade> {
    let pick = |m: &Value| match step(m) {
        Some(Step::Answer(got, answer)) if got == id => Some(answer),
        _ => None,
    };
    match probe.until(pick).await.map_err(Unmade::none)? {
        Ok(result) => Ok(result),
        Err(why) => Err(failure(&why, &Value::Null)),
    }
}

/// A failure in Codex's words (`info`: its tag), sorted as every path sorts them: a limit, a
/// sign-in, a refusal of the request, else an outage.
fn failure(why: &str, info: &Value) -> Unmade {
    // Allocated: the tag compared without case, once per failure.
    let tag = info
        .as_str()
        .or_else(|| info.as_object()?.keys().next().map(String::as_str))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let class = classify::words(why).unwrap_or(if tag.contains("usagelimit") {
        Class::Limit
    } else if tag.contains("unauthorized") {
        Class::Auth
    } else {
        Class::Down
    });
    // Allocated: the words the agent may hear, once.
    let why = classify::clip(&classify::mask(why), 600);
    if about_content(&why) {
        return Unmade::refusal(why);
    }
    Unmade::of(class, format!("Codex: {why}"))
}

/// The image an item tells, or why none (Some: a limit, said with its reset; None: failed, the
/// model's reply says why).
fn item_kept(item: &Value) -> Result<Kept, Option<Unmade>> {
    if item["status"] != "completed" {
        let failure = &item["failure"];
        if failure["type"] == "usageLimitExceeded" {
            let mut no = Unmade::of(
                Class::Limit,
                // Owned: the failure's words.
                "the account's image limit is reached".to_string(),
            );
            no.back = failure["resetsAt"].as_i64().map(|s| s.saturating_mul(1000));
            return Err(Some(no));
        }
        return Err(None);
    }
    // Owned: the image's place and data outlive the item.
    let inline = item["result"]
        .as_str()
        .filter(|r| !r.is_empty())
        .map(str::to_string);
    match (item["savedPath"].as_str(), inline) {
        (Some(path), inline) => Ok(Kept::File(PathBuf::from(path), inline)),
        (None, Some(inline)) => Ok(Kept::Inline(inline)),
        // Made, but nowhere a1pa reads: asking again would make one more for nothing.
        (None, None) => Err(Some(Unmade::of(
            Class::Reject,
            "Codex kept the image where a1pa cannot read it".to_string(),
        ))),
    }
}

/// The turn's input: the description, the shape in words (Codex's tool takes no size), the
/// images to start from by their paths.
fn request(ask: &CodexImage) -> String {
    let shape = match ask.size.as_deref() {
        Some("1024x1024") => Some("square, 1024x1024"),
        Some("1536x1024") => Some("landscape, 3:2, 1536x1024"),
        Some("1024x1536") => Some("portrait, 2:3, 1024x1536"),
        _ => None,
    };
    // Allocated: the input, once per image. `write!` to a String never fails.
    let mut text = format!("Description:\n{}\n", ask.prompt.trim());
    if let Some(shape) = shape {
        let _ = write!(text, "\nShape: {shape}.\n");
    }
    if !ask.start.is_empty() {
        text.push_str("\nImages to start from:\n");
        for path in &ask.start {
            let _ = writeln!(text, "- {}", path.display());
        }
    }
    text
}

/// The image's bytes, read off the async threads where Codex kept it, else from the item. Made but
/// unreadable is never asked again (it would make one more for nothing): the next connector.
async fn read(kept: Kept) -> Result<Vec<u8>, Unmade> {
    // Allocated below: the failures' words, each once.
    let unread = |why: String| Unmade::of(Class::Reject, why);
    let decode = |b64: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| unread("Codex's image is not base64".to_string()))
    };
    let (path, inline) = match kept {
        Kept::Inline(b64) => return decode(&b64),
        Kept::File(path, inline) => (path, inline),
    };
    match (
        tokio::task::spawn_blocking(move || std::fs::read(path)).await,
        inline,
    ) {
        (Ok(Ok(bytes)), _) => Ok(bytes),
        (_, Some(b64)) => decode(&b64),
        (Ok(Err(e)), None) => Err(unread(format!(
            "Codex's image could not be read: {}",
            e.kind()
        ))),
        (Err(e), None) => Err(unread(format!("Codex's image could not be read: {e}"))),
    }
}

/// Removes thread `thread`'s folder of images under the account's `home` once dropped (an
/// ephemeral thread of a1pa's: all it holds is ours), and `generated_images` when it holds nothing
/// more of the user's. In place: one small folder, a moment, as the call ends.
struct Clean {
    home: PathBuf,
    thread: Option<String>,
}

impl Drop for Clean {
    fn drop(&mut self) {
        let Some(thread) = &self.thread else {
            return;
        };
        // Codex names the folder by the thread's id, each character but a letter, a digit, `-`
        // and `_` made `_` (its source). Allocated: the folders' paths, once per image.
        let name: String = thread
            .chars()
            .map(
                |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    true => c,
                    false => '_',
                },
            )
            .collect();
        let all = self.home.join("generated_images");
        if let Err(e) = std::fs::remove_dir_all(all.join(name))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!("codex: its folder of an image stays: {}", e.kind());
        }
        // Only empty: one with anything else of the user's stays.
        let _ = std::fs::remove_dir(&all);
    }
}
