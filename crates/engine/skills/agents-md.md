---
name: agents-md
description: Always on in a project with an AGENTS.md or CLAUDE.md. How to record rules, decisions and progress without bloating the instruction file that every agent session loads.
---

# Keeping instruction files small

The instruction file (AGENTS.md, CLAUDE.md) is loaded whole at the start of every session and every subagent. Every
byte in it is paid on every request. A file that grows too big makes compactions loop, then no prompt fits at all.

- Keep in it only what an agent needs for most tasks: the goal, the hard rules, the commands, where things live.
  Keep it under 40 KB; aim for 20 KB.
- One rule in one place. Elsewhere, link to it in one line.
- Never use it as a journal. A lot report, a session log, a status, a measurement or a list of what was done goes in
  the commit message, the decision file or the project plan, never here.
- A decision is one short file (context, choice, why, consequences) plus one line in an index. Once accepted it does
  not grow: later work goes in its own file or in the commit, and a changed decision is a new decision that replaces
  the old one.
- Status and what is left live in one plan file. Counts and totals are computed by a script or a check, never typed.
- A rule the user gives you goes in the instruction file, not only in your own memory, so every agent and every tool
  sees it.
- Before adding to the instruction file, check its size. If your change pushes it over the limit, move detail out
  first, in the same change.
- Never read a file over 100 KB whole: search it.
