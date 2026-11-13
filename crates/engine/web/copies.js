// "Work in a copy" (`crates/engine/src/copies`), as the phone offers it: the folder sheet's entry
// and `/copy`, made on the PC; the line under the composer says it being made, made, its setup's
// failures, a setup held for the user's word ("Prepare"), or why it could not be. The words are
// the engine's (`copies.` in the boot table), read one for one as `copies::said` reads them.

import { t } from "./ui.js";

/** Where `f` lies within folder `root`: "" for the root, the rest from its separator on, null
 * when not within it (Windows compares without case, as `copies::within` does). */
function within(f, root) {
  const [a, b] = /^[A-Za-z]:/.test(root) ? [f.toLowerCase(), root.toLowerCase()] : [f, root];
  if (a === b) return "";
  for (const sep of ["\\", "/"]) {
    if (a.startsWith(b + sep)) return f.slice(root.length);
  }
  return null;
}

/** The copy conversation `m` works in (`Meta::in_copy`): its record, while its first folder is in
 * that copy. */
export function inCopy(m) {
  const c = m && m.copy;
  const first = m && m.folders && m.folders[0];
  return c && first && within(first, c.path) !== null ? c : null;
}

/** Whether "Work in a copy" is offered for conversation `m` (its meta) with `count` messages:
 * tied to a folder, no copy yet, nothing said in it yet, and none being made. */
export function offered(m, count, line) {
  if (!m || inCopy(m) || !(m.folders && m.folders.length) || count > 0) return false;
  return !(line && line.id === m.id && line.text === t("copies.making"));
}

/** Whether conversation `m`'s copy holds its setup for the user's word, and nothing runs it. */
export function held(m, line) {
  const c = inCopy(m);
  if (!c || !c.held) return false;
  return !(line && line.id === m.id && line.text === t("copies.preparing"));
}

/** What `/copy` makes from its words (`said::from_words`): nothing, a new branch; `#12`, a pull
 * request; a word, a branch that exists; null for more than one word. */
export function fromWords(words) {
  const w = String(words || "").trim();
  if (!w) return "New";
  if (/\s/.test(w)) return null;
  const pr = /^#(\d+)$/.exec(w);
  return pr ? { Pr: Number(pr[1]) } : { Branch: w };
}

/** A setup step that failed, in words (`said::step`). */
export function step(f) {
  const why = f.why;
  let what;
  if (why === "TooLong") what = t("copies.step_too_long", { line: f.line });
  else if (why === "Lost") what = t("copies.step_lost");
  else if (why.Exit !== undefined) what = why.Exit === null ? t("copies.step_ended", { line: f.line }) : t("copies.step_exit", { line: f.line, code: why.Exit });
  else if (why.Start !== undefined) what = t("copies.step_start", { line: f.line, why: why.Start });
  else what = t("copies.step_unreadable", { line: f.line, why: why.Unreadable });
  return f.said ? t("copies.step_said", { step: what, said: f.said }) : what;
}

function steps(failed) {
  return failed.map(step).join(t("copies.steps_apart"));
}

/** What the line says of a copy made (`said::made_line`). */
export function madeLine(made) {
  if (made.failed && made.failed.length) return t("copies.setup_failed", { steps: steps(made.failed) });
  return t("copies.made", { branch: made.copy.branch });
}

/** What the line says once a held setup ran (`said::prepared_line`). */
export function preparedLine(reply) {
  if (reply && reply.Ok) return reply.Ok.length ? t("copies.setup_failed", { steps: steps(reply.Ok) }) : t("copies.prepared");
  return failure(reply && reply.Err);
}

/** What the line says of a copy's work nobody asked for (`said::aside_line`). */
export function asideLine(aside) {
  if (aside && aside.Setup) return preparedLine({ Ok: aside.Setup });
  const why = aside && aside.NotMadeAgain;
  return t("copies.not_made_again", { why: String(why || "").trim() });
}

/** Why a copy could not be made, in a line (`said::failure`; a forge's reason in its CLI's words,
 * or the plain line). */
export function failure(f) {
  if (f === "NotRepo") return t("copies.not_repo");
  if (f === "NoCommit") return t("copies.no_commit");
  if (f === "Said") return t("copies.said_already");
  if (f && f.NoBranch !== undefined) return t("copies.no_branch", { branch: f.NoBranch });
  // The forge's CLI's own words, as they are (`forge::said::error`); its other reasons, which
  // name a CLI the page does not know, plainly.
  const forge = f && f.Forge && f.Forge.Failed;
  if (forge && String(forge).trim()) return String(forge).trim();
  const words = f && f.Git;
  return words && String(words).trim() ? t("copies.failed", { why: String(words).trim() }) : t("copies.failed_plain");
}

/** `m`'s folders, those within its copy given as the same place in its repository
 * (`copies::outside`): the copy is that conversation's alone. */
export function outside(m) {
  const folders = (m && m.folders) || [];
  const c = inCopy(m);
  if (!c) return folders;
  return folders.map((f) => {
    const rest = within(f, c.path);
    return rest === null ? f : c.repo + rest;
  });
}
