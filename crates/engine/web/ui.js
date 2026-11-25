// What every screen of the phone app uses: elements, icons, texts in the interface's language,
// and the words a number or a model needs (durations, costs, model names, usage).

const BOOT = self.A1PA_BOOT || { build: "", texts: { fr: {}, en: {} } };

let lang = "en";

/** The interface's language: the settings' choice, or the phone's own. */
export function setLanguage(choice) {
  const sys = (navigator.language || "en").toLowerCase().startsWith("fr") ? "fr" : "en";
  lang = choice === "french" ? "fr" : choice === "english" ? "en" : sys;
  document.documentElement.lang = lang;
  return lang;
}

export function language() {
  return lang;
}

/** A text by name, its `{holes}` filled. */
export function t(name, vars) {
  const table = BOOT.texts[lang] || {};
  let s = table[name] ?? (BOOT.texts.en || {})[name] ?? name;
  if (vars) for (const k in vars) s = s.split(`{${k}}`).join(String(vars[k]));
  return s;
}

export const build = BOOT.build;

/** The notes a turn cut by a closing app leaves, as the models read them (in English). */
const NOTES = BOOT.notes || {};

/** The memory's own tools, by name (the engine's list). */
const MEMORY_TOOLS = new Set(BOOT.memory_tools || []);

/** Whether a logged call (`Name {json}`) opens the memory. */
export function isMemoryCall(text) {
  const name = text.split(/[\s{]/, 1)[0];
  return MEMORY_TOOLS.has(name);
}

/** The quiet line such a note shows as, in the interface's language; null for any other. */
export function cutTurnLine(text) {
  if (NOTES.cut && text === NOTES.cut) return t("cut_turn");
  if (NOTES.resumed && text === NOTES.resumed) return t("resumed");
  return null;
}

/** A note that opens a fresh start (`fresh::read_note`): the title it names (null: untitled) and
 * the brief; null for any other note. */
export function freshNote(text) {
  // The engine's own words (`notes.fresh`): its head, what follows the title, the untitled name.
  const [head, tail, untitled] = NOTES.fresh || [];
  if (!head || !text.startsWith(head)) return null;
  const at = text.indexOf(tail, head.length);
  if (at < 0) return null;
  const title = text.slice(head.length, at);
  return { title: title === untitled ? null : title, brief: text.slice(at + tail.length) };
}

/** An element: `el("div.row", { onclick }, child, "text")`. */
export function el(spec, attrs, ...kids) {
  const [tag, ...classes] = spec.split(".");
  const node = document.createElement(tag || "div");
  if (classes.length) node.className = classes.join(" ");
  if (attrs) {
    for (const k in attrs) {
      const v = attrs[k];
      if (v === undefined || v === null || v === false) continue;
      if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
      else if (k === "text") node.textContent = v;
      else if (k === "class") node.className += (node.className ? " " : "") + v;
      else if (k === "dataset") Object.assign(node.dataset, v);
      else if (k === "style") node.style.cssText = v;
      else if (v === true) node.setAttribute(k, "");
      else node.setAttribute(k, v);
    }
  }
  for (const kid of kids) add(node, kid);
  return node;
}

function add(node, kid) {
  if (kid === null || kid === undefined || kid === false) return;
  if (Array.isArray(kid)) kid.forEach((k) => add(node, k));
  else node.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
}

/** Replaces a node's children. */
export function fill(node, ...kids) {
  node.replaceChildren();
  for (const kid of kids) add(node, kid);
  return node;
}

// The desktop's icon set (lucide, one 2 px stroke), drawn at the size of the text.
const PATHS = {
  "arrow-up": '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  "arrow-down": '<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>',
  stop: '<rect width="12" height="12" x="6" y="6" rx="2" fill="currentColor" stroke="none"/>',
  "list-plus": '<path d="M11 12H3"/><path d="M16 6H3"/><path d="M16 18H3"/><path d="M18 9v6"/><path d="M21 12h-6"/>',
  // A work list's items by their state (`worklists.js`), and its main action.
  square: '<rect width="18" height="18" x="3" y="3" rx="2"/>',
  "square-check": '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="m9 12 2 2 4-4"/>',
  minus: '<path d="M5 12h14"/>',
  play: '<polygon points="6 3 20 12 6 21 6 3"/>',
  pause: '<rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  plus: '<path d="M5 12h14"/><path d="M12 5v14"/>',
  "chevron-left": '<path d="m15 18-6-6 6-6"/>',
  "chevron-down": '<path d="m6 9 6 6 6-6"/>',
  "chevron-right": '<path d="m9 18 6-6-6-6"/>',
  users: '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><path d="M16 3.128a4 4 0 0 1 0 7.744"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><circle cx="9" cy="7" r="4"/>',
  bell: '<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/>',
  archive: '<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
  "pin-off": '<path d="M12 17v5"/><path d="M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"/><path d="m2 2 20 20"/><path d="M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11"/>',
  sparkles:
    '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/>',
  "more-horizontal": '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  pencil:
    '<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>',
  trash: '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>',
  copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  eye: '<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>',
  plus: '<path d="M5 12h14"/><path d="M12 5v14"/>',
  "message-square": '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
  "git-branch": '<line x1="6" x2="6" y1="3" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>',
  "folder-open":
    '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
  "folder-minus":
    '<path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  zap: '<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>',
  undo: '<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"/>',
  "zap-echo": '<polyline points="15.5 3 15 9 22 9 14.5 20.5" stroke-opacity="0.5"/><polygon points="11 2 2 13 10 13 9 22 18 11 10 11 11 2"/>',
  "zap-filled": '<polygon fill="currentColor" points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>',
  "zap-echo-filled":
    '<polyline points="15.5 3 15 9 22 9 14.5 20.5" stroke-opacity="0.5"/><polygon fill="currentColor" points="11 2 2 13 10 13 9 22 18 11 10 11 11 2"/>',
  "alert-circle": '<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>',
  "alert-triangle":
    '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  clock: '<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>',
  flag: '<path d="M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528"/>',
  "refresh-cw":
    '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
  pin: '<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>',
  x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  "file-text":
    '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>',
  paperclip: '<path d="m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"/>',
  "corner-down-right": '<path d="m15 10 5 5-5 5"/><path d="M4 4v7a4 4 0 0 0 4 4h12"/>',
  terminal: '<path d="m4 17 6-6-6-6"/><path d="M12 19h8"/>',
  monitor: '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
  image: '<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>',
  asterisk: '<path d="M12 6v12"/><path d="M17.196 9 6.804 15"/><path d="m6.804 9 10.392 6"/>',
  "qr-code":
    '<rect width="5" height="5" x="3" y="3" rx="1"/><rect width="5" height="5" x="16" y="3" rx="1"/><rect width="5" height="5" x="3" y="16" rx="1"/><path d="M21 16h-3a2 2 0 0 0-2 2v3"/><path d="M21 21v.01"/><path d="M12 7v3a2 2 0 0 1-2 2H7"/><path d="M3 12h.01"/><path d="M12 3h.01"/><path d="M12 16v.01"/><path d="M16 12h1"/><path d="M21 12v.01"/><path d="M12 21v-1"/>',
  "wifi-off":
    '<path d="M12 20h.01"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/><path d="M5 12.859a10 10 0 0 1 5.17-2.69"/><path d="M19 12.859a10 10 0 0 0-2.007-1.523"/><path d="M2 8.82a15 15 0 0 1 4.177-2.643"/><path d="M22 8.82a15 15 0 0 0-11.288-3.764"/><path d="m2 2 20 20"/>',
};

export function icon(name, cls) {
  const span = document.createElement("span");
  span.className = "icon" + (cls ? " " + cls : "");
  span.setAttribute("aria-hidden", "true");
  span.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${PATHS[name] || ""}</svg>`;
  return span;
}

/** A button with an icon only: its name for screen readers and as a tooltip. */
export function iconButton(name, label, onclick, cls) {
  return el("button.icon-btn" + (cls ? "." + cls : ""), { type: "button", "aria-label": label, title: label, onclick }, icon(name));
}

/** A wait, the way one says it: "3 min", "2 h 10", "4 j 6 h" (never "0 min"). */
export function duration(ms) {
  const min = Math.floor((Math.max(0, ms) + 59999) / 60000);
  const d = Math.floor(min / 1440);
  const h = Math.floor((min % 1440) / 60);
  const m = min % 60;
  if (d === 0 && h === 0) return t("dur_min", { m });
  if (d === 0 && m === 0) return t("dur_h", { h });
  if (d === 0) return t("dur_hm", { h, m: String(m).padStart(2, "0") });
  if (h === 0) return t("dur_d", { d });
  return t("dur_dh", { d, h });
}

function decimal(x, digits) {
  const s = x.toFixed(digits);
  return lang === "fr" ? s.replace(".", ",") : s;
}

/** A count of tokens: `840`, `12,5 k`, `3,1 M`. */
export function tokens(n) {
  if (n < 1000) return String(n);
  if (n < 1e6) return decimal(n / 1e3, 1) + " k";
  if (n < 1e9) return decimal(n / 1e6, 1) + " M";
  return decimal(n / 1e9, 1) + (language() === "fr" ? " Md" : " B");
}

/** A count, its thousands apart: `1\u00a0043` in French, `1,043` in English (`tally::said::count`). */
export function count(n) {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, language() === "fr" ? "\u00a0" : ",");
}

/** A size in bytes: `512 o`, `1,5 Ko` in French, `1.5 KB` in English (`tally::said::bytes`). */
export function bytes(n) {
  const units = language() === "fr" ? ["o", "Ko", "Mo", "Go"] : ["B", "KB", "MB", "GB"];
  if (n < 1000) return `${n} ${units[0]}`;
  if (n < 1e6) return `${decimal(n / 1e3, 1)} ${units[1]}`;
  if (n < 1e9) return `${decimal(n / 1e6, 1)} ${units[2]}`;
  return `${decimal(n / 1e9, 1)} ${units[3]}`;
}

/** A rate in hundredths, one decimal: `3,3`. */
export function hundredths(centi) {
  return decimal(centi / 100, 1);
}

/** A cost in micro-dollars, rounded to the nearest cent with thousands grouped (`tally::said::dollars_in`). */
export function dollars(micros) {
  const cents = Math.floor((Math.max(0, micros) + 5000) / 10000);
  const whole = Math.floor(cents / 100);
  const frac = String(cents % 100).padStart(2, "0");
  const sep = lang === "fr" ? "," : ".";
  return t("cost", { amount: `${count(whole)}${sep}${frac}` });
}

/** A spend amount: positive sub-cent spend reads `<\u00a00,01\u00a0$` or `<\u00a0$0.01`, zero stays `0,00\u00a0$` or `$0.00` (`tally::said::cost_in`). */
export function cost(micros) {
  return micros > 0 && micros < 10000 ? "<\u00a0" + dollars(10000) : dollars(micros);
}

/** What a separator banned from the interface (AGENTS.md §4) stands for, by code point. */
function separator(c) {
  const n = c.charCodeAt(0);
  if (n === 0xb7 || n === 0x2022 || n === 0x2219) return "dot";
  if (n === 0x2014 || n === 0x2015) return "dash";
  if (n === 0x2012 || n === 0x2013) return "range";
  return null;
}

/**
 * Words shown as they came (a provider's), without the separators banned from the interface:
 * the rule of the engine's `words::plain` (crates/engine/src/words.rs), case for case.
 */
export function clean(text) {
  const s = String(text || "");
  let out = "";
  for (let k = 0; k < s.length; k++) {
    const m = separator(s[k]);
    if (!m) {
      out += s[k];
      continue;
    }
    const next = s[k + 1];
    const spacedAfter = next === " ";
    const head = out.replace(/ +$/, "");
    // At the start of a line: a list's mark.
    if (head === "" || head.endsWith("\n")) {
      out += spacedAfter ? "-" : "- ";
      continue;
    }
    // Inside a word.
    if (!out.endsWith(" ") && !spacedAfter && next !== undefined && !/\s/.test(next)) {
      out += m === "dot" ? " " : m === "dash" ? ", " : "-";
      continue;
    }
    // Between phrases.
    const after = spacedAfter ? s[k + 2] : next;
    out = head;
    const before = out[out.length - 1];
    if (m === "range" && /[0-9]/.test(before || "") && /[0-9]/.test(after || "")) {
      out += "-";
      if (spacedAfter) k++;
      continue;
    }
    const end = after === undefined || after === "\n" || after === "\r";
    if (end || (before && ".,;:!?".includes(before))) {
      if (!end && !spacedAfter) out += " ";
      continue;
    }
    const capital = m !== "range" && after !== after.toLowerCase();
    out += capital ? "." : ",";
    if (!spacedAfter) out += " ";
  }
  return out;
}

/** Diacritics and case folded, to match what is typed against what is shown. */
export { fold } from "./fold.js";

/** The models each connector offers, by connector id, as the PC said at the link (`Phone`). */
let models = {};

export function setModels(next) {
  models = next && typeof next === "object" ? next : {};
}

/**
 * The models a connector offers, best first: `[{ id, label }]`, as the PC lists them, else from
 * what the settings and the list name (a connector added since the link).
 */
export function catalog(connector, fallback) {
  const listed = models[connector];
  if (Array.isArray(listed) && listed.length) return listed.map((m) => ({ id: m.id, label: m.label || modelLabel(m.id), about: m.about || "" }));
  return [...new Set(fallback)].map((id) => ({ id, label: modelLabel(id) }));
}

/**
 * The speeds a model runs at beyond its normal one, as the PC lists them: `[{ id, label, price }]`,
 * named in the PC's language; none for a model the PC did not list.
 */
export function speedsOf(connector, model) {
  const m = lineOf(models[connector], model);
  return (m && Array.isArray(m.speeds) && m.speeds) || [];
}

/**
 * The effort levels of a model, least first, as the PC lists them: `[{ id, label }]`, named in the
 * PC's language; none for a model without levels.
 */
export function effortsOf(connector, model) {
  const m = lineOf(models[connector], model);
  return (m && Array.isArray(m.efforts) && m.efforts) || [];
}

/**
 * The effort level a model runs at with `chosen` (the conversation's pick): that one where the
 * model takes it, else the model's own default level, as the PC says it (always a real level:
 * there is no "default" choice); null for a model without levels.
 */
export function effortInForce(connector, model, chosen) {
  const levels = effortsOf(connector, model);
  const m = lineOf(models[connector], model);
  const found = levels.find((l) => l.id === chosen) || levels.find((l) => m && l.id === m.effort);
  if (found || !levels.length) return found || null;
  // The PC says each model's default; without it, the engine's own rule: "medium", else the
  // middle level (the lower of two).
  return levels.find((l) => l.id === "medium") || levels[Math.floor((levels.length - 1) / 2)];
}

/** The effort level from which a model searches a conversation's memory on its own, as the PC
 * lists it (`{ id, label }`); null when the PC knows of no such floor. */
export function recallOf(connector, model) {
  const m = lineOf(models[connector], model);
  return (m && m.recall && effortsOf(connector, model).find((l) => l.id === m.recall)) || null;
}

/** A word with its first letter up ("Élevé"). */
export function capitalized(word) {
  return word ? word.charAt(0).toUpperCase() + word.slice(1) : word;
}

/** A model as the PC listed it, found by its id or by another id that names it there (`aka`:
 * an alias a conversation's pick may hold, as `opus` for the Opus the account lists). */
function lineOf(listed, model) {
  if (!Array.isArray(listed) || !model) return null;
  return listed.find((x) => x && x.id === model) || listed.find((x) => x && Array.isArray(x.aka) && x.aka.includes(model)) || null;
}

/** Whether two ids name the same model of a connector, as the PC listed them. */
export function sameModel(connector, a, b) {
  if (a === b) return true;
  const x = lineOf(models[connector], a);
  return !!x && x === lineOf(models[connector], b);
}

/** The icon of a speed after the model's name: a filled bolt, with its outlined echo for the
 * fastest; none for the normal speed (the panel's toggle shows the outlined bolt then). */
export function speedIcon(speed) {
  if (!speed) return null;
  return speed === "ultrafast" ? "zap-echo-filled" : "zap-filled";
}

/** A model's id as people read it, when the engine did not name it ("Opus 5.5"). */
export function modelLabel(id) {
  if (!id) return t("model");
  for (const list of Object.values(models)) {
    const known = lineOf(list, id);
    if (known && known.label) return known.label;
  }
  if (id.startsWith("demo-")) return `${t("demo")} (${id.slice(5)})`;
  const words = id
    .replace(/^claude-/, "")
    .split(/[- ]/)
    .filter((w) => w && !(w.length === 8 && w.startsWith("20") && /^\d+$/.test(w)))
    .map((w) => {
      if (w === "gpt") return "GPT";
      if (w === "demo") return t("demo");
      if (/^\d+$/.test(w)) return w;
      return w[0].toUpperCase() + w.slice(1);
    });
  let out = "";
  words.forEach((w, k) => {
    if (k > 0) {
      const prevDigit = /^\d+$/.test(words[k - 1]);
      const digit = /^\d+$/.test(w);
      out += prevDigit && digit ? "." : words[k - 1] === "GPT" ? "-" : " ";
    }
    out += w;
  });
  return out;
}

/** A model's range inside its family: `opus` for `claude-opus-5-5`, `sol` for `gpt-6.1-sol`. */
function range(model) {
  return model.split("-").find((w) => w && /^[a-z]+$/i.test(w) && w !== "claude" && w !== "gpt") || null;
}

function ranges() {
  const all = Object.values(models).flatMap((list) => (Array.isArray(list) ? list.map((m) => m.id) : []));
  const out = new Set(all.map(range).filter(Boolean));
  for (const r of ["opus", "sonnet", "haiku", "fable", "sol", "luna", "astra", "terra"]) out.add(r);
  return out;
}

/** What a usage window binds: one model or family (its key), or null for the whole account. */
function scope(name) {
  const colon = name.indexOf(":");
  if (colon >= 0) return name.slice(colon + 1);
  if (name === "seven_day_overage_included") return name;
  const last = name.lastIndexOf("_");
  if (last < 0) return null;
  const word = name.slice(last + 1);
  return ranges().has(word) ? word : null;
}

/** Whether a limit or window of `key` binds `model`. */
export function binds(key, model) {
  if (key === model) return true;
  const r = range(model);
  return !!r && r === key;
}

/** The account's fullest live window: what the gauge shows. */
export function topWindow(usage, now) {
  const windows = (usage && usage.windows) || {};
  let best = null;
  for (const name in windows) {
    const w = windows[name];
    if (scope(name) !== null) continue;
    if (w.resets_at && w.resets_at <= now) continue;
    const fillOf = (x) => (x.used >= 0.995 ? 1 : x.used);
    if (
      !best ||
      fillOf(w) > fillOf(best) ||
      (fillOf(w) === fillOf(best) && (w.resets_at || Infinity) < (best.resets_at || Infinity))
    ) {
      best = w;
    }
  }
  return best;
}

/** Until when `model` can't be asked on this connector; null: it can. */
export function limitedFor(view, model, now) {
  let until = view.limited || null;
  for (const key in view.limited_models || {}) {
    if (binds(key, model)) until = Math.max(until || 0, view.limited_models[key]);
  }
  return until && until > now ? until : null;
}

/** A connector's state in a few words: its limit, its sign-in, its window or today's cost. */
export function usageDetail(view, now) {
  if (view.limited && view.limited > now) return t("limited_until", { in: duration(view.limited - now) });
  if (view.link === "Disconnected") return t("disconnected");
  if (view.link === "Missing") return t("not_installed");
  const w = topWindow(view.usage, now);
  const pct = (u) => Math.round(u * 100);
  if (w) {
    return w.resets_at
      ? t("usage_resets", { used: pct(w.used), in: duration(w.resets_at - now) })
      : t("usage_used", { used: pct(w.used) });
  }
  if (view.usage && view.usage.today_micros > 0) return t("usage_today", { cost: dollars(view.usage.today_micros) });
  return "";
}

/** How full a connector is, 0 to 1, or null when nothing tells. */
export function usageFill(view, now) {
  if (view.limited && view.limited > now) return 1;
  const w = topWindow(view.usage, now);
  return w ? Math.min(1, Math.max(0, w.used)) : null;
}

export function kindLabel(kind) {
  const names = {
    "chatgpt-account": "kind_chatgpt_account",
    "openai-api": "kind_openai_api",
    "anthropic-account": "kind_anthropic_account",
    "anthropic-api": "kind_anthropic_api",
    demo: "demo",
  };
  return names[kind] ? t(names[kind]) : kind;
}

export function isAccount(kind) {
  return kind === "chatgpt-account" || kind === "anthropic-account";
}

export const MODES = ["full"];

export function modeLabel(mode) {
  return t(`mode_${mode || "full"}`);
}

/** Why the automatic switch moved a conversation, as the engine says it: a window over its line
 * says which and how full (`over:week:93`). */
export function switchWhy(why) {
  const over = /^over:(short|week|model):(\d+)(?::(\d+))?$/.exec(why || "");
  if (over) {
    const said = t(`why_over_${over[1]}`, { n: over[2] });
    return over[3] ? t("why_line", { said, l: over[3] }) : said;
  }
  const map = {
    "over:spend": "why_spend",
    "resets sooner": "why_expires",
    "signed out": "why_signed_out",
    "at its usage limit": "why_limit",
    "out of credit": "why_credit",
    "usage threshold reached": "why_threshold",
    "back to the preferred account": "why_preferred",
    "back to the project's account": "why_home",
    "the project's account": "why_tied",
    "an account has room again": "why_room_again",
  };
  return t(map[why] || "why_other");
}

/** A short-lived wait that can be cancelled by asking again. */
export function debounce(fn, ms) {
  let timer = null;
  const run = (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
  run.cancel = () => clearTimeout(timer);
  run.now = (...args) => {
    clearTimeout(timer);
    fn(...args);
  };
  return run;
}

/** Whether the user asked the system for less motion. */
export function reducedMotion() {
  return matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** When a conversation last active at `updated` was, at its row's end (`sections::said::row_time`). */
export function rowTime(updated, now) {
  const minutes = Math.floor(Math.max(0, now - updated) / 60000);
  // Nothing under a minute: the row reads as just now.
  if (minutes < 1) return "";
  if (minutes < 60) return t("ago_minutes").replace("{n}", minutes);
  if (minutes < 1440) return t("ago_hours").replace("{n}", Math.floor(minutes / 60));
  if (minutes < 10080) return t("ago_days").replace("{n}", Math.floor(minutes / 1440));
  const d = new Date(updated);
  return t("row_date").replace("{day}", d.getDate()).replace("{month}", t("analytics.month_" + d.getMonth()));
}

/** The same moment in a sentence, for the head of a conversation's sheet. */
export function rowTimeSentence(updated, now) {
  const compact = rowTime(updated, now);
  if (!compact) return t("ago_now_prose");
  return /^\d/.test(compact) ? t("ago_prose").replace("{ago}", compact) : compact;
}

/** The working copy a conversation works in: its record while its first folder is that copy. */
export function inCopy(m) {
  return m && m.copy && m.folders && m.folders[0] === m.copy.path ? m.copy : null;
}
