# loadout

Set up a machine the same way every time, from one git repo: dotfiles,
packages, and AI coding agents. A desktop app and a CLI that edit and apply
the same `loadout.yaml`. No telemetry.

> **Status: early.** The files layer works today (symlinks, copies,
> templates, secrets, conflict handling). Packages (mise), AI agent configs
> (Claude Code, Codex, OpenCode, Pi; models from models.dev), git sync and
> remote machines are designed but not built yet. See
> [docs/design.md](docs/design.md).

## How it works

- Your repo holds `loadout.yaml`: **hosts** (machines) made of **profiles**
  (layers like `base`, `darwin`, `work`), each listing files to manage.
- `loadout plan` shows exactly what would change, with diffs.
- `loadout apply` makes it so. Files that changed on disk, or already
  existed before loadout managed them, are **conflicts**: loadout shows the
  diff and asks you to **overwrite** (the old file is backed up), **adopt**
  (copy it into the repo), or **skip**. It never overwrites silently.
- Secrets stay out of the repo. Templates call
  `{{ secret("op://vault/item/field") }}`; refs can point at 1Password,
  the OS keychain (`keychain://service/account`), environment variables
  (`env://NAME`), an env file (`dotenv://~/.secrets.env#NAME`), or an
  age-encrypted file in the repo (`age://secrets.age#vault.item`).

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
  personal: {}
  work:
    files:
      ~/.config/git/work.inc: files/git/work.inc
```

Templates use [Jinja syntax](https://docs.rs/minijinja) and see your vars
plus `host`, `os` (`darwin`/`linux`), `arch` and `home`.

## Install

Download the app (`.dmg`, AppImage, `.deb`) or the CLI (`.tar.gz`) from
[Releases](https://github.com/blesswinsamuel/loadout/releases).

The macOS app is not notarized yet. After moving it to Applications, run
`xattr -dr com.apple.quarantine /Applications/Loadout.app` once.

## CLI

```sh
loadout use ~/my-machines laptop   # point this machine at a repo and host
loadout plan                       # what would change (--diff for all diffs)
loadout apply                      # asks about each conflict, then confirms
loadout status                     # only what differs; exit code 2 if anything does
loadout hosts                      # hosts in the repo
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
`app/` (SolidJS + Tailwind frontend) and `app/src-tauri` (desktop shell).
See [AGENTS.md](AGENTS.md) for conventions.

## License

MIT
