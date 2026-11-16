//! a1pa's extension for Pi, loaded with `--extension` on each call: Pi runs extensions written
//! in TypeScript, and leaves to them what a client needs here.
//!
//! - the system prompt: read from the file `A1PA_PI_SYSTEM_FILE` names (a variable holds at
//!   most 32 767 characters on Windows), in place of Pi's own (`A1PA_PI_SYSTEM_MODE` is
//!   `replace`, Smart-Compact on) or after it (off: the user's instructions);
//! - the mode: outside full access (`A1PA_PI_MODE`), a tool that is not a read asks a1pa first,
//!   by a confirmation (`extension_ui_request`), which a1pa answers by the mode or by the user;
//! - our memory's tools: listed from the local MCP server (`A1PA_MCP_URL`) and offered as Pi's
//!   own; without it, the call runs as a model without tools.
//!
//! Its variables are read once and taken out of Pi's environment: the commands Pi runs never
//! see them. The file is written once per content into a folder of a1pa's own, one per user of
//! the computer, in the system's temporary folder; a call reads it as it is.

use std::path::PathBuf;

/// The extension's source.
const SOURCE: &str = r#"// a1pa's extension for Pi, written by a1pa: its system prompt, its mode, its memory's tools.
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";
import { readFileSync } from "node:fs";

const READS = new Set(["read", "grep", "find", "ls"]);

// Read once, then out of the environment the commands Pi runs inherit.
function env(name: string): string | undefined {
  const value = process.env[name];
  delete process.env[name];
  return value && value.length > 0 ? value : undefined;
}

export default async function a1pa(pi: ExtensionAPI) {
  const file = env("A1PA_PI_SYSTEM_FILE");
  const system = file === undefined ? undefined : readFileSync(file, "utf8");
  const replace = env("A1PA_PI_SYSTEM_MODE") === "replace";
  const full = env("A1PA_PI_MODE") === "full";
  const url = env("A1PA_MCP_URL");
  pi.on("before_agent_start", (event) => {
    if (system === undefined) return undefined;
    return { systemPrompt: replace ? system : event.systemPrompt + "\n\n" + system };
  });

  const ours = new Set<string>();
  pi.on("tool_call", async (event, ctx) => {
    if (full || READS.has(event.toolName) || ours.has(event.toolName)) {
      return undefined;
    }
    const asked = JSON.stringify({ id: event.toolCallId, tool: event.toolName, input: event.input });
    const allowed = await ctx.ui.confirm("a1pa", asked, { signal: ctx.signal });
    if (!allowed) return { block: true, reason: "declined" };
    return undefined;
  });

  if (url === undefined) return;
  const call = async (method: string, params: unknown, ms?: number) => {
    const response = await fetch(url, {
      method: "POST",
      signal: ms === undefined ? undefined : AbortSignal.timeout(ms),
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    });
    const body = (await response.json()) as { result?: any; error?: { message?: string } };
    if (body.error) throw new Error(body.error.message ?? method);
    return body.result;
  };
  try {
    // A server that does not answer leaves Pi without our tools, never stalled at its start.
    const listed = await call("tools/list", {}, 10_000);
    for (const tool of listed?.tools ?? []) {
      ours.add(tool.name);
      pi.registerTool({
        name: tool.name,
        label: tool.name,
        description: tool.description ?? tool.name,
        parameters: Type.Unsafe({ type: "object", properties: {}, ...(tool.inputSchema ?? {}) }),
        async execute(_id: string, params: unknown) {
          const result = await call("tools/call", { name: tool.name, arguments: params ?? {} });
          const content = result?.content ?? [];
          // A failed tool is thrown: Pi marks the call failed by that.
          if (result?.isError) {
            throw new Error(content.map((c: any) => c.text ?? "").join("\n") || tool.name);
          }
          return { content, details: {} };
        },
      });
    }
  } catch {
    // The memory's tools are not offered: the call runs as a model without tools.
  }
}
"#;

/// The extension's file, written when it is missing or holds another version.
pub(super) async fn place() -> std::io::Result<PathBuf> {
    // One per user: a shared temporary folder (`/tmp`) holds another user's, which this one
    // cannot write.
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    // Owned: the folder's name, built once per call.
    let dir = std::env::temp_dir().join(format!("a1pa-pi-{user}"));
    tokio::fs::create_dir_all(&dir).await?;
    let file = dir.join("a1pa.ts");
    let same = tokio::fs::read(&file)
        .await
        .is_ok_and(|b| b == SOURCE.as_bytes());
    if !same {
        // Written beside, then renamed: two calls at once never read half a file.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let part = dir.join(format!("a1pa.{}.{n}.part", std::process::id()));
        tokio::fs::write(&part, SOURCE).await?;
        tokio::fs::rename(&part, &file).await?;
    }
    Ok(file)
}

/// The system prompt's file, named to Pi's extension and removed once the call is over.
pub(super) struct SystemFile {
    pub(super) path: PathBuf,
}

impl SystemFile {
    pub(super) async fn write(ext: &std::path::Path, system: &str) -> std::io::Result<SystemFile> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = ext.parent().unwrap_or(ext);
        // Owned: the file outlives this call to `write`, until the call ends.
        let path = dir.join(format!("system.{}.{n}.txt", std::process::id()));
        tokio::fs::write(&path, system).await?;
        Ok(SystemFile { path })
    }
}

impl Drop for SystemFile {
    fn drop(&mut self) {
        // A small file, Pi done reading it at its start.
        let _ = std::fs::remove_file(&self.path);
    }
}
