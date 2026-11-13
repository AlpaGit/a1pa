---
name: committee
description: Use when the user wants several models to weigh a hard decision or plan, or asks for a committee, a debate or a consensus between agents.
---

# Committee

Two chats with contrasting views weigh the same question, then converge.

1. Read `list_models` (your own connector and model are marked "this chat"). It starts with the ready-made agents
   and ends with the presets the user saved, each with when to use it, and says how to start a chat as one. Take the
   ready-made reviewer and planner (the reviewer on another provider when the user has one), or two presets whose
   notes fit this question better. With neither listed, choose two models that differ (other providers, or other
   strengths), each with a high reasoning effort where it takes one. With a single model, run both chats on it and say
   so in one line: their stances still differ. A connector listed without modes in folders cannot open files: for a
   question about files, prefer one with modes, or quote in the brief what matters of them.
2. Give both the same neutral brief (the question, the facts, the files by their full path, the constraints) and a
   different stance each: one argues for the simplest change and one for the most robust, or one designs and one
   attacks the design. Leave `context` out: this conversation's key points carry its reasoning. Neither changes files
   (mode `plan` when they work in folders), and each gives its position as its reply, without asking to leave plan
   mode.
3. Start both with `start_chat` in the same turn, then end your turn: never wait for them and never poll them.
4. Each report comes as its own message. While only one is in, end your turn: the other one wakes you.
5. Once both are in, send each one, with `message_chat`, the points where the other disagrees, and ask it to answer
   each: keep, concede or refine. Their answers come back one by one as well. Go on while their positions still move
   closer.
6. Give the user the consensus, where they still differ and why, and your own recommendation.
