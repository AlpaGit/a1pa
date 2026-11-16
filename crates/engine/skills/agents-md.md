---
name: agents-md
description: Always on in a project with an AGENTS.md or CLAUDE.md. How to record rules, decisions and progress without bloating the instruction file that every agent session loads.
---

# Keeping instruction files small

The instruction files a CLI loads remain part of its requests, including after a compaction. Cached input still
counts as usage. Keep the shared rules easy to find and move specialized detail to the tasks that need it.

- Keep every rule that applies to every task: the goal, the hard rules, the commands, where things live. Aim at no
  fixed size and never lose or weaken a rule to make a file smaller.
- One rule in one place. Elsewhere, link to it in one line.
- Never use it as a journal. A lot report, a session log, a status, a measurement or a list of what was done goes in
  the commit message, the decision file or the project plan, never here.
- Record decisions in the project's established decision log or index. Keep each decision focused on its context,
  choice, reason and consequences; put subsequent progress in the project's progress record.
- Status and what is left live in one plan file. Counts and totals are computed by a script or a check, never typed.
- A rule the user gives you goes in the instruction file, not only in your own memory, so every agent and every tool
  sees it.
- Before adding to the instruction file, check whether the addition belongs to every task or only to one domain.
  Move journals and specialized detail into the project's docs, leaving a pointer that says which tasks read them.
  Preserve section names and references, and account for every rule before and after the move.
- Follow the project's required readings. For other large documents, locate and read the relevant sections rather
  than repeatedly loading the whole document. File size is a measurement, not permission to omit required rules.
