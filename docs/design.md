# kitout design

Status: milestone 1 in progress. Implemented: config schema with hosts and
profiles, templates, secret refs (env, dotenv, keychain, 1Password), the
files layer (link/copy/template, plan/apply/state, conflicts with
overwrite/adopt/skip), the CLI, and the desktop app shell.

## Goal

The main use case: **set up a new machine** from nothing to a working
setup, in one guided flow, safely re-runnable. Keeping existing machines in
sync is the second.

Set up a machine the same way every time, from one repo: dotfiles,
packages, and AI coding agents (providers, models, MCP, rules, skills,
commands). An open-source desktop app and a CLI, both editing the same
config in your repo. No telemetry; your own keys.

## Principles

1. **The repo is the source of truth.** `kitout.yaml` lives in your
   dotfiles repo. The app and the CLI are editors and appliers of that file;
   they keep no database of their own. UI edits write back to the YAML
   (comments kept) and show up in `git diff`.
2. **Compile, don't switch.** `plan` shows a diff of every file and package
   change; `apply` makes it. No change happens without a plan.
3. **Edit native files by default.** Harnesses and programs read their own
   files. No wrapper, no daemon on the default path.
4. **Own only what you wrote.** In shared files (`~/.claude.json`,
   `~/.codex/config.toml`, `opencode.json`, mise config), kitout edits only
   the keys it manages, keeps comments and order, and records those keys in
   a state file so that it can remove them later.
5. **Symlink when content passes through unchanged**, so edits are live
   without re-applying. Render and write when content is transformed.
6. **Reproducible.** A lock file pins everything that can drift: the
   models.dev snapshot, skill sources from git, package versions (via
   `mise.lock`). Same repo + same lock + same host id → same result.
7. **Delegate, don't reimplement.** mise installs packages, `op`/`bw`/the OS
   keychain hold secrets, git syncs the repo. kitout drives them.
8. **Proxy is optional.** Cost tracking and request logs come from an opt-in
   local proxy. Pass-through only, never translating API formats.

## Layers

All layers share one engine: profiles, secret refs, templates,
plan/apply, state, lock.

| Layer    | What it manages                                        | v1 backend           |
| -------- | ------------------------------------------------------ | -------------------- |
| files    | Dotfiles: symlink, copy, template, merge-into-file     | built in             |
| packages | CLI tools and runtimes, pinned; GUI apps               | mise, Homebrew, Mac App Store |
| agents   | Harness configs: providers, models, MCP, rules, skills, commands | built-in adapters |
| system   | macOS dock, dock defaults, default apps                | built in (macOS)     |

The agents layer is the "smart" one: it knows each harness's format. It
also uses the packages layer: harness binaries (Claude Code, Codex,
OpenCode, Pi) are installed and pinned through mise, because adapters
depend on config formats that change between versions.

### Packages

mise first: it is cross-platform and pins versions with a lock file. Its
backends (aqua, GitHub releases, npm, cargo, go, pipx) cover most CLI tools.
kitout writes the merged `~/.config/mise/config.toml` (respecting
`XDG_CONFIG_HOME`) from `packages.mise` and runs `mise install`.

Homebrew (`packages.brew`) and the Mac App Store (`packages.brew.mas`) cover
what mise cannot: formulae, casks and App Store apps. Both are declared, not
bundled — kitout runs `brew list` / `mas list` and compares, so there is no
`Brewfile` to generate or keep in sync. `packages.prune: true` removes
installed packages that the profiles do not list; the default is to leave
them alone. Prune only touches what the user asked for: formulae are taken
from `brew list --installed-on-request`, intersected with `brew leaves`, so
dependencies another formula needs are never removed. Tools kitout runs
itself (`mise`, `mas`, `dockutil`, `utiluti`, `op`, `git`) are never pruned.
Mise tools are matched by name, so a tool the config renames (say
`github:can1357/oh-my-pi` to `oh-my-pi`) plans as a remove and a create; apply
runs mise prunes before installs so the rename leaves the tool in place.
Nix stays outside kitout's file and package plan: packages come from the
repo's flake and are applied with nix-darwin or NixOS, never declared here.
The Nix page reports that state — version and flavor, the system generation
and its closure size, the user profile's generations and packages, the
flake's locked inputs — and runs nix's own housekeeping: `nix store gc` and
`nix-env --delete-generations old`. It can also refresh the flake's lock file
with `nix flake update --flake <repo>` and switch to the system the
flake builds, following the same plan → apply rule as everything else: it
builds the flake's system without touching the running one, diffs the new
closure against the current one with `nix store diff-closures`, and shows
the package changes, warnings and size/generation delta first. The switch
itself (`sudo darwin-rebuild switch --flake <repo>#<host>` or `sudo
nixos-rebuild switch --flake <repo>#<host>`) only runs while the repo is unchanged since
the preview; the flake output name defaults to the kitout host and can be
overridden with `nix.host` on the host in `kitout.yaml`.

Each backend also owns its own housekeeping and updates, run on demand rather
than planned: `brew update`, `brew upgrade`, `brew doctor`,
`brew cleanup --prune=all`, `mise upgrade`, `mise prune`,
`mise cache clear` and `mas upgrade`.
`brew doctor` exits non-zero when it has findings; that is its report, not a
failure.

### System (macOS)

`macos.dock` declares the dock entries (paths and spacers, with dockutil
options) plus `com.apple.dock` defaults by key; `macos.defaultApps` maps
`uti:` and `scheme:` keys to app paths. All of it is compared against the
live system (`dockutil --list`, `defaults read`, `utiluti type|url`), so the
repo describes the target state and drift is anything that differs. The dock's
two declared sections (apps and others) are replaced as one ordered value,
leaving macOS's `recent-apps` history — which the config cannot express —
neither compared nor cleared; dock settings and default apps compare per key. On other platforms the section is reported as blocked, not applied.

Every command these layers run goes through one `Executor` trait, so tests
replay canned output instead of touching the machine.

### Agents

`profiles.*.agents` covers skills and provider configuration, editable in the
app's AI agents page (which writes back to `kitout.yaml`).

**Harnesses.** A built-in registry knows the skills directory and provider
config of the common harnesses (Claude Code, Codex, OpenCode, Pi, Hermes,
OpenClaw, Antigravity, Gemini CLI, Cursor, VS Code/Copilot, Zed, Cline, Qwen
Code, Windsurf), and any other harness can be added with an explicit
`skillsDir`. With `agents.skills`, each selected skill directory in the repo
is symlinked into every enabled harness's directory. Entries already in a
harness directory that kitout did not create are shown as unmanaged and
left alone; an entry where the repo wants a skill is a conflict.

**Providers.** `agents.providers` defines named endpoints (`api`, `baseUrl`,
optional `name` and `apiKey`), merged by id across the host's profiles. A
harness configures one or more of them under `harnesses.<id>.providers`,
each entry with an optional default `model` (used when that provider is the
harness's default) and optional harness-specific model settings: `slots`
maps fixed model slots to model ids, `agents` maps per-agent model overrides,
and `fallbacks` lists ordered fallback models after the default model. The
harness registry defines which of these each harness supports. Claude Code
defines four slots written as env vars in `~/.claude/settings.json`: `opus`
(`ANTHROPIC_DEFAULT_OPUS_MODEL`), `sonnet` (`ANTHROPIC_DEFAULT_SONNET_MODEL`),
`haiku` (`ANTHROPIC_DEFAULT_HAIKU_MODEL`) and `subagent`
(`CLAUDE_CODE_SUBAGENT_MODEL`). OpenCode defines a `small` slot
(`small_model`) and per-agent models (`agents.<name>.model`). OpenClaw
defines per-agent models (`agents.entries.<name>.model`) and `fallbacks`
(`agents.defaults.model.fallbacks`, only on the default provider; its
provider catalog lists every referenced model). Other settings are rejected.
The harness marks the active provider with
`harnesses.<id>.default` (a sole configured provider is the default
without it; with several and no default, only the endpoints and profiles are
written and nothing is selected at the top level). Multi-provider harnesses
are Codex (one `profiles.<id>` per provider), OpenCode, Pi and OpenClaw;
Claude Code and Hermes support a single provider and validation rejects
more than one. The pickers are backed by the models.dev catalog
(`kitout models` on the
CLI): adding a models.dev provider fills its API, base URL and default
`dotenv://~/.env#NAME` key reference, and the model field lists that provider's models
(typing a custom model or endpoint still works). The repo stays the source of
truth; the catalog only feeds the pickers. The agents page also reads each
harness's config files on disk and lists the providers and models already
configured there, marked managed, conflict or unmanaged from the state
file. Adapters write the harness's own
config:

| Harness     | File                               | Format |
| ----------- | ---------------------------------- | ------ |
| claude-code | `~/.claude/settings.json`          | JSONC  |
| codex       | `~/.codex/config.toml`             | TOML   |
| opencode    | `~/.config/opencode/opencode.json(c)` | JSONC |
| pi          | `~/.pi/agent/models.json` (+ `settings.json` for the default model) | JSONC |
| hermes      | `~/.hermes/config.yaml`            | YAML   |
| openclaw    | `~/.openclaw/openclaw.json`        | JSONC  |

These files are shared with the user, so they are merged by key, not written
whole: kitout parses the file, edits only its own keys (keeping comments,
ordering and unrelated keys), and records a hash per managed key path in the
state file — never the values. A key already set on disk that kitout does not
manage is a conflict, as is a managed key the user edited after apply;
overwrite backs up the file and re-merges. Removing a harness's provider or
key prunes the managed keys; a file kitout created is deleted once nothing
kitout-managed remains there.

`apiKey` must be a secret ref (`dotenv://`, `keychain://`,
`op://`) — literal keys are rejected at validation. Values resolve at plan
time only; a file that receives a resolved key is written with mode 0600 and
its diff is hidden. State keeps canonical value hashes, so a missing or
rotated secret still compares correctly without storing it.

## New machine

A fresh machine has none of the things kitout normally relies on: no git
(macOS without Command Line Tools), no repo, no `op`, no SSH key. Setup is
an ordered flow; every step is idempotent, so the flow can be re-run after
any failure and continues where it stopped.

1. **Install kitout.** Signed `.dmg` / AppImage for the app, or a one-line
   install script for the CLI.
2. **Prerequisites.** Check and offer to install: Xcode Command Line Tools
   (git), mise.
3. **Get the repo.** Assume it is private. The wizard asks how to
   authenticate, because the repo (and so the config) is not available yet:
   - GitHub device-flow login (token kept in the OS keychain), or
   - an SSH key from 1Password / Bitwarden (sign in to the secret CLI
     first; kitout installs it with mise if needed), or
   - generate a new SSH key and show the public key to add to the forge.
   Public repos clone over HTTPS with no auth.
4. **Pick the host.** Choose an existing host from the repo or create a new
   one (written back to the repo). Stored in machine.yaml.
5. **Packages first.** mise installs tools, including the secret CLIs the
   profile needs (`op`, `bw`).
6. **Unlock secrets.** Sign in to 1Password / Bitwarden, or enter keychain
   values in the app. Items whose secrets cannot resolve are marked
   *blocked*, not failed; everything else continues.
7. **Files, then agents.** Pre-existing files (the default `.zshrc`, a
   harness's first-run config) are conflicts: shown as diffs, backed up if
   overwritten.
8. **Steps.** User-defined commands for what kitout does not manage
   (install Nix, `darwin-rebuild switch`, `brew bundle`). Each has a check
   command (`unless:`) so it runs only when needed, and a place in the order
   (`after: packages`).
9. **Summary.** What was applied, what is blocked and why, what to do next.

The desktop app shows this as a first-run wizard; the CLI runs the same
flow as `kitout init --from <repo>`.

## Conflicts

A **conflict** is a target whose on-disk content differs from what kitout
last applied (or that kitout has never managed but already exists) *and*
differs from what kitout now wants to write. kitout never overwrites a
conflict silently.

- `plan` marks conflicts and shows a three-way view: last applied, on disk,
  desired.
- Per file, choose: **overwrite** (on-disk copy backed up), **adopt** (pull
  the on-disk change into the repo), **skip** for now. For structured files,
  only the conflicting keys are shown.
- CLI: `apply` stops on conflicts and asks interactively; non-interactive
  runs skip conflicted files and report them unless `--overwrite` is given.

## Concepts

| Concept    | What it is                                                     |
| ---------- | -------------------------------------------------------------- |
| host       | Logical id from machine.yaml (not the OS hostname)             |
| profile    | A layer merged in order, e.g. commons → darwin → work → host   |
| file       | Target path ← source path, with mode (link/copy/template/merge)|
| package    | `tool@version` for a backend                                   |
| provider   | Endpoint + key + wire formats; from models.dev plus overrides  |
| model      | Limits, cost, capabilities; models.dev ∩ provider `/models` ∩ overrides |
| role       | A model slot: `main`, `fast`, `subagent`...                    |
| harness    | An adapter that writes one agent's files                       |
| mcp        | MCP server definitions                                         |
| rules      | Standing instructions, from `rules/*.md`                       |
| skills     | `SKILL.md` directories, local or pinned from git               |
| commands   | Slash commands / prompt templates, from `commands/*.md`        |
| secret ref | A pointer to a secret, resolved at apply time                  |

### Rules (not "prompts" or "instructions")

What others do:

- **AGENTS.md** (Codex, OpenCode, Pi, Cursor, ...): one file, plus nested
  files per directory in projects.
- **Claude Code**: `CLAUDE.md` with `@imports`, plus `.claude/rules/*.md`.
- **Cursor**: `.cursor/rules/*.mdc` with `globs` / `alwaysApply`.
- **ruler**: concatenates `.ruler/*.md` into each agent's file.
- **rulesync**: one file per rule, frontmatter picks target tools.
- **CC Switch "prompts"**: named presets, one active at a time.

Decision: a `rules/` directory, concatenated in name order into one file
per harness. Optional frontmatter filters by `harnesses` and `profiles`.
Multiple files exist for profile layering (work rules on work machines),
not for path globs, which do not port. When the result is one unfiltered
file, it is symlinked. v1 manages global scope only; project AGENTS.md
stays in projects.

## Secrets

Config holds refs only. A ref's scheme picks the backend:

| Ref                              | Backend                                  |
| -------------------------------- | ---------------------------------------- |
| `keychain://service/account`     | macOS Keychain, Linux Secret Service     |
| `op://vault/item/field`          | 1Password (`op` CLI or SDK)              |
| `bw://item/field`                | Bitwarden (`bw` / `bws`)                 |
| `dotenv://path#NAME`             | an env file outside the repo             |

- A path is `~/…`, absolute, or relative to the repo.
- Default backend per profile, so `secret: anthropic` resolves against the
  profile's backend (e.g. work → 1Password, personal → keychain).
- The desktop app can write secrets into the keychain, so a new machine
  needs no extra tool.
- Resolved values stay in memory for one apply. An optional cache in the
  OS keychain avoids repeated 1Password / Bitwarden unlocks.
- Where a harness can fetch keys itself (Claude Code `apiKeyHelper`, Codex
  `env_key`, OpenCode `{env:...}`), kitout wires that up instead of writing
  the key. Otherwise it writes the key with mode 0600 and `plan` warns.

## Repo layout

```text
my-machines/
  kitout.yaml          # hosts, profiles, files, packages, agents
  kitout.lock          # pinned: models.dev snapshot hash, skill commits, ...
  mise.lock             # managed by mise
  files/                # dotfile sources (zsh/, git/, nvim/, ...)
  agents/
    rules/*.md
    skills/<name>/SKILL.md
    commands/*.md
```

Machine-local state never goes in the repo:

- `$XDG_CONFIG_HOME/kitout/machine.yaml`: `repo` (path) and `host`.
- `$XDG_STATE_HOME/kitout/state.json`: what was last applied (link targets
  and content hashes), used to tell safe updates from conflicts.
- `$XDG_STATE_HOME/kitout/backups/<timestamp>/`: files moved aside by
  *overwrite*.

## Config sketch

Implemented today: `version`, `hosts` (and `hosts.*.nix.host`), `profiles.*.vars`,
`profiles.*.files`, `profiles.*.packages` (brew and mise),
`profiles.*.macos` (dock, default apps) and `profiles.*.agents` (harnesses,
skills, providers and MCP servers). `models` and `telemetry` are still the
target shape. See [examples/basic](../examples/basic/kitout.yaml).

```yaml
version: 1
hosts:
  laptop:      { profiles: [commons, darwin, personal] }
  work-laptop: { profiles: [commons, darwin, work], vars: { email: me@work.example } }

profiles:
  commons:
    files:
      ~/.zshrc: files/zsh/zshrc
      ~/.config/git/config: { source: files/git/config.tmpl, mode: template }
    packages:
      brew:
        formulae: [git, jq, ripgrep]
        casks: [1password, visual-studio-code]
        mas: [497799835]
      mise: { go: 1.27, node: lts, ripgrep: latest, "npm:@anthropic-ai/claude-code": 2.4.1 }
    macos:
      dock:
        settings: { autohide: true, tilesize: 48 }
        entries:
          - path: /Applications/Safari.app
          - { type: spacer }
          - { path: /Applications/Visual Studio Code.app, section: apps, options: { view: fan } }
      defaultApps:
        "uti:public.html": /Applications/Visual Studio Code.app
        "scheme:https": /Applications/Safari.app
    agents:
      providers:
        anthropic:
          api: anthropic                       # anthropic | openai | openai-responses | google
          baseUrl: https://api.anthropic.com
          apiKey: keychain://kitout/anthropic # a secret ref, never a literal key
        openrouter:
          name: OpenRouter
          api: openai
          baseUrl: https://openrouter.ai/api/v1
          apiKey: op://Personal/openrouter/key
      harnesses:
        claude-code:
          providers:
            anthropic:
              model: claude-opus-5-5
              slots: { sonnet: claude-sonnet-5-5, haiku: claude-haiku-5-5 }
          default: anthropic
        codex: { skillsDir: ~/.codex/skills }   # overrides the built-in default
        opencode:
          providers:
            openrouter:
              model: anthropic/claude-sonnet-5-5
              slots: { small: anthropic/claude-haiku-5-5 }
              agents: { plan: anthropic/claude-opus-5-5 }
            anthropic: { model: claude-opus-5-5 }
          default: openrouter
        openclaw:
          providers:
            anthropic:
              model: claude-opus-5-5
              fallbacks: [claude-sonnet-5-5]
              agents: { main: claude-haiku-5-5 }
          default: anthropic
        pi: {}
        custom: { skillsDir: ~/.custom/skills } # unknown harnesses need a directory
      skills:
        source: agents/skills                  # repo-relative; the default
        include: [grilling]                    # empty = every skill
        exclude: [rex]
      models: { main: anthropic/claude-opus-5-5, fast: anthropic/claude-haiku-5-5 }
      mcp:
        github: { command: github-mcp-server, args: [stdio], env: { GITHUB_TOKEN: op://Personal/github/token } }
      telemetry: off
  work:
    secrets: { default: op }
    agents:
      providers:
        openrouter: { name: OpenRouter, api: openai, baseUrl: https://openrouter.ai/api/v1, apiKey: op://Work/openrouter/key }
      harnesses:
        claude-code:
          providers:
            openrouter: {}
          default: openrouter
```

## Backends, drift and updates

Every layer is made of backends with the same small interface:

| Operation  | Meaning                                                   |
| ---------- | --------------------------------------------------------- |
| `status`   | Drift: what is on disk / installed vs. what the repo says |
| `plan`     | What `apply` would change                                 |
| `apply`    | Make it so                                                |
| `outdated` | Newer versions available than what is pinned              |
| `update`   | Bump the pin (lock file) in the repo → commit → push      |

Updating changes the repo, not the machine. Other machines then see the bump
as *pending* and apply it when the user says so.

Some backends are **monitor-only**: kitout does not own the thing, but
reports on it and can bump its pin.

| Backend        | status                      | outdated / update                       | apply                    |
| -------------- | --------------------------- | --------------------------------------- | ------------------------ |
| files          | file drift                  | n/a                                     | yes                      |
| mise           | `mise ls` vs config         | `mise outdated` / bump config + lock    | `mise install`           |
| agents         | harness file drift          | harness versions, models.dev snapshot, git skills | yes            |
| brew           | `brew tap/list` vs config   | `brew outdated` / bump config           | `brew install` / `uninstall` |
| mas            | `mas list` vs config        | `mas outdated`                          | `mas install`            |
| macos          | `dockutil --list`, `defaults read`, `utiluti` | n/a                      | `dockutil`, `defaults write`, `utiluti` |
| nix | version, system generation, profile generations and packages, flake inputs | n/a | housekeeping: `nix store gc`, `nix-env --delete-generations old`; switch: build flake, preview closure diff, `darwin-rebuild` / `nixos-rebuild switch` |

Each backend surfaces what is outdated in its own page: the Packages page
shows newer versions for brew, mas and mise items, and upgrades a single item
through its backend's own command (`brew upgrade`, `mas upgrade`,
`mise upgrade`) or, for a mise pin that excludes the new version, bumps the
tool's version in `kitout.yaml` for the next apply. The Nix page refreshes
flake inputs. Lock bumps for the agents layer belong with that layer
(`kitout lock update`).

## Repo sync

The repo should always be current on every machine, without surprises.

| Step   | Default                                                              |
| ------ | -------------------------------------------------------------------- |
| fetch  | Automatic, every few minutes and on app focus.                       |
| pull   | Automatic, fast-forward only, only when the work tree is clean.      |
| commit | Automatic for changes kitout makes (UI edits, `adopt`, lock updates), one commit per action, only the paths kitout touched. Your own uncommitted edits are never included. |
| push   | Automatic after a kitout commit.                                    |
| apply  | Never automatic. New commits from upstream → notification: "3 changes from work-laptop", with the plan diff and an Apply button. |

Guards:

- Before any commit, scan the staged diff for secrets (key patterns,
  high-entropy strings). `adopt` is the main risk: harness files can hold
  plaintext keys, which must become secret refs before they reach git.
- Diverged history, merge conflicts, or a dirty tree in a file kitout wants
  to change → stop syncing and show it in the app. No auto-merge, no
  force-push.
- Per-machine setting: `sync: { fetch: auto, push: auto | ask | off }`.

Two kinds of difference, shown separately:

- **Pending**: the repo moved (upstream commits or local edits) but was not
  applied. Action: Apply.
- **Drift**: files on disk changed since the last apply (a harness, another
  tool, or a hand edit). Actions: Adopt into repo, or Overwrite.

## Remote machines (later)

Manage other machines (servers, a second laptop, cloud dev boxes) over SSH
from the app or CLI.

- **Same binary on the remote.** kitout installs its static Linux/macOS CLI
  on the remote (`~/.local/bin/kitout`) and runs it there. No agentless
  file pushing: plan and apply always run where the files live, with the
  same engine and the same conflict rules.
- **Transport.** `ssh host kitout rpc --stdio`: JSON messages over the SSH
  session. Uses the user's `~/.ssh/config`, agent and keys; no daemon, no
  open ports.
- **Repo.** The remote has its own clone and syncs through git like any
  machine. For machines that cannot reach the forge, the local app can push
  a bundle over the SSH session.
- **Secrets.** Either the remote's own backend, or forwarded: the local app
  resolves refs and passes values over the session for one run (like agent
  forwarding), so a headless server needs no 1Password login.
- **Machines screen.** Each machine with its host id, last apply, pending
  and drift counts; plan/apply for one or many.

## Desktop app

Built on the same core as the CLI. Looks and behaves like a native app:
overlay title bar with the traffic lights, sidebar navigation, system font,
light/dark following the OS, no text selection on chrome.

UI stack: React 19, TanStack Query, Tailwind CSS v4, `lucide-react` icons,
and official shadcn/ui (`base-mira` / `@base-ui/react`, Zinc + Teal theme)
components in `app/src/components/ui`, generated with the shadcn CLI and
not hand-edited. Shared core API types are exported to
`app/src/lib/generated/` via `ts-rs`, and the browser server (`kitout-web`)
uses `axum` with SSE streaming for live job output.

Screens:

- **Plan**: the pending diff per file, package and harness; apply button.
- **Status / drift**: what changed on disk since the last apply, with
  "adopt into repo" or "overwrite".
- **Models**: browse models.dev, filter by tool support / context / cost,
  assign roles.
- **Agents**: MCP, rules, skills, commands editors; per-harness preview of
  the files that would be written.
- **Files / packages**: what is managed, where it comes from, which profile.
- **Secrets**: every ref, whether it resolves, set keychain values.
- **Repo**: sync state, recent commits per machine, conflicts to resolve.
- **Machines**: remote machines over SSH (see above).
- **Usage** (with proxy): requests, tokens, cost per harness and model.

The app runs in the tray and can notify on drift. It never auto-applies.

## Stack

**Rust + Tauri 2**, React 19 + shadcn/ui frontend. (Decided.)

- Desktop is now a first-class target. Tauri 2 is stable, with tray,
  updater, signing and small binaries. Wails v3 (the Go option) is not
  clearly stable yet.
- One backend language for the core, the CLI and the app: a `kitout-core`
  crate, a `kitout` CLI binary, and the Tauri app calling the core
  directly.
- `toml_edit` keeps comments in TOML (Codex, mise); `keyring` covers
  macOS Keychain and Linux Secret Service.
- Git goes through the `git` CLI, not libgit2/gix, so the user's
  credentials, SSH agent and commit signing (e.g. 1Password SSH keys) work
  unchanged.

## Model data

1. models.dev `api.json`, cached in `$XDG_STATE_HOME/kitout/models-dev.json`;
   `kitout models refresh` and the Agents page's Update catalog button fetch
   a new snapshot. The snapshot hash will go in `kitout.lock`, so every
   machine renders the same model lists until you update it.
2. Provider `/models` with your key: keep only models your key can use.
3. Your overrides, last.

## Harness notes (verify each while writing the adapter)

| Harness     | Providers                         | MCP                     | Rules                        | Skills                 | Commands            |
| ----------- | --------------------------------- | ----------------------- | ---------------------------- | ---------------------- | ------------------- |
| claude-code | `settings.json` `env`, apiKeyHelper | `~/.claude.json`       | `~/.claude/CLAUDE.md`        | `~/.claude/skills`     | `~/.claude/commands`|
| codex       | `config.toml` `model_providers`, `profiles` | `config.toml` `mcp_servers` | `~/.codex/AGENTS.md`     | `~/.codex/skills`      | `~/.codex/prompts`  |
| opencode    | `opencode.json(c)` `provider`     | `opencode.json` `mcp`   | `~/.config/opencode/AGENTS.md` | `~/.config/opencode/skills` | `~/.config/opencode/commands` |
| pi          | `~/.pi/agent/models.json`, `settings.json` (`defaultProvider`) | none by design          | `~/.pi/agent/AGENTS.md`      | `~/.pi/agent/skills`   | `~/.pi/agent/prompts` |
| hermes      | `~/.hermes/config.yaml`           | `config.yaml`           | ?                            | `~/.hermes/skills`     | ?                   |
| openclaw    | `~/.openclaw/openclaw.json` `models.providers` | `openclaw.json` | ? | `~/.openclaw/skills` | ? |

MCP servers live once under `profiles.*.agents.mcp` and are merged into
every enabled harness that supports MCP (claude-code, codex, opencode,
hermes, openclaw). `kitout mcp search`, the AI agents UI and the web API
search the official registry (`registry.modelcontextprotocol.io`) only when
the user asks, and suggest a server entry for each result.

Known traps:

- `~/.claude.json` is rewritten by Claude Code constantly. Edit only
  `mcpServers`, re-read right before writing, write atomically.
- OpenCode can have both `opencode.json` and `opencode.jsonc`. Refuse until
  the user picks one.
- Other tools (CC Switch, OpenChamber) edit the same keys and leave
  `.backup` copies. Drift detection must catch this.
- Cursor's global user rules are not file-based.

## Telemetry

Adapters set each harness's opt-outs (e.g.
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, OpenCode `share: disabled`).
`kitout doctor` reports which are set and which are unknown. kitout itself
sends nothing; update checks are opt-in.

## Releases

GitHub Actions. CI (`ci.yml`) runs fmt, clippy, tests and the frontend
build on macOS and Linux. Pushing a `v*` tag runs `release.yml`:

- a draft release is created,
- CLI binaries are built for `aarch64`/`x86_64` macOS and static musl Linux
  and uploaded as `.tar.gz` with `.sha256`,
- the app is built with `tauri-action`: a universal macOS `.dmg` / `.app`
  and Linux AppImage / `.deb`,
- the release is published when all jobs pass.

macOS builds are ad-hoc signed, not notarized, until an Apple Developer ID
is set up (then: `APPLE_CERTIFICATE`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`,
`APPLE_PASSWORD`, `APPLE_TEAM_ID` secrets for `tauri-action`).

## CLI

Implemented: `use`, `hosts`, `plan`, `status`, `apply`, `agents`, `models`
(list, refresh, show, search), `nix` (status, gc, wipe-generations, update,
plan, switch), `maintain`. Planned:

```text
kitout init [--from <repo>]   clone/point at the repo, set host id
kitout plan [layer] [--harness x]
kitout apply [layer] [--harness x]
kitout status                 drift since last apply
kitout nix                    nix status: version, generations, packages, flake inputs
kitout nix gc                 nix store gc
kitout nix wipe-generations   delete every user profile generation but the current one
kitout nix update             refresh the repo's flake.lock (`nix flake update`)
kitout nix plan               build the flake's system and show the closure diff
kitout nix switch [--yes]     switch to it (previews first; refuses if the repo changed)
kitout maintain <action>      brew-update, brew-upgrade, brew-doctor, brew-cleanup, mise-update, mise-prune, mise-cache-clear, mas-upgrade
kitout upgrade <item>...      upgrade outdated items by plan id (formula:jq, mise:node, …); mise pins bump kitout.yaml
kitout adopt <path|harness>   pull existing on-disk config into the repo
kitout lock update [models|skills|packages]
kitout secret [get|set|check]
kitout doctor
kitout proxy                  (optional)
```

## Milestones

1. **Engine + files**: new config schema, hosts/profiles, secret refs
   (keychain, 1Password, env/dotenv), templates, plan/apply/state, drift,
   conflicts, steps, `init` flow, git sync. Goal: set up a fresh machine's
   dotfiles from the repo.
2. **Packages**: mise, Homebrew and Mac App Store backends, `mise.lock`,
   macOS dock and default apps, per-backend maintenance, and the Nix page
   (status, housekeeping, previewed flake switch). *(done)*
3. **Agents**: models.dev + lock, providers/roles, MCP, rules, skills,
   commands for claude-code, codex, opencode, pi.
4. **Desktop app**: started alongside milestone 1 (overview, changes with
   diffs and conflict resolution, files, setup); grows with 2 and 3.
5. **Later**: remote machines over SSH, Bitwarden, hermes,
   more macOS system settings, proxy + usage screen.

## Open questions

- Roles: which slots each harness has, and fallbacks when a role is unset.
- Commands: frontmatter differs per harness; what common subset?
- Text "managed blocks" (a marked section kitout owns inside a file it
  does not otherwise own): deferred. v1 has link, copy, template, and
  structured merge of JSON/TOML/YAML keys (needed for agents anyway).
