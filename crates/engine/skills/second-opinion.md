---
name: second-opinion
description: Use when the user asks for a second opinion, an outside view, or another model's take on a question, a plan or a change.
---

# Second opinion

Ask one other chat for an independent view, then go on with your work or end your turn: its answer comes back to you
as a message.

1. Read `list_models` (your own connector and model are marked "this chat"). It starts with the ready-made agents
   and ends with the presets the user saved, each with when to use it, and says how to start a chat as one. Take the
   ready-made reviewer (another provider's model when the user has one), or a preset whose note fits this question
   better. With neither listed, choose a model from another provider when one is there, else another model, else your
   own (a fresh chat still reads without your reasoning), with a high reasoning effort where the model takes one. A
   connector listed without modes in folders cannot open files: for a question about files, prefer one with modes, or
   quote in the brief what matters of them.
2. Brief it without your conclusion: the question, the facts, the files it needs by their full path, the
   constraints. Do not say what you think or what you expect it to find: a reviewer handed the answer tends to
   confirm it. Leave `context` out: this conversation's key points carry its reasoning.
3. Ask it to recommend, not to act: it changes no file and runs nothing that changes anything (mode `plan` when it
   works in folders), and gives its recommendation as its reply, without asking to leave plan mode.
4. Start it with `start_chat`. Never wait for it and never poll it.
5. When its report arrives, give the user its recommendation, where it agrees with yours, where it differs and why,
   and what you suggest now. If the user wants to keep asking it, write to it with `message_chat` (its id is in its
   report) rather than starting another one.
