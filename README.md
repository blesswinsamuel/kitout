# loadout

Set up a machine the same way every time, from one git repo: dotfiles,
packages, and AI coding agents. A desktop app and a CLI that edit and apply
the same `loadout.yaml`. No telemetry.

> **Status: early.** Files (symlinks, copies, templates, secrets, conflict
> handling), packages (Homebrew formulae, casks and taps; Mac App Store;
> mise tools) and macOS settings (dock, dock defaults, default apps) work
> today. AI agent configs (Claude Code, Codex, OpenCode, Pi; models from
> models.dev), git sync and remote machines are designed but not built yet.
> See [docs/design.md](docs/design.md).

## How it works

- Your repo holds `loadout.yaml`: **hosts** (machines) made of **profiles**
  (layers like `base`, `darwin`, `work`), each listing files, packages and
  macOS settings to manage.
- `loadout plan` shows exactly what would change, with diffs.
- `loadout apply` makes it so. Files that changed on disk, or already
  existed before loadout managed them, are **conflicts**: loadout shows the
  diff and asks you to **overwrite** (the old file is backed up), **adopt**
  (copy it into the repo), or **skip**. It never overwrites silently.
- Packages are declared, not bundled: `packages.brew` lists taps, formulae,
  casks and Mac App Store ids, and `packages.mise` lists tools. loadout
  compares them with `brew list` / `mas list` / `mise ls` and installs the
  difference. The mise config is generated; there is no `Brewfile`. Set
  `packages.prune: true` to also remove packages you no longer list.
- `macos.dock` sets the dock entries, spacers and dock preferences;
  `macos.defaultApps` sets default apps per UTI or URL scheme. Both are
  compared with `dockutil`, `defaults` and `utiluti`; on Linux they are
  reported as blocked.
- Secrets stay out of the repo. Templates call
  `{{ secret("op://vault/item/field") }}`; refs can point at 1Password,
  the OS keychain (`keychain://service/account`), or an env file
  (`dotenv://~/.secrets.env#NAME`).

```yaml
version: 1

hosts:
  laptop:      { profiles: [base, darwin, personal] }
  work-laptop: { profiles: [base, darwin, work], vars: { email: me@work.example } }

profiles:
  base:
    vars: { name: Ada Lovelace, email: ada@example.com }
    files:
      ~/.zshrc: files/zsh/zshrc                 # symlink (default): edits are live
      ~/.config/nvim: files/nvim                # directories too
      ~/.config/git/config:
        source: files/git/config.tmpl           # rendered with vars + secrets
        mode: template
  darwin:
    files:
      ~/.zprofile: { source: files/zsh/zprofile-darwin, mode: copy }
    packages:
      brew:
        formulae: [jq, ripgrep, dockutil, utiluti]
        casks: [1password, visual-studio-code]
        mas: [497799835]
      mise: { bun: latest, node: "22" }
    macos:
      dock:
        settings: { autohide: true, tilesize: 48 }
        entries:
          - path: /Applications/Safari.app
          - { type: spacer }
          - path: /Applications/Visual Studio Code.app
      defaultApps:
        "uti:public.html": /Applications/Visual Studio Code.app
  personal: {}
  work:
    files:
      ~/.config/git/work.inc: files/git/work.inc
```

Templates use [Jinja syntax](https://docs.rs/minijinja) and see your vars
plus `host`, `os` (`darwin`/`linux`), `arch` and `home`.

Apply runs files first, then packages, then macOS — so a tool installed by
`packages` exists before a template or dock entry refers to it, and the Dock
restarts once, last. Homebrew, `mas`, `dockutil` and `utiluti` are only
required for the sections that use them; a missing one shows up as a blocked
item, not a failed apply.

## Install

Download the app (`.dmg`, AppImage, `.deb`) or the CLI (`.tar.gz`) from
[Releases](https://github.com/blesswinsamuel/loadout/releases).

The macOS app is not notarized yet. After moving it to Applications, run
`xattr -dr com.apple.quarantine /Applications/Loadout.app` once.

## Web UI

The app can serve its UI to a browser, so it is usable over a proxy or SSH
tunnel. Turn it on in Settings → Web UI, choose a port (1421 by default) and
optionally a password.

The server runs while the app is open and listens on `127.0.0.1` only. Every
API call needs a custom header that a page on another origin cannot send
without a CORS preflight, which the server never answers. With a password
set, browsers sign in once and keep a session for as long as the server runs;
without one, anything that can reach the port sees the UI.

In development, Vite proxies `/api` to the app's server, so the dev server
URL works in a browser too — `bun tauri dev`, then open
`http://localhost:1420`.

## CLI

```sh
loadout use ~/my-machines laptop   # point this machine at a repo and host
loadout plan                       # what would change (--diff for all diffs)
loadout apply                      # asks about each conflict, then confirms
loadout apply --package brew       # only Homebrew packages (brew, mas or mise)
loadout status                     # only what differs; exit code 2 if anything does
loadout hosts                      # hosts in the repo
loadout agents                     # harnesses, skills and pinned upstream skills
loadout skills check               # check loadout.lock pins upstream (exit 2 if updates exist)
loadout skills update [name...]    # copy pinned skills from upstream and move pins
```

Try the example without touching your real home directory:

```sh
export HOME=$(mktemp -d) XDG_CONFIG_HOME= XDG_STATE_HOME=
loadout --repo examples/basic --host laptop plan
```

## Development

Requirements: Rust (stable), [bun](https://bun.sh).

```sh
(cd app && bun install && bun run build)   # the app crate embeds app/dist
cargo test --workspace
cargo run -p loadout-cli -- --help
(cd app && bun tauri dev)                   # desktop app with hot reload
```

Layout: `crates/core` (engine), `crates/cli` (`loadout` binary),
`crates/web` (the UI over HTTP, for a browser), `app/` (SolidJS + Tailwind
frontend) and `app/src-tauri` (desktop shell).
See [AGENTS.md](AGENTS.md) for conventions.

## License

MIT
