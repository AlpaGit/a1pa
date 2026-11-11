// Headless Chrome (or Edge) driven over the DevTools protocol, for the phone app's screenshots
// and its end-to-end run (dev tools, not tests): no window is ever shown, nothing takes the
// user's focus.

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const CHROME = [
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
].find((p) => fs.existsSync(p));
let debugPort = 9333;

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** A fresh browser on `profile`, its page saving screenshots into `out`. */
export async function browser(profile, out) {
  fs.rmSync(profile, { recursive: true, force: true });
  // A port of its own each time: the one before may still be letting its port go.
  const DEBUG = ++debugPort;
  const proc = spawn(CHROME, [
    "--headless=new",
    `--remote-debugging-port=${DEBUG}`,
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-gpu",
    "--hide-scrollbars",
    "--lang=fr-FR",
    "about:blank",
  ]);
  let info = null;
  for (let k = 0; k < 300 && !info; k++) {
    try {
      info = await (await fetch(`http://127.0.0.1:${DEBUG}/json/version`)).json();
    } catch (_) {
      await sleep(100);
    }
  }
  const ws = new WebSocket(info.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let next = 0;
  const waiting = new Map();
  const listeners = [];
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && waiting.has(m.id)) {
      const { resolve, reject } = waiting.get(m.id);
      waiting.delete(m.id);
      m.error ? reject(new Error(m.error.message)) : resolve(m.result);
    } else if (m.method) {
      for (const l of listeners) l(m);
    }
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const id = ++next;
      waiting.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params, sessionId }));
    });
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const page = (method, params) => send(method, params, sessionId);
  const on = (fn) => listeners.push(fn);
  listeners.push((m) => {
    if (m.method === "Runtime.exceptionThrown") console.warn("  page error:", m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && (m.params.type === "error" || m.params.type === "warning")) console.warn("  console:", m.params.args.map((a) => a.value ?? a.description).join(" "));
  });
  await page("Page.enable");
  await page("Runtime.enable");
  return {
    page,
    on,
    async size(width, height) {
      await page("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: true });
      await page("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    },
    async go(url) {
      await page("Page.navigate", { url });
      await sleep(400);
    },
    async eval(expr) {
      const r = await page("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
      return r.result && r.result.value;
    },
    async until(expr, ms = 6000) {
      const end = Date.now() + ms;
      while (Date.now() < end) {
        if (await this.eval(expr)) return true;
        await sleep(100);
      }
      console.warn("  timed out on", expr);
      return false;
    },
    async click(sel) {
      await this.eval(`(() => { const n = ${sel}; if (n) n.click(); return !!n; })()`);
      await sleep(250);
    },
    async type(text) {
      await page("Input.insertText", { text });
      await sleep(200);
    },
    async shot(name) {
      await sleep(350);
      const { data } = await page("Page.captureScreenshot", { format: "png" });
      fs.writeFileSync(path.join(out, name + ".png"), Buffer.from(data, "base64"));
      console.log("  ", name);
    },
    async close() {
      try {
        ws.close();
      } catch (_) {}
      const gone = new Promise((r) => proc.once("exit", r));
      proc.kill();
      await Promise.race([gone, sleep(5000)]);
    },
  };
}

