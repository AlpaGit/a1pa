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
- Never detach a program (WMI, `Start-Process`, `start`, a scheduled task, `pythonw`) nor open a console. What must go
  on after the command (a server, a build, a training, a sync) goes through `run_background`: it opens no window, for
  itself or for what it starts, outlives the turn and a1pa itself, and a message tells you when it ends. Your CLI's own
  background tasks do for what may die with a1pa.
- Only when you have no such tool: start it with a hidden console, which everything it starts then shares, its logs in
  a known folder outside the repository. `$s = New-CimInstance Win32_ProcessStartup -ClientOnly -Property
  @{ShowWindow=[uint16]0}`, then `Invoke-CimMethod Win32_Process Create -Arguments @{CommandLine='...';
  CurrentDirectory='...'; ProcessStartupInformation=$s}`. Not `pythonw`: with no console to share, each `ssh` or `git`
  it runs opens a window of its own.
