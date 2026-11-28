// a1pa on the phone (docs/MOBILE.md §2): a client of the PC's engine. The pairing comes once from
// the QR code (the page's fragment, never sent to a server); the link finds the PC by its routes;
// the screens are the list, a conversation, search, and the calm states when the PC can't be
// reached or does not know this phone.

import { S, cardsShown, changed, forgetIfEmpty, line, noteTyping, linkState, linked, look, newConversation, onChange, openOnEngine, rememberBranch, restoreKept, saveDraftNow, seen, setLink, thread, tryingOffer } from "./state.js";
import * as store from "./store.js";
import { el, fill, icon, language, setLanguage, t } from "./ui.js";
import { makeList, makeSearch } from "./list.js";
import { openUsage, resetSaid } from "./usage.js";
import { makeThread } from "./thread.js";
import { makeComposer } from "./composer.js";
import { closeSheet, hooks, openActions, sheetOpen } from "./sheet.js";
import { hosted, registerWorker } from "./hosted.js";

const C = self.A1paCrypto;
const { Link } = self.A1paLink;

const app = document.getElementById("app");
let views = null;
let link = null;
let builtFor = null;
/** A conversation left from its own sheet (put in the trash): back to the list once the sheet is gone. */
let leaveAfterSheet = false;
/** A conversation to open once the sheet that asked for it has left the history. */
let openAfterSheet = null;

/** The pairing the QR code carries, kept; then the fragment goes from the address bar. */
async function pairing() {
  const hash = location.hash.slice(1);
  const kept = await store.get("kv", "pairing");
  if (!hash.startsWith("v=1")) return kept || null;
  const p = new URLSearchParams(hash);
  history.replaceState(null, "", location.pathname + location.search);
  const pcKey = p.get("k");
  if (!pcKey) return kept || null;
  let sk = kept && kept.sk;
  let pk = kept && kept.pk;
  if (!sk || !pk) {
    const kp = C.keyPair();
    sk = C.b64url.encode(kp.secretKey);
    pk = C.b64url.encode(kp.publicKey);
  }
  const relay = p.get("r") && p.get("s") ? { r: p.get("r"), s: p.get("s") } : null;
  const next = {
    pcKey,
    sk,
    pk,
    token: p.get("t") || null,
    lan: (p.get("l") || "").split(",").map((x) => x.trim()).filter(Boolean),
    relay,
    relayOn: p.get("o") === "1" && !!relay,
  };
  // Another PC's offer: tried for this page only. The pairing kept, and what it kept, stay until
  // that PC lets this phone in (READY, `linked`); a link that leads nowhere changes nothing (every
  // phone on the relay's host shares one origin, so any link can carry an offer). Without a token
  // it can't let this phone in at all.
  if (kept && kept.pcKey !== pcKey) {
    if (!next.token) return kept;
    return { ...next, pending: true };
  }
  await store.put("kv", "pairing", next);
  return next;
}

/** The routes, in order: this page's own PC (unless the relay's host served it), its other direct routes, then the relay. */
function routes() {
  const p = S.pairing;
  const out = [];
  const seen = new Set();
  const https = location.protocol === "https:";
  const add = (url, kind) => {
    if (seen.has(url)) return;
    seen.add(url);
    out.push({ url, kind });
  };
  if (!hosted && (location.protocol === "http:" || https)) add(`${https ? "wss" : "ws"}://${location.host}/ws`, "direct");
  // A page served over HTTPS can't open plain sockets (mixed content).
  if (!https) for (const hp of p.lan || []) add(`ws://${hp}/ws`, "direct");
  if (p.relayOn && p.relay) add(`${p.relay.r.replace(/\/+$/, "")}/v1/phone/${p.relay.s}`, "relay");
  return out;
}

function identity() {
  const p = S.pairing;
  return {
    phoneSecret: C.b64url.decode(p.sk),
    phonePublic: C.b64url.decode(p.pk),
    pcPublic: C.b64url.decode(p.pcKey),
    token: p.token ? C.b64url.decode(p.token) : null,
  };
}

// Screens.

function build() {
  builtFor = language();
  const list = makeList({
    onOpen: (id) => openConversation(id, null),
    onNew: newOne,
    onSearch: openSearch,
    onUsage: () => openUsage((id) => openConversation(id, null)),
  });
  // A project's sheet starts a conversation in it.
  hooks.openNew = newOne;
  hooks.openConversation = openFromSheet;
  const search = makeSearch({ onBack: () => history.back(), onOpen: (id, at) => openConversation(id, at, true) });
  const threadView = makeThread({
    onBack: () => history.back(),
    onMore: (id) => openActions(id, { onTrashed: () => (leaveAfterSheet = true) }),
    // A report's conversation, opened.
    onOpen: (id) => openConversation(id, null),
  });
  const composer = makeComposer({
    // The conversation that started the one shown, a child of its track: opened (from the
    // track's sheet, once the sheet has left the history).
    onOpen: openFromSheet,
    onSent: () => threadView.sent(),
    onResize: () => threadView.resized(),
    // `/new`: a new conversation in the folders of the one shown.
    onNew: () => newOne((S.current && S.list.get(S.current)?.folders) || undefined),
  });
  const state = el("div.screen.state-screen", { hidden: true });
  const screens = {
    list: el("div.screen.list-screen", null, list.header, list.body),
    thread: el("div.screen.thread-screen", { hidden: true }, threadView.header, threadView.body, composer.root),
    search: el("div.screen.search-screen", { hidden: true }, search.header, search.body),
  };
  fill(app, screens.list, screens.thread, screens.search, state);
  views = { list, search, thread: threadView, composer, state, screens };
  if (S.current) {
    composer.bind(S.current);
    threadView.bind(S.current);
  }
}

function show(name) {
  for (const k in views.screens) {
    const on = k === name;
    const node = views.screens[k];
    if (node.hidden === !on) continue;
    node.hidden = !on;
    if (on) {
      node.classList.remove("enter");
      void node.offsetWidth;
      node.classList.add("enter");
    }
  }
}

/** The whole screen for what needs no list: no pairing yet, refused, another build, a first wait. */
function calmState() {
  if (S.other) return ["refresh-cw", t("other_build_title"), t(S.otherMissing ? "relay_lacks_body" : "other_build_body"), [t("reload"), () => location.reload()]];
  if (!S.pairing) return ["qr-code", t("unpaired_title"), t("unpaired_body"), null];
  if (S.link === "refused") return ["qr-code", t("refused_title"), t("rescan_body"), null];
  if (S.link === "rescan") return ["qr-code", t("rescan_title"), t("rescan_body"), null];
  if (S.asking) return ["monitor", t("asking_title"), t("asking_body"), null];
  if (!S.everLinked && !S.list.size && !S.config) {
    const offline = S.link === "offline" || S.link === "away";
    return [offline ? "wifi-off" : null, offline ? t("link_offline") : t("first_connecting"), offline ? t("first_offline_body") : "", null];
  }
  return null;
}

function render(dirty) {
  if (!views) return;
  if (dirty.has("reset") && S.resetSaid) {
    resetSaid(S.resetSaid);
    S.resetSaid = null;
  }
  if (builtFor !== language()) {
    build();
    dirty = new Set(["screen", "list", "link", "composer", "thread:" + S.current]);
  }
  const calm = calmState();
  if (calm) {
    const [mark, title, body, action] = calm;
    fill(
      views.state,
      el(
        "div.state",
        null,
        mark ? el("div.state-mark", null, icon(mark)) : el("div.state-mark", null, el("span.pulse")),
        el("p.state-title", { text: title }),
        body ? el("p.state-body", { text: body }) : null,
        action ? el("button.primary-btn", { type: "button", onclick: action[1] }, action[0]) : null,
      ),
    );
    for (const k in views.screens) views.screens[k].hidden = true;
    views.state.hidden = false;
    return;
  }
  views.state.hidden = true;
  show(S.screen);
  views.list.update(dirty);
  if (S.screen === "search") views.search.update(dirty);
  if (S.screen === "thread" && S.current) {
    views.thread.update(dirty);
    const id = S.current;
    if (["composer", "link", "connectors", "config", "list", "screen", "thread:" + id].some((d) => dirty.has(d))) views.composer.update();
  }
}

/** Conversation `id` opened; asked from a sheet still in the history (its closing comes next),
 * once the sheet has left it, so that going back from the sheet does not take it away. */
function openFromSheet(id) {
  if (history.state && history.state.sheet) openAfterSheet = id;
  else openConversation(id, null);
}

function openConversation(id, at, fromSearch) {
  S.current = id;
  rememberBranch(id);
  seen(id);
  cardsShown(id);
  S.screen = "thread";
  const th = thread(id);
  th.reveal = at === null || at === undefined ? null : at;
  views.composer.bind(id);
  views.thread.bind(id);
  if (S.welcomed && !S.local.has(id)) openOnEngine(id);
  if (fromSearch) history.replaceState({ screen: "thread", id }, "");
  else history.pushState({ screen: "thread", id }, "");
  changed("screen", "thread:" + id, "composer");
}

/** A new conversation, opened, the composer's; tied to `folders` (a project's) when given. */
function newOne(folders) {
  const id = newConversation(folders);
  openConversation(id, null);
  views.composer.focus();
}

function openSearch() {
  S.screen = "search";
  history.pushState({ screen: "search" }, "");
  changed("screen", "search");
  views.search.focus();
}

function backToList() {
  if (S.current) {
    saveDraftNow(S.current);
    forgetIfEmpty(S.current);
  }
  S.current = null;
  S.screen = "list";
  changed("screen", "list");
}

addEventListener("popstate", (e) => {
  if (sheetOpen()) return closeSheet(true);
  if (openAfterSheet) {
    const id = openAfterSheet;
    openAfterSheet = null;
    return openConversation(id, null);
  }
  if (leaveAfterSheet) {
    leaveAfterSheet = false;
    return history.back();
  }
  const st = e.state || {};
  if (st.screen === "thread" && st.id && S.list.has(st.id)) {
    if (S.current !== st.id) openConversation(st.id, null);
    return;
  }
  if (st.screen === "search") {
    S.screen = "search";
    return changed("screen", "search");
  }
  backToList();
});

// The viewport as the keyboard leaves it: the composer stays above it.
function fitViewport() {
  const vv = window.visualViewport;
  const h = vv ? vv.height : window.innerHeight;
  document.documentElement.style.setProperty("--app-h", `${Math.round(h)}px`);
  if (vv) app.style.transform = vv.offsetTop ? `translateY(${Math.round(vv.offsetTop)}px)` : "";
}

async function main() {
  try {
    const kept = JSON.parse(localStorage.getItem("a1pa.look") || "null");
    setLanguage(kept && kept.language);
  } catch (_) {
    setLanguage("system");
  }
  fitViewport();
  look();
  if (window.visualViewport) {
    visualViewport.addEventListener("resize", fitViewport);
    visualViewport.addEventListener("scroll", fitViewport);
  }
  addEventListener("resize", fitViewport);
  S.pairing = await pairing();
  // What the phone kept belongs to the pairing kept: not shown, nor sent, to another PC.
  if (!(S.pairing && S.pairing.pending)) await restoreKept();
  // Before a pairing too: an app opened from the home screen starts offline from its copy.
  registerWorker();
  if (S.config) look();
  build();
  onChange(render);
  history.replaceState({ screen: "list" }, "");
  changed("screen", "list", "link");
  if (!S.pairing) return;
  link = new Link({
    routes,
    identity,
    onState: linkState,
    onLinked: linked,
    onLine: line,
  });
  setLink(link);
  link.start();
  tryingOffer();
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      link.kick();
      // Back on the phone: the conversation shown is seen.
      if (S.screen === "thread" && S.current) {
        seen(S.current);
        cardsShown(S.current);
      }
    } else if (S.current) saveDraftNow(S.current);
  });
  addEventListener("online", () => link.kick());
  // Typing in any field counts, not only in the composer (which notes its own).
  document.addEventListener("input", noteTyping, true);
  addEventListener("pagehide", () => S.current && saveDraftNow(S.current));
  // Durations said in the composer ("back in 3 min") follow the clock.
  setInterval(() => changed("composer", "connectors"), 30000);
}

main();
