---
name: windows-shell
description: Use when running shell commands or scripts on Windows (PowerShell, Git Bash, cmd), or when a command behaves strangely there.
---

# Windows shell

Known traps on Windows. Each one has corrupted files or hidden a failure before.

- Prefer Bash when you have it (Git Bash on Windows): it is the shell you know best.
- Keep each shell command short, under about 3 KB. On Windows a longer command is broken on its way to the shell
  (a heredoc ends early, an escaped `\n` turns into a real line break, an escaped `\0` into a NUL byte), whatever
  its quotes. Anything longer, and any script with backslashes (escapes, regexes, Windows paths), goes in a file
  written with the file tool, then runs by path.
- Change files with the file tools (Edit, Write, apply_patch), not with a script that rewrites them, unless the
  change is mechanical and spans many files; then write that script to a file first.
- PowerShell splits an argument like `-Pretro.strict` at the dot: quote it (`"-Pretro.strict"`). Otherwise the build
  runs without it and still reports success.
- In Git Bash, `grep -c $'\r'` matches every line. To check line endings, read the bytes with a small script that
  counts `\r\n`.
- Paths over 260 characters break worktrees and deep build folders: set `git config core.longpaths true`, and delete
  deep folders through `\\?\` paths.
- Before blaming the code, check which runtime a tool picks up (`where java`, `java -version`, `JAVA_HOME`): an old
  one on the PATH can start the build.
- A server started from an agent's shell dies with the session or under memory pressure. Start it detached, with its
  logs in a known folder outside the repository root.
