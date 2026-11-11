//! The programs and the words that tell a command's run apart, one list each, words separated by
//! spaces: the one place to add a program or a word (`command`'s tests say what each kind of line
//! counts as).

/// Programs that build, test, check or format, whatever follows them: build tools and
/// compilers, test runners, linters, checkers and formatters (`python -m` modules too).
pub(super) const BUILDERS: &str = "\
    make gmake nmake cmake ctest ninja meson scons bazel bazelisk buck buck2 gradle gradlew mvn \
    mvnw ant sbt msbuild xcodebuild rustc gcc g++ cc c++ clang clang++ cl javac kotlinc scalac \
    swiftc ghc tsc esbuild webpack rollup tsup wasm-pack maturin \
    pytest py.test tox nox jest vitest mocha ava karma jasmine playwright cypress rspec phpunit \
    pest cargo-nextest behave unittest doctest coverage \
    eslint prettier biome oxlint stylelint tslint ruff black isort flake8 pylint mypy pyright \
    rubocop phpstan psalm php-cs-fixer golangci-lint staticcheck gofmt goimports rustfmt \
    clippy-driver clang-format clang-tidy cppcheck shellcheck shfmt hadolint ktlint detekt \
    swiftlint swiftformat swift-format markdownlint yamllint actionlint taplo dprint typos \
    compileall py_compile svelte-check vue-tsc";

/// Programs whose first word says what they do: the program, the words that build, test, check
/// or format, and the words that read.
pub(super) const SUBCOMMANDS: &[(&str, &str, &str)] = &[
    (
        "cargo",
        "build b test t check c clippy fmt bench doc nextest miri llvm-cov tarpaulin rustc \
         rustdoc fix insta hack udeps deny audit xtask make",
        "tree metadata search pkgid locate-project read-manifest",
    ),
    (
        "go",
        "build test vet install generate fmt",
        "list doc env version",
    ),
    (
        "dotnet",
        "build test publish pack format msbuild vstest",
        "list",
    ),
    ("swift", "build test", ""),
    (
        "deno",
        "test check lint fmt compile bench coverage",
        "info doc",
    ),
    ("zig", "build test build-exe build-lib fmt", ""),
    ("flutter", "test build analyze format", ""),
    ("dart", "test analyze format compile", ""),
    ("mix", "compile test format credo dialyzer", ""),
    ("rebar3", "compile eunit ct dialyzer xref", ""),
    ("stack", "build test bench", ""),
    ("cabal", "build test bench", ""),
    ("lake", "build test", ""),
    (
        "git",
        "",
        "status diff log show blame grep ls-files ls-tree rev-parse describe shortlog reflog \
         branch tag remote cat-file rev-list show-ref merge-base name-rev config",
    ),
    ("hg", "", "status diff log show annotate grep"),
    ("jj", "", "status st diff log show"),
];

/// Package managers and task runners: a script or a task they run builds when its name says so
/// (`WORDS`); their own commands (`NOT_SCRIPTS`) are other commands.
pub(super) const RUNNERS: &str = "npm pnpm yarn bun just task mise rake composer nx turbo lerna \
    poetry uv pdm hatch rye pipenv invoke nps bundle";

/// A runner's own commands, which run no script: installing, adding, publishing and the like.
pub(super) const NOT_SCRIPTS: &str = "install i add remove rm uninstall update up upgrade ci init \
    create new outdated ls list info view why publish login link lock sync audit config cache pip \
    venv python shell env";

/// The words a script, a task or a file name has when it builds, tests, checks or formats.
pub(super) const WORDS: &str = "build rebuild test tests testing spec specs check checks typecheck \
    types lint linter format fmt compile e2e bench benchmark verify validate coverage tsc jest \
    vitest pytest clippy eslint prettier";

/// Programs that read: list, search, show files, compare them, say where things are (PowerShell's
/// names and their aliases too).
pub(super) const READERS: &str = "\
    ls ll la dir vdir tree exa eza lsd find fd fdfind locate rg grep egrep fgrep zgrep ag ack \
    ugrep findstr cat bat batcat head tail less more wc file stat du pwd which where whereis type \
    readlink realpath basename dirname nl od xxd hexdump strings cmp diff jq yq sha256sum sha1sum \
    md5sum cksum get-childitem gci get-content gc select-string sls get-item gi get-itemproperty \
    gp resolve-path rvpa test-path get-location gl get-filehash measure-object measure sed awk \
    gawk";

/// The first words that say a program the lists do not know builds, tests, checks or formats
/// (`next build`, `ng test`, `artisan test`, `docker build`): the word itself, never a part of
/// it (`curl https://x/test` reads no test).
pub(super) const ASKS_BUILD: &str = "build test tests check lint typecheck fmt format compile e2e";

/// Programs that do something else whatever follows them (moving files, fetching, stopping):
/// never a build, even with `build` after them (`mkdir build`, `rm -rf build`).
pub(super) const OTHERS: &str = "rm rmdir mkdir cp mv touch chmod chown ln rsync scp tar zip unzip \
    gzip gunzip curl wget kill pkill taskkill remove-item ri new-item ni copy-item cpi move-item mi \
    set-content sc add-content ac out-file open start explorer code";

/// git's commands that read as they list, and change something given a name (`git_lists`).
pub(super) const GIT_LISTS: &str = "branch tag remote config";

/// Programs that read only without `-i` (in place, they write).
pub(super) const READ_UNLESS_IN_PLACE: &str = "sed awk gawk";

/// What says nothing of a line: moving about, setting a variable, printing, filtering a pipe, a
/// shell's own words.
pub(super) const NEUTRAL: &str = "\
    cd pushd popd chdir set-location sl export set setlocal endlocal unset source . alias echo \
    printf write-host write-output write-error true false : test [ [[ sort uniq cut tr tee column \
    where-object select-object sort-object group-object format-table ft format-list fl out-string \
    out-null out-host foreach-object select ? % clear cls exit wait for done fi esac local read";

/// Shell words that open a command: what follows is the command.
pub(super) const OPENERS: &str = "do then else elif if while until !";

/// Programs that run the command after their own options.
pub(super) const WRAPPERS: &str = "sudo doas time env nice nohup timeout stdbuf xargs watch npx \
    bunx pnpx uvx exec command builtin call valgrind hyperfine";

/// Shells that run a line given after `-c`, or a script.
pub(super) const SHELLS: &str = "bash sh zsh dash ksh fish busybox";

/// Interpreters that run a module (`-m`) or a script.
pub(super) const INTERPRETERS: &str = "python python3 py pypy pypy3 node ruby php perl tsx ts-node";

/// The extensions a script's file has; its program's name is the file's stem.
pub(super) const SCRIPT_EXTS: &str = "sh bash zsh ps1 bat cmd py js mjs cjs ts rb pl php";

/// Whether `list` (words separated by spaces) holds `word`.
pub(super) fn has(list: &str, word: &str) -> bool {
    !word.is_empty() && list.split_ascii_whitespace().any(|w| w == word)
}
