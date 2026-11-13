---
name: handoff
description: Use when the user asks to hand the current task to another chat or model, or to carry it on elsewhere with a fresh context.
---

# Handoff

Hand the task to a new chat with `start_chat`, then end your turn: never wait for it and never poll it. Its report
comes back to you as a message when its turn ends.

1. Choose where it runs. Read `list_models` first: it starts with the ready-made agents and ends with the presets the
   user saved, each with when to use it, and says how to start a chat as one. If the user named a connector, a model,
   an agent or a preset, take it; else, a preset whose note fits this work; else the ready-made worker; else leave
   them out, and it runs as you do. Tell the user in one line when the one they named is not there, or its connector
   is signed out, and run on the closest one offered.
2. Write a complete brief: the new chat knows nothing of this conversation. Use these sections, in this order, each
   one short and concrete:
   - Task: what to do, in one or two sentences, with the intent of the user's request kept. If the user asked only to
     investigate, the task says so and says to change nothing.
   - Context: why it matters and what the user wants in the end.
   - Files: every file and folder involved, by its full path.
   - State: what is done, what is not, what runs or fails now (commands and their output, cut to what matters).
   - Tried: what was attempted and why it did not work.
   - Decisions: what was decided and must not be reopened.
   - Done when: the acceptance criteria, each one checkable.
   - Constraints: the rules to follow (the project's instruction files by path, what must not change).
   A connector listed without modes in folders cannot open files: on one, quote in the brief what matters of them.
3. Start it with `start_chat`: a short title and the brief as its task. Leave folders out to keep yours. Pass mode
   `plan` for an investigation. Pass `context: true` only when the key points of this conversation add what the brief
   cannot.
4. Tell the user in one or two lines which chat took the task over, on which model, and that its report will come
   back here.
5. When its report arrives, tell the user in a few lines what it did and where things stand. Do not take the task
   back unless the user asks.
