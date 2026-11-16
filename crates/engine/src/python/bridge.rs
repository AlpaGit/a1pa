//! The minimal Python helpers reuse the engine's existing conversation paths.

use std::sync::Arc;

use alpaa_core::{Job, JobKind, Say};
use serde_json::Value;

use super::kernel::Kernel;
use crate::Inner;

pub(super) async fn call(inner: &Arc<Inner>, id: &str, name: &str, input: &Value) -> Say {
    match name {
        "zoom" | "date" => {
            let Some(chat) = inner.chat(id).await else {
                return Say::text("This chat is gone.");
            };
            let text = crate::tools::answer(&chat.mem, &inner.files, name, input);
            let imgs = if name == "zoom" && crate::attach::Reader::for_chat(inner, id).vision {
                crate::tools::zoomed_images(&chat.mem, &inner.files, input)
            } else {
                Vec::new()
            };
            Say { text, imgs }
        }
        "goal" => Say::text(inner.goal_tool(id, input)),
        "ask" => Say::text(inner.ask_tool(id, input)),
        "set_wake" | "remove_wake" => Say::text(inner.wake_tool(id, name, input)),
        "mcp_tools" | "mcp_call" => {
            // Owned: configuration is read off its locks while the asynchronous client runs.
            let own = inner.config.read().mcp.clone();
            let folders = inner
                .convs
                .lock()
                .get(id)
                .map(|m| m.folders.clone())
                .unwrap_or_default();
            let seen = crate::attach::Reader::for_chat(inner, id).vision;
            let here = crate::user_mcp::here(own, folders, inner.mcp_places(), false, seen).await;
            crate::user_mcp::run(here, name, input).await
        }
        "display_image" => {
            if !crate::attach::Reader::for_chat(inner, id).vision {
                return Say::text(
                    "This model does not read images. Use Python to inspect the file's metadata or choose a model with vision.",
                );
            }
            let Some(path) = input["path"].as_str() else {
                return Say::text("display_image takes a path.");
            };
            // Owned path crosses the blocking filesystem read, not the runtime's threads.
            let path = std::path::PathBuf::from(path);
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(path)).await;
            match bytes {
                Ok(Ok(data)) => match image::guess_format(&data) {
                    Ok(format) => Say {
                        // Owned result travels with its media bytes to the cell's response.
                        text: "Image attached to this cell's result.".into(),
                        // One shared immutable byte buffer: provider encoding borrows it.
                        imgs: vec![alpaa_core::Img {
                            mime: format.to_mime_type().into(),
                            data: data.into(),
                        }],
                    },
                    Err(error) => Say::text(error.to_string()),
                },
                Ok(Err(error)) => Say::text(error.to_string()),
                Err(error) => Say::text(error.to_string()),
            }
        }
        "stop_process" => {
            let Some(pid) = input["pid"].as_u64().and_then(|p| u32::try_from(p).ok()) else {
                return Say::text("Invalid process id.");
            };
            // Python's own background helper supplies its live child's pid, held until wait.
            let _ = tokio::task::spawn_blocking(move || alpaa_connectors::end_tree(pid)).await;
            Say::text("Stop sent.")
        }
        _ => Say::text("Unknown Python helper."),
    }
}

pub(super) fn event(inner: &Arc<Inner>, id: &str, kernel: &Arc<Kernel>, value: &Value) {
    match value["kind"].as_str() {
        Some("jobs") => {
            // Owned snapshots cross into the existing job registry; empty means this source ended.
            let jobs = value["jobs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|j| {
                    Some(Job {
                        id: j["id"].as_str()?.to_string(),
                        kind: JobKind::Command,
                        what: j["title"].as_str()?.to_string(),
                        since: j["since"].as_i64()?,
                        agent: None,
                    })
                })
                .collect();
            // Shared with front-end controls while the interpreter's background commands live.
            let control: Arc<dyn alpaa_core::JobControl> = Arc::clone(kernel) as _;
            inner.jobs_told(id, kernel.generation, jobs, control);
        }
        Some("job_end") => {
            // One wire event per command completion; the existing mail path deduplicates delivery.
            let report = format!(
                "[Python job {}] {} finished with exit code {}.\n{}",
                value["id"].as_str().unwrap_or(""),
                value["title"].as_str().unwrap_or(""),
                value["code"],
                value["output"].as_str().unwrap_or("")
            );
            inner.post_mail(id, report);
        }
        _ => {}
    }
}
