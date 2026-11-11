use super::*;

/// A page logged at `date` (ms).
fn root(i: u64, kind: Kind, text: &str, date: i64) -> Root {
    Root {
        i,
        kind,
        text: text.into(),
        date,
        images: vec![],
        imported: false,
        line: None,
        more: false,
    }
}

/// Command lines as agents write them, each with what its run counts as: builds and tests
/// through their wrappers and runners, reading, and the rest.
#[test]
fn commands_are_told_by_their_programs_and_words() {
    let cases: &[(&str, Part)] = &[
        // Building, testing, checking and formatting.
        ("cargo test --workspace", Part::Build),
        (
            "cargo +nightly clippy --all-targets -- -D warnings",
            Part::Build,
        ),
        (
            "cd D:/AlpaaChat && powershell -File tools/cargo.ps1 test --workspace 2>&1 | tail -20",
            Part::Build,
        ),
        ("RUST_LOG=debug cargo test", Part::Build),
        ("npm test", Part::Build),
        ("npm run test:unit -- --watch=false", Part::Build),
        ("pnpm --filter web build", Part::Build),
        ("yarn typecheck", Part::Build),
        ("bun run lint", Part::Build),
        ("npx tsc --noEmit", Part::Build),
        ("npx -y prettier --write .", Part::Build),
        ("uv run --with x pytest -q", Part::Build),
        ("python -m pytest tests/", Part::Build),
        ("python3 manage.py test", Part::Build),
        ("node --test", Part::Build),
        ("node scripts/build.js", Part::Build),
        ("go test ./...", Part::Build),
        ("make -j8", Part::Build),
        ("./gradlew assemble", Part::Build),
        ("dotnet build", Part::Build),
        ("deno task check", Part::Build),
        ("./run_tests.sh", Part::Build),
        ("bash -lc 'cargo fmt --all'", Part::Build),
        (
            "\"C:\\WINDOWS\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -Command \"cargo check\"",
            Part::Build,
        ),
        ("cmd /c \"npm run build\"", Part::Build),
        ("timeout 600 ctest --output-on-failure", Part::Build),
        ("if cargo test; then echo ok; fi", Part::Build),
        ("for f in *.rs; do rustfmt $f; done", Part::Build),
        ("$env:RUST_BACKTRACE = 1; cargo test", Part::Build),
        ("$r = cargo build 2>&1", Part::Build),
        ("$HOME/.cargo/bin/cargo test", Part::Build),
        ("npx vite build", Part::Build),
        ("next build", Part::Build),
        ("ng test --watch=false", Part::Build),
        ("php artisan test", Part::Build),
        ("bundle exec rspec spec/models", Part::Build),
        ("npx svelte-check", Part::Build),
        // Reading and searching.
        ("ls -la", Part::Read),
        ("rg -n 'fn main' crates | head -20", Part::Read),
        ("git status && git diff --stat", Part::Read),
        ("git -C D:/AlpaaChat log --oneline -5", Part::Read),
        ("cat Cargo.toml", Part::Read),
        ("Get-ChildItem -Recurse | Select-String foo", Part::Read),
        ("find . -name '*.rs' | wc -l", Part::Read),
        ("sed -n '1,40p' src/main.rs", Part::Read),
        ("gh pr view 12", Part::Read),
        ("cd crates && ls", Part::Read),
        ("git branch", Part::Read),
        ("git config --get user.name", Part::Read),
        ("$env:X = 1; rg foo", Part::Read),
        // Anything else.
        ("git commit -m 'feat: x'", Part::Other),
        ("npm install", Part::Other),
        ("npm run dev", Part::Other),
        ("sed -i 's/a/b/' file.txt", Part::Other),
        ("python -c 'print(1)'", Part::Other),
        ("rm -rf target/tmp", Part::Other),
        ("ls && rm x", Part::Other),
        ("echo hello", Part::Other),
        ("cat > notes.txt", Part::Other),
        ("jq . data.json > out.json", Part::Other),
        ("rg foo > /dev/null", Part::Read),
        (
            "cat <<'EOF' > build.sh
cargo build --release
EOF
chmod +x build.sh",
            Part::Other,
        ),
        ("git branch -D old", Part::Other),
        ("cargo run -- --port 3000", Part::Other),
        ("mkdir build", Part::Other),
        ("rm -rf build", Part::Other),
        ("curl https://example.com/test", Part::Other),
        ("./test.sh", Part::Build),
        ("test -f Cargo.toml && echo yes", Part::Other),
        ("", Part::Other),
    ];
    for (line, want) in cases {
        assert_eq!(command::part(line), *want, "{line}");
    }
}

/// A coding turn rebuilt from its journal: the model's time before a change is writing code, the
/// change's own run too; a build's run is build and tests; a read's is reading; the model's time
/// before a read and before its reply is thinking; two calls made together run one after the
/// other, each to its result; the whole turn is the sum of its parts.
#[test]
fn a_turns_time_is_split_by_what_each_stretch_led_to() {
    let roots = [
        root(0, Kind::User, "fix the bug", 0),
        root(1, Kind::Agent, "Let me look.", 2_000),
        root(2, Kind::Tool, r#"Read {"file_path":"src/a.rs"}"#, 3_000),
        root(3, Kind::Echo, "fn main() {}", 3_500),
        root(
            4,
            Kind::Tool,
            r#"Edit {"file_path":"src/a.rs","old_string":"a","new_string":"b"}"#,
            13_500,
        ),
        root(5, Kind::Echo, "ok", 14_000),
        root(6, Kind::Tool, r#"Bash {"command":"cargo test"}"#, 15_000),
        root(7, Kind::Tool, r#"Grep {"pattern":"fn"}"#, 15_100),
        root(8, Kind::Echo, "test result: ok", 75_100),
        root(9, Kind::Echo, "src/a.rs", 75_200),
        root(10, Kind::Agent, "Fixed.", 80_000),
        // The next turn: the hour between them is nobody's.
        root(11, Kind::User, "thanks", 3_680_000),
        root(12, Kind::Agent, "You're welcome.", 3_683_000),
    ];
    let t = split(&roots);
    assert_eq!(
        t.of(Part::Code),
        10_000 + 500,
        "the model's time to the edit, and the edit"
    );
    assert_eq!(
        t.of(Part::Build),
        60_000 + 100,
        "cargo test, from its call to its result"
    );
    assert_eq!(
        t.of(Part::Read),
        500 + 100,
        "the read, and the search after the build"
    );
    assert_eq!(
        t.of(Part::Think),
        2_000 + 1_000 + 1_000 + 4_800 + 3_000,
        "the first words, the read and the build decided on, the replies"
    );
    assert_eq!(t.of(Part::Other), 0);
    assert_eq!(
        t.total(),
        80_000 + 3_000,
        "each turn whole, nothing between them"
    );
}

/// A turn cut short (a crash, a stop): its call without a result adds nothing past its start,
/// and the resumed turn's note opens a new turn; a result with no call adds nothing either; a
/// chat with no tools is all thinking and answering.
#[test]
fn a_cut_turn_and_a_call_without_its_result_add_nothing_more() {
    let roots = [
        root(0, Kind::User, "build it", 0),
        root(1, Kind::Tool, r#"Bash {"command":"cargo build"}"#, 4_000),
        // The app closes here; it opens hours later and the turn resumes.
        root(2, Kind::Note, crate::resume::NOTE, 7_200_000),
        root(3, Kind::Echo, "a stray result", 7_201_000),
        root(4, Kind::Agent, "Done.", 7_205_000),
    ];
    let t = split(&roots);
    assert_eq!(t.of(Part::Build), 0, "the cut call ran an unknown time");
    assert_eq!(t.of(Part::Think), 4_000 + 4_000);
    assert_eq!(t.total(), 8_000);

    let chat = [
        root(0, Kind::User, "hello", 0),
        root(1, Kind::Agent, "Hi.", 1_500),
    ];
    assert_eq!(split(&chat), Times([0, 0, 0, 0, 1_500]));
}

/// A message sent into the turn while a command runs: the run counts whole, read in a journal as
/// by the engine's own clock; and calls made together count for the strongest of them (a build
/// before a read), whatever order their results come in.
#[test]
fn a_message_sent_during_a_build_leaves_the_build_whole() {
    let roots = [
        root(0, Kind::User, "test it", 0),
        root(1, Kind::Tool, r#"Bash {"command":"cargo test"}"#, 1_000),
        root(2, Kind::User, "and then the docs", 31_000),
        root(3, Kind::Echo, "ok", 61_000),
        root(4, Kind::Agent, "Done, now the docs.", 63_000),
    ];
    assert_eq!(split(&roots), Times([60_000, 0, 0, 0, 1_000 + 2_000]));
    let mut live = Clock::live(0);
    let mut t = Times::default();
    for r in &roots {
        live.step(r, |p, ms| t.add(p, ms));
    }
    assert_eq!(t.of(Part::Build), 60_000, "the engine's clock too");

    let together = [
        root(0, Kind::User, "go", 0),
        root(1, Kind::Tool, r#"Grep {"pattern":"x"}"#, 1_000),
        root(2, Kind::Tool, r#"Bash {"command":"cargo build"}"#, 1_000),
        root(3, Kind::Echo, "found", 2_000),
        root(4, Kind::Echo, "built", 50_000),
    ];
    let t = split(&together);
    assert_eq!((t.of(Part::Build), t.of(Part::Read)), (49_000, 0));
}

/// A call cut into pages is one call, a call of an agent of the protocol reads by its kind, and
/// imported turns count nothing (their dates are another tool's).
#[test]
fn pages_agents_and_imports() {
    let mut head = root(
        1,
        Kind::Tool,
        r#"Write {"file_path":"a.rs","content":"fn"#,
        1_000,
    );
    head.more = true;
    let mut roots = vec![
        root(0, Kind::User, "write it", 0),
        head,
        root(2, Kind::Tool, r#" main() {}"}"#, 1_000),
        root(3, Kind::Echo, "ok", 1_200),
        root(
            4,
            Kind::Tool,
            r#"execute {"command":["cargo","test"]}"#,
            2_000,
        ),
        root(5, Kind::Echo, "ok", 9_000),
    ];
    let t = split(&roots);
    assert_eq!((t.of(Part::Code), t.of(Part::Build)), (1_200, 7_000));
    assert_eq!(t.of(Part::Think), 800);
    for r in &mut roots {
        r.imported = true;
    }
    assert_eq!(split(&roots), Times::default());
}

/// The engine's clock is held while a turn waits (a limit, an outage, the user's answer): the
/// time up to the wait counts, the wait counts for no part, and what follows counts from when the
/// turn goes on.
#[test]
fn a_held_clock_counts_nothing_while_the_turn_waits() {
    let mut clock = Clock::live(0);
    let mut t = Times::default();
    let mut add = |p: Part, ms: u64| t.add(p, ms);
    clock.step(
        &root(0, Kind::Tool, r#"Read {"file_path":"a"}"#, 1_000),
        &mut add,
    );
    clock.step(&root(1, Kind::Echo, "ok", 1_500), &mut add);
    clock.hold(1_800, &mut add);
    // A reply shown before the wait is logged while it lasts: nothing counts.
    clock.step(&root(2, Kind::Agent, "partial", 2_000), &mut add);
    clock.resume(3_600_000);
    clock.step(&root(3, Kind::Agent, "done", 3_603_000), &mut add);
    assert_eq!(t, Times([0, 0, 500, 0, 1_000 + 300 + 3_000]));
}
