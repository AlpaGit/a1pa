// The commands typed at `/` at the start of the field, as the engine's one registry has them
// (`crates/engine/src/slash.rs`, sent in the page's boot table), read one for one: the list that
// filters while the first word is typed (a1pa's own commands, then the user's prompt templates,
// then the commands of the conversation's CLI), what a line typed asks for, and a template's
// words with what was typed after it. Never blocking: a line that names nothing known goes as a
// message, and `//` sends a `/` as written.

import { fold } from "./fold.js";

/** The word after `/` at the very start of `line` and the words after it; null for no command. */
function commandWord(line) {
  if (!line.startsWith("/")) return null;
  const rest = line.slice(1);
  const m = /\s/.exec(rest);
  const end = m ? m.index : rest.length;
  const word = rest.slice(0, end);
  if (!word || word.includes("/")) return null;
  return { word, words: rest.slice(end).trim() };
}

/** The command of `reg` named `word`, in either language. */
function named(reg, word) {
  const w = fold(word);
  return reg.find((c) => c.fr === w || c.en === w) || null;
}

/** Whether `cli` (`{ name, commands, smart }`) offers its command `name`: its `/compact` is
 * a1pa's while Smart-Compact is on. */
function cliOffers(cli, name) {
  return !(cli.smart && name === "compact");
}

/** Whether `word` runs command `c` of a CLI: its name, or another name of it (`review`). */
function names(c) {
  return [c.name, ...(c.aliases || [])];
}

/** Whether `line` is one of the CLI's commands the list offers, typed whole: it goes as typed. */
export function runs(cli, line) {
  const c = commandWord(line);
  return !!c && cliOffers(cli, c.word) && cli.commands.some((x) => names(x).includes(c.word));
}

/**
 * The commands of the CLI connector `view` runs through (`{ name, commands, smart }`), in a
 * conversation working in `folders` (none: a chat) where Smart-Compact is `smart`: in folders,
 * those it announces there once read (`view.in_folders`: the user's own and the folders'), until
 * then and in a chat, those it announces at rest; Smart-Compact on, none (a turn starts with the
 * view, the CLI would read a command as words).
 */
export function cliOf(view, smart, folders, name) {
  const there = folders.length > 0 && (view.in_folders || []).find((f) => f.folders.length === folders.length && f.folders.every((d, i) => d === folders[i]));
  const commands = there ? there.commands : view.commands || [];
  if (smart || commands.length === 0) return { name: "", commands: [], smart };
  return { name, commands, smart };
}

/** A template's words with `words` put in: `$ARGUMENTS` all of them, `$1`, `$2` each. */
export function expand(body, words) {
  const parts = words.split(/\s+/).filter(Boolean);
  return body.replace(/\$(ARGUMENTS|\d+)/g, (whole, what) => {
    if (what === "ARGUMENTS") return words;
    const n = Number(what);
    return n > 0 ? parts[n - 1] || "" : whole;
  });
}

/**
 * What `line` asks for: `{ run: { cmd, words } }` for one of a1pa's commands (by its name in the
 * code), `{ template: { text, model } }` for a template, else `{ send }`, the message as it goes.
 */
export function typed(line, reg, templates) {
  if (line.startsWith("//")) return { send: line.slice(1) };
  const c = commandWord(line);
  if (!c) return { send: line };
  const cmd = named(reg, c.word);
  // A command reads one line of words, and one that takes none runs alone: anything more is a
  // message that starts with its name, sent as typed.
  if (cmd && !c.words.includes("\n") && (!c.words || cmd.words)) return { run: { cmd: cmd.cmd, words: c.words } };
  const t = templates.find((x) => x.name.toLowerCase() === c.word.toLowerCase());
  if (t) return { template: { text: expand(t.body, c.words), model: t.model || null } };
  return { send: line };
}

/**
 * The list for `field` while its first word is typed after a `/` at its very start, or null:
 * `[{ name, about, kind, cmd?, cli? }]`, a1pa's commands first (by the name in `lang`, or the
 * other language's from three letters), then the templates, then the CLI's. `about(name)` says
 * what one of a1pa's commands does.
 */
export function offered(field, reg, lang, about, templates, cli) {
  if (!field.startsWith("/")) return null;
  const typedWord = field.slice(1);
  if (typedWord.startsWith("/") || /\s/.test(typedWord)) return null;
  const w = fold(typedWord);
  const starts = (name) => fold(name).startsWith(w);
  const other = [...typedWord].length >= 3;
  const out = [];
  for (const c of reg) {
    const shown = lang === "fr" ? c.fr : c.en;
    const name = starts(shown) ? shown : other && starts(c.fr) ? c.fr : other && starts(c.en) ? c.en : null;
    if (name) out.push({ name, about: about(c.about), kind: "a1pa", cmd: c.cmd, words: c.words });
  }
  for (const t of templates) if (starts(t.name)) out.push({ name: t.name, about: t.about, kind: "template" });
  for (const c of cli.commands) {
    // By its name, else by another name it runs by, as typed (`/rev`: `review`).
    const name = cliOffers(cli, c.name) && names(c).find(starts);
    if (name) out.push({ name, about: c.description || "", kind: "cli", cli: cli.name });
  }
  // A name typed whole comes first (a stable sort keeps the rest in order).
  return out.sort((a, b) => (fold(a.name) === w ? 0 : 1) - (fold(b.name) === w ? 0 : 1));
}

/** The field once line `o` of the list is completed: its name, then a space when it takes words. */
export function completed(o) {
  const words = o.kind === "a1pa" ? o.words : true;
  return `/${o.name}${words ? " " : ""}`;
}

/**
 * The pick for a template's model in a conversation on `current`: on its connector when it
 * offers the model (case aside), else on the first other that does; the conversation's choice as
 * it is when it runs on that model already. `models(connector)` lists a connector's model ids.
 */
export function pickFor(model, current, connectors, models) {
  const order = current ? [current.connector, ...connectors.filter((c) => c !== current.connector)] : connectors;
  for (const connector of order) {
    const found = models(connector).find((m) => m.toLowerCase() === model.toLowerCase());
    if (!found) continue;
    if (current && current.connector === connector && current.model === found) return current;
    return { connector, model: found, effort: null, speed: null };
  }
  return null;
}
