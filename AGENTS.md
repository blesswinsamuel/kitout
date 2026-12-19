# AGENTS.md

Guidance for AI coding agents and human contributors.

## Project

`loadout` sets up machines from one git repo: dotfiles, packages and AI
agent configs. Rust workspace + Tauri 2 desktop app. Design and roadmap:
[docs/design.md](docs/design.md). Read it before larger changes.

Greenfield: no backward-compatibility shims, legacy aliases or deprecated
flags. Prefer clean breaking changes.

## Commands

```sh
(cd app && bun install && bun run build)        # needed before building app/src-tauri
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd app && bun tauri dev)
```

CI runs fmt, clippy (`-D warnings`), tests and the frontend build on macOS
and Linux. Keep them green.

## Layout

```
crates/core/       engine: config, resolve (profiles), template, secrets, files, state, machine, paths
crates/cli/        `loadout` binary (clap); thin layer over core
crates/web/        the same UI over HTTP, for a browser; embeds app/dist
app/               SolidJS + Tailwind v4 frontend (bun, vite)
app/src-tauri/     Tauri shell; commands call core and run off the main thread
examples/basic/    example repo; also used for manual testing
```

## Rules

- **All logic lives in `loadout-core`.** The CLI and the app only parse
  input and render output. Both must offer the same operations.
- **Never write without a plan.** Every change goes through plan → apply.
  Apply recomputes the plan; conflicts need an explicit resolution.
- **Never overwrite silently.** Anything on disk that loadout did not leave
  there is a conflict. Overwrites back up to
  `$XDG_STATE_HOME/loadout/backups/<timestamp>/`.
- **The repo is the source of truth.** No app-side database. UI edits must
  write back to `loadout.yaml`.
- **No secrets on disk or in git** beyond what a template renders (written
  with mode 0600). Resolve refs at run time only.
- **Hermetic tests.** Unit tests use temp dirs for home, repo and state;
  never touch the real `$HOME`. Pass paths via `Context` / `FilesContext`.
- **No telemetry.** loadout makes no network calls the user did not ask for.
- Errors: `anyhow` with context naming the module and the path
  (`"files: read {path}"`). No panics on user input.
- UI: keep the native-app feel (sidebar, compact density, system font,
  light/dark from the OS). Primitives live in `app/src/components/ui`.
- Commits: conventional (`feat(core): ...`, `fix(app): ...`, `docs: ...`).
