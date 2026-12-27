//! Remote machine management over SSH using newline-delimited JSON-RPC
//! (`ssh <target> kitout rpc --stdio`).
//!
//! No daemon, no open ports, and no extra SSH crate: kitout shells out to the
//! system `ssh` binary via [`Executor`] so the user's `~/.ssh/config`, SSH
//! agent, jump hosts, and hardware keys work unchanged.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::machine::{Machine, RemoteMachine};
use crate::runner::Executor;
use crate::{Action, ApplyLayer, ApplyReport, Engine, Overview, Plan, Resolution, VERSION};

/// Single JSON-RPC request sent over stdin to `kitout rpc --stdio`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RpcRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Single JSON-RPC response written to stdout by `kitout rpc --stdio`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RpcResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Overview payload returned by the remote `overview` RPC method.
#[derive(Debug, Clone, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOverview {
    pub version: String,
    pub repo: String,
    pub host: String,
    pub profiles: Vec<String>,
    #[ts(type = "number")]
    pub file_count: usize,
}

/// Live summary of a configured remote machine.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub name: String,
    pub target: String,
    pub port: Option<u16>,
    pub binary: Option<String>,
    pub reachable: bool,
    /// True when `kitout` responded on the remote but has no repo/host configured yet.
    pub needs_setup: bool,
    pub host: Option<String>,
    pub version: Option<String>,
    pub outdated: bool,
    pub repo: Option<String>,
    pub profiles: Vec<String>,
    #[ts(type = "number")]
    pub ok_count: usize,
    #[ts(type = "number")]
    pub pending_count: usize,
    #[ts(type = "number")]
    pub conflict_count: usize,
    #[ts(type = "number")]
    pub blocked_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct ApplyParams {
    #[serde(default)]
    resolutions: BTreeMap<String, Resolution>,
    #[serde(default)]
    layers: Option<Vec<ApplyLayer>>,
}

/// Validates a remote entry so SSH options cannot be injected via `target`.
pub fn validate_remote(remote: &RemoteMachine) -> Result<()> {
    let name = remote.name.trim();
    if name.is_empty() {
        bail!("remote: name cannot be empty");
    }
    if name.contains(char::is_whitespace) {
        bail!("remote: name {name:?} cannot contain whitespace");
    }
    let target = remote.target.trim();
    if target.is_empty() {
        bail!("remote: SSH target cannot be empty");
    }
    if target.starts_with('-') {
        bail!("remote: SSH target {target:?} cannot start with '-'");
    }
    if target.contains(char::is_whitespace) {
        bail!("remote: SSH target {target:?} cannot contain whitespace");
    }
    if let Some(port) = remote.port
        && port == 0
    {
        bail!("remote: port must be between 1 and 65535");
    }
    if let Some(bin) = remote.binary.as_deref()
        && bin.trim().is_empty()
    {
        bail!("remote: binary path cannot be empty");
    }
    Ok(())
}

/// Lists all remote machines saved in `machine.yaml`.
pub fn list_remotes() -> Result<Vec<RemoteMachine>> {
    Ok(Machine::load()?.remotes)
}

/// Finds a remote machine by name in `machine.yaml`.
pub fn find_remote(name: &str) -> Result<RemoteMachine> {
    let remotes = list_remotes()?;
    remotes
        .into_iter()
        .find(|r| r.name == name)
        .ok_or_else(|| anyhow!("remote: unknown machine {name:?}"))
}

/// Adds or replaces a remote machine in `machine.yaml` while preserving all
/// other settings.
pub fn add_remote(mut remote: RemoteMachine) -> Result<Vec<RemoteMachine>> {
    remote.name = remote.name.trim().to_string();
    remote.target = remote.target.trim().to_string();
    remote.binary = remote
        .binary
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());
    validate_remote(&remote)?;

    let mut machine = Machine::load()?;
    if let Some(existing) = machine.remotes.iter_mut().find(|r| r.name == remote.name) {
        *existing = remote;
    } else {
        machine.remotes.push(remote);
    }
    machine.remotes.sort_by(|a, b| a.name.cmp(&b.name));
    machine.save()?;
    Ok(machine.remotes)
}

/// Removes a remote machine by name from `machine.yaml`.
pub fn remove_remote(name: &str) -> Result<Vec<RemoteMachine>> {
    let mut machine = Machine::load()?;
    let before = machine.remotes.len();
    machine.remotes.retain(|r| r.name != name);
    if machine.remotes.len() == before {
        bail!("remote: unknown machine {name:?}");
    }
    machine.save()?;
    Ok(machine.remotes)
}

/// Single-quotes a string for a POSIX remote shell.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Remote shell command that starts `kitout rpc --stdio`.
pub fn remote_command(binary: Option<&str>) -> String {
    match binary {
        Some(bin) => format!("exec {} rpc --stdio", shell_quote(bin)),
        None => "sh -c 'if command -v kitout >/dev/null 2>&1; then exec kitout rpc --stdio; elif [ -x \"$HOME/.local/bin/kitout\" ]; then exec \"$HOME/.local/bin/kitout\" rpc --stdio; else echo \"kitout binary not found on remote (put it on PATH or in ~/.local/bin/kitout)\" >&2; exit 127; fi'".to_string(),
    }
}

/// Result of installing or updating the `kitout` CLI binary on a remote host.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInstallResult {
    pub name: String,
    pub target: String,
    pub version: String,
    pub path: String,
    pub output: String,
}

/// Compares `major.minor.patch` components (ignoring optional leading `v` or
/// prerelease suffix) and returns `true` when `remote` is older than `local`.
pub fn is_version_older(remote: &str, local: &str) -> bool {
    fn parse(v: &str) -> Option<(u64, u64, u64)> {
        let core = v.trim().strip_prefix('v').unwrap_or(v.trim());
        let core = core.split(['-', '+']).next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some((major, minor, patch))
    }
    match (parse(remote), parse(local)) {
        (Some(r), Some(l)) => r < l,
        _ => false,
    }
}

/// POSIX shell script run via `ssh <target> sh -s -- [dest]` to resolve the
/// latest published GitHub Release, verify its SHA-256 checksum, and install
/// the `kitout` CLI binary.
pub fn install_script() -> &'static str {
    r#"set -eu
DEST="${1:-$HOME/.local/bin/kitout}"
case "$DEST" in
  "~/"*) DEST="$HOME/${DEST#\~/}" ;;
esac

OS="$(uname -s)"
ARCH="$(uname -m)"
case "${OS}:${ARCH}" in
  Darwin:arm64|Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
  Darwin:x86_64) TARGET="x86_64-apple-darwin" ;;
  Linux:x86_64|Linux:amd64) TARGET="x86_64-unknown-linux-musl" ;;
  Linux:aarch64|Linux:arm64) TARGET="aarch64-unknown-linux-musl" ;;
  *) echo "unsupported platform: ${OS} ${ARCH}" >&2; exit 1 ;;
esac

REPO_URL="https://github.com/blesswinsamuel/kitout"
if command -v curl >/dev/null 2>&1; then
  LATEST_URL="$(curl -fsSL -o /dev/null -w '%{url_effective}' "${REPO_URL}/releases/latest")"
  FETCH="curl"
elif command -v wget >/dev/null 2>&1; then
  LATEST_URL="$(wget -qSO- --max-redirect=5 "${REPO_URL}/releases/latest" 2>&1 | awk '/^  Location:/ { url=$2 } END { gsub(/\r/, "", url); print url }')"
  FETCH="wget"
else
  echo "neither curl nor wget is installed on the remote" >&2
  exit 1
fi

VERSION="${LATEST_URL##*/}"
case "$VERSION" in
  v*) ;;
  *) echo "could not determine latest published release from ${LATEST_URL}" >&2; exit 1 ;;
esac

ARCHIVE="kitout-${VERSION}-${TARGET}.tar.gz"
BASE_URL="${REPO_URL}/releases/download/${VERSION}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

if [ "$FETCH" = "curl" ]; then
  if ! curl -fsSL "${BASE_URL}/${ARCHIVE}" -o "${TMP}/${ARCHIVE}"; then
    echo "failed to download ${BASE_URL}/${ARCHIVE} (release may not exist yet or is still building)" >&2
    exit 1
  fi
  curl -fsSL "${BASE_URL}/${ARCHIVE}.sha256" -o "${TMP}/${ARCHIVE}.sha256"
else
  if ! wget -qO "${TMP}/${ARCHIVE}" "${BASE_URL}/${ARCHIVE}"; then
    echo "failed to download ${BASE_URL}/${ARCHIVE} (release may not exist yet or is still building)" >&2
    exit 1
  fi
  wget -qO "${TMP}/${ARCHIVE}.sha256" "${BASE_URL}/${ARCHIVE}.sha256"
fi

if command -v sha256sum >/dev/null 2>&1; then
  (cd "$TMP" && sha256sum -c "${ARCHIVE}.sha256" >/dev/null)
elif command -v shasum >/dev/null 2>&1; then
  (cd "$TMP" && shasum -a 256 -c "${ARCHIVE}.sha256" >/dev/null)
else
  echo "warning: neither sha256sum nor shasum found; skipping checksum verification" >&2
fi

tar -xzf "${TMP}/${ARCHIVE}" -C "$TMP" kitout
mkdir -p "$(dirname "$DEST")"
install_tmp="${DEST}.tmp.$$"
cp "${TMP}/kitout" "$install_tmp"
chmod 755 "$install_tmp"
mv "$install_tmp" "$DEST"
printf '%s\n' "$DEST"
"$DEST" --version
"#
}

/// Installs or upgrades the `kitout` CLI binary on `remote` using the latest
/// published GitHub Release over SSH. Verifies the SHA-256 checksum when a
/// checksum tool is available on the remote.
pub fn install_remote_binary(
    remote: &RemoteMachine,
    exec: &dyn Executor,
) -> Result<RemoteInstallResult> {
    validate_remote(remote)?;
    if !exec.available("ssh") {
        bail!("remote: ssh is not installed or not on PATH");
    }
    let port_str = remote.port.map(|p| p.to_string());
    let dest = remote
        .binary
        .as_deref()
        .unwrap_or("$HOME/.local/bin/kitout");
    let remote_cmd = match remote.binary.as_deref() {
        Some(bin) => format!("sh -s -- {}", shell_quote(bin)),
        None => "sh -s".to_string(),
    };

    let mut args = vec!["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"];
    if let Some(port) = port_str.as_deref() {
        args.push("-p");
        args.push(port);
    }
    args.push("--");
    args.push(&remote.target);
    args.push(&remote_cmd);

    let output = exec
        .output_input("ssh", &args, install_script())
        .with_context(|| format!("remote: install latest kitout on {}", remote.target))?;
    let mut lines = output.lines().filter(|l| !l.trim().is_empty());
    let path = lines
        .next()
        .map(str::to_string)
        .unwrap_or_else(|| dest.to_string());
    let version = lines
        .next()
        .and_then(|l| l.split_whitespace().last())
        .unwrap_or("latest")
        .to_string();

    Ok(RemoteInstallResult {
        name: remote.name.clone(),
        target: remote.target.clone(),
        version,
        path,
        output: output.trim().to_string(),
    })
}

/// Result of cloning the repo (if needed) and running `kitout use` on a remote host.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSetupResult {
    pub name: String,
    pub target: String,
    pub host: String,
    pub repo_url: String,
    pub dest: String,
    pub output: String,
}

/// POSIX shell script run via `ssh <target> sh -s -- <repo_url> <dest> <host> [binary]`
/// to ensure the dotfiles repo is cloned and run `kitout use <dest> <host>`.
pub fn setup_script() -> &'static str {
    r#"set -eu
REPO_URL="$1"
DEST="$2"
HOST_ID="$3"
BIN="${4:-}"

case "$DEST" in
  "~/"*) DEST="$HOME/${DEST#\~/}" ;;
esac

if [ -f "${DEST}/kitout.yaml" ]; then
  echo "using existing repo at ${DEST}"
elif [ -e "$DEST" ]; then
  echo "${DEST} already exists and does not contain kitout.yaml" >&2
  exit 1
else
  if ! command -v git >/dev/null 2>&1; then
    echo "git is not installed on the remote" >&2
    exit 1
  fi
  mkdir -p "$(dirname "$DEST")"
  git clone -- "$REPO_URL" "$DEST"
fi

if [ -n "$BIN" ]; then
  case "$BIN" in
    "~/"*) BIN="$HOME/${BIN#\~/}" ;;
  esac
  KITOUT="$BIN"
elif command -v kitout >/dev/null 2>&1; then
  KITOUT="$(command -v kitout)"
elif [ -x "$HOME/.local/bin/kitout" ]; then
  KITOUT="$HOME/.local/bin/kitout"
else
  echo "kitout binary not found on remote (install it first)" >&2
  exit 127
fi

"$KITOUT" use "$DEST" "$HOST_ID"
printf '%s\n' "$DEST"
"#
}

/// Configures a remote machine over SSH by cloning `repo_url` (if `dest` does
/// not already have `kitout.yaml`) and running `kitout use <dest> <host>`.
pub fn setup_remote(
    remote: &RemoteMachine,
    repo_url: &str,
    dest: &str,
    host: &str,
    exec: &dyn Executor,
) -> Result<RemoteSetupResult> {
    validate_remote(remote)?;
    if !exec.available("ssh") {
        bail!("remote: ssh is not installed or not on PATH");
    }
    let repo_url = repo_url.trim();
    if repo_url.is_empty() || repo_url.starts_with('-') {
        bail!("remote: invalid repository URL {repo_url:?}");
    }
    let dest = dest.trim();
    if dest.is_empty() || dest.starts_with('-') {
        bail!("remote: invalid remote repo path {dest:?}");
    }
    let host = host.trim();
    if host.is_empty() || host.contains(char::is_whitespace) || host.starts_with('-') {
        bail!("remote: invalid host id {host:?}");
    }

    let port_str = remote.port.map(|p| p.to_string());
    let remote_cmd = match remote.binary.as_deref() {
        Some(bin) => format!(
            "sh -s -- {} {} {} {}",
            shell_quote(repo_url),
            shell_quote(dest),
            shell_quote(host),
            shell_quote(bin)
        ),
        None => format!(
            "sh -s -- {} {} {}",
            shell_quote(repo_url),
            shell_quote(dest),
            shell_quote(host)
        ),
    };

    let mut args = vec!["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"];
    if let Some(port) = port_str.as_deref() {
        args.push("-p");
        args.push(port);
    }
    args.push("--");
    args.push(&remote.target);
    args.push(&remote_cmd);

    let output = exec
        .output_input("ssh", &args, setup_script())
        .with_context(|| format!("remote: setup {} on {}", host, remote.target))?;
    let resolved_dest = output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| dest.to_string());

    Ok(RemoteSetupResult {
        name: remote.name.clone(),
        target: remote.target.clone(),
        host: host.to_string(),
        repo_url: repo_url.to_string(),
        dest: resolved_dest,
        output: output.trim().to_string(),
    })
}

/// Sends a single JSON-RPC call over SSH and parses its JSON response.
pub fn call_remote(
    remote: &RemoteMachine,
    method: &str,
    params: Value,
    exec: &dyn Executor,
) -> Result<Value> {
    validate_remote(remote)?;
    if !exec.available("ssh") {
        bail!("remote: ssh is not installed or not on PATH");
    }

    let port_str = remote.port.map(|p| p.to_string());
    let cmd = remote_command(remote.binary.as_deref());
    let mut args = vec!["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"];
    if let Some(port) = port_str.as_deref() {
        args.push("-p");
        args.push(port);
    }
    args.push("--");
    args.push(&remote.target);
    args.push(&cmd);

    let req = RpcRequest {
        id: 1,
        method: method.to_string(),
        params,
    };
    let mut line = serde_json::to_string(&req).context("rpc: encode request")?;
    line.push('\n');

    let stdout = exec
        .output_input("ssh", &args, &line)
        .with_context(|| format!("remote: ssh {} ({method})", remote.target))?;

    let first_line = stdout
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| anyhow!("remote: {} returned an empty response", remote.name))?;
    let resp: RpcResponse = serde_json::from_str(first_line)
        .with_context(|| format!("remote: parse response from {}", remote.name))?;
    if !resp.ok {
        bail!(
            "remote {}: {}",
            remote.name,
            resp.error.unwrap_or_else(|| "unknown error".into())
        );
    }
    Ok(resp.result.unwrap_or(Value::Null))
}

/// Queries a remote machine's overview and plan counts over SSH.
pub fn probe_remote(remote: &RemoteMachine, exec: &dyn Executor) -> RemoteStatus {
    let mut status = RemoteStatus {
        name: remote.name.clone(),
        target: remote.target.clone(),
        port: remote.port,
        binary: remote.binary.clone(),
        reachable: false,
        needs_setup: false,
        host: None,
        version: None,
        outdated: false,
        repo: None,
        profiles: Vec::new(),
        ok_count: 0,
        pending_count: 0,
        conflict_count: 0,
        blocked_count: 0,
        error: None,
    };

    let overview = match call_remote(remote, "overview", json!({}), exec).and_then(|v| {
        serde_json::from_value::<RemoteOverview>(v).context("remote: decode overview")
    }) {
        Ok(o) => o,
        Err(e) => {
            let msg = format!("{e:#}");
            status.needs_setup = msg.contains("no repo configured");
            status.error = Some(msg);
            return status;
        }
    };

    status.reachable = true;
    status.host = Some(overview.host);
    status.outdated = is_version_older(&overview.version, VERSION);
    status.version = Some(overview.version);
    status.repo = Some(overview.repo);
    status.profiles = overview.profiles;

    match plan_remote(remote, exec) {
        Ok(plan) => {
            for action in plan.actions() {
                match action {
                    Action::Ok => status.ok_count += 1,
                    Action::Create | Action::Update | Action::Remove => status.pending_count += 1,
                    Action::Conflict => status.conflict_count += 1,
                    Action::Blocked => status.blocked_count += 1,
                }
            }
        }
        Err(e) => {
            status.error = Some(format!("{e:#}"));
        }
    }

    status
}

/// Computes the remote machine's full plan over SSH.
pub fn plan_remote(remote: &RemoteMachine, exec: &dyn Executor) -> Result<Plan> {
    let value = call_remote(remote, "plan", json!({}), exec)?;
    serde_json::from_value(value).context("remote: decode plan")
}

/// Applies the remote machine's plan over SSH with explicit resolutions and
/// optional layer filtering.
pub fn apply_remote(
    remote: &RemoteMachine,
    resolutions: &BTreeMap<String, Resolution>,
    layers: Option<&[ApplyLayer]>,
    exec: &dyn Executor,
) -> Result<ApplyReport> {
    let params = serde_json::to_value(ApplyParams {
        resolutions: resolutions.clone(),
        layers: layers.map(|l| l.to_vec()),
    })
    .context("remote: encode apply params")?;
    let value = call_remote(remote, "apply", params, exec)?;
    serde_json::from_value(value).context("remote: decode apply report")
}

/// Serves newline-delimited JSON-RPC requests from `reader` to `writer`.
/// Used by `kitout rpc --stdio` and tested hermetically with in-memory buffers.
pub fn serve_stdio<R: BufRead, W: Write>(
    open_engine: impl Fn() -> Result<Engine>,
    reader: R,
    mut writer: W,
) -> Result<()> {
    for line in reader.lines() {
        let line = line.context("rpc: read stdin")?;
        if line.trim().is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<RpcRequest>(&line) {
            Ok(req) => {
                let result = open_engine().and_then(|engine| dispatch(&engine, &req));
                match result {
                    Ok(value) => RpcResponse {
                        id: req.id,
                        ok: true,
                        result: Some(value),
                        error: None,
                    },
                    Err(e) => RpcResponse {
                        id: req.id,
                        ok: false,
                        result: None,
                        error: Some(format!("{e:#}")),
                    },
                }
            }
            Err(e) => RpcResponse {
                id: 0,
                ok: false,
                result: None,
                error: Some(format!("rpc: invalid request JSON: {e}")),
            },
        };
        let encoded = serde_json::to_string(&resp).context("rpc: encode response")?;
        writeln!(writer, "{encoded}").context("rpc: write stdout")?;
        writer.flush().context("rpc: flush stdout")?;
    }
    Ok(())
}

fn dispatch(engine: &Engine, req: &RpcRequest) -> Result<Value> {
    match req.method.as_str() {
        "overview" => {
            let Overview {
                repo,
                host,
                profiles,
                file_count,
                ..
            } = engine.overview()?;
            serde_json::to_value(RemoteOverview {
                version: VERSION.to_string(),
                repo,
                host,
                profiles,
                file_count,
            })
            .context("rpc: serialize overview")
        }
        "plan" => serde_json::to_value(engine.plan()?).context("rpc: serialize plan"),
        "doctor" => serde_json::to_value(engine.doctor()?).context("rpc: serialize doctor"),
        "repo_status" => {
            serde_json::to_value(engine.repo_status()?).context("rpc: serialize repo_status")
        }
        "apply" => {
            let params: ApplyParams =
                serde_json::from_value(req.params.clone()).context("rpc: parse apply params")?;
            let report = match params.layers.as_deref() {
                Some(layers) => {
                    engine.apply_layers_with(&params.resolutions, layers, &mut |_| {})?
                }
                None => engine.apply_with(&params.resolutions, &mut |_| {})?,
            };
            serde_json::to_value(report).context("rpc: serialize apply report")
        }
        other => bail!("rpc: unknown method {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::fake::Fake;

    fn sample_remote() -> RemoteMachine {
        RemoteMachine {
            name: "dev".into(),
            target: "ubuntu@dev.example".into(),
            port: Some(2222),
            binary: None,
        }
    }

    #[test]
    fn validate_remote_rejects_option_injection_and_whitespace() {
        assert!(validate_remote(&sample_remote()).is_ok());

        for bad in [
            RemoteMachine {
                name: "".into(),
                ..sample_remote()
            },
            RemoteMachine {
                name: "bad name".into(),
                ..sample_remote()
            },
            RemoteMachine {
                target: "-oProxyCommand=evil".into(),
                ..sample_remote()
            },
            RemoteMachine {
                target: "a b".into(),
                ..sample_remote()
            },
            RemoteMachine {
                port: Some(0),
                ..sample_remote()
            },
        ] {
            assert!(validate_remote(&bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn remote_command_shell_quotes_custom_binary() {
        assert!(remote_command(None).contains("~/.local/bin/kitout"));
        assert_eq!(
            remote_command(Some("/opt/my kitout/bin")),
            "exec '/opt/my kitout/bin' rpc --stdio"
        );
        assert_eq!(
            remote_command(Some("/tmp/it's/kitout")),
            "exec '/tmp/it'\\''s/kitout' rpc --stdio"
        );
    }

    #[test]
    fn serve_stdio_handles_overview_and_unknown_methods() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let home = dir.path().join("home");
        let state = dir.path().join("state");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            repo.join("kitout.yaml"),
            "version: 1\nhosts:\n  box: { profiles: [base] }\nprofiles:\n  base: {}\n",
        )
        .unwrap();

        let input = concat!(
            r#"{"id":1,"method":"overview","params":{}}"#,
            "\n",
            r#"{"id":2,"method":"nope","params":{}}"#,
            "\n",
            "not json\n",
        );
        let mut output = Vec::new();
        serve_stdio(
            || {
                let ctx = crate::Context {
                    repo: repo.clone(),
                    host: "box".into(),
                    home: home.clone(),
                    state_dir: state.clone(),
                };
                Engine::with_executor(ctx, std::sync::Arc::new(Fake::default()))
            },
            input.as_bytes(),
            &mut output,
        )
        .unwrap();

        let lines: Vec<RpcResponse> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].ok);
        assert_eq!(lines[0].id, 1);
        assert_eq!(lines[0].result.as_ref().unwrap()["host"], "box");
        assert!(!lines[1].ok);
        assert!(
            lines[1]
                .error
                .as_deref()
                .unwrap()
                .contains("unknown method")
        );
        assert!(!lines[2].ok);
        assert_eq!(lines[2].id, 0);
    }

    #[test]
    fn probe_remote_parses_overview_and_plan_counts() {
        use std::collections::VecDeque;
        use std::sync::Mutex;

        struct MockSsh {
            replies: Mutex<VecDeque<String>>,
            inputs: Mutex<Vec<String>>,
            args: Mutex<Vec<Vec<String>>>,
        }

        impl Executor for MockSsh {
            fn available(&self, program: &str) -> bool {
                program == "ssh"
            }
            fn output(&self, _program: &str, _args: &[&str]) -> Result<String> {
                bail!("unexpected output call")
            }
            fn output_env(
                &self,
                _program: &str,
                _args: &[&str],
                _env: &[(&str, &str)],
            ) -> Result<String> {
                bail!("unexpected output_env call")
            }
            fn output_input(&self, program: &str, args: &[&str], input: &str) -> Result<String> {
                assert_eq!(program, "ssh");
                self.args
                    .lock()
                    .unwrap()
                    .push(args.iter().map(|s| (*s).to_string()).collect());
                self.inputs.lock().unwrap().push(input.to_string());
                self.replies
                    .lock()
                    .unwrap()
                    .pop_front()
                    .ok_or_else(|| anyhow!("no mock reply"))
            }
            fn run(
                &self,
                _program: &str,
                _args: &[&str],
                _on_line: &mut dyn FnMut(crate::runner::Line<'_>),
            ) -> Result<()> {
                bail!("unexpected run call")
            }
        }

        let mock = MockSsh {
            replies: Mutex::new(VecDeque::from([
                serde_json::to_string(&RpcResponse {
                    id: 1,
                    ok: true,
                    result: Some(json!({
                        "version": "0.1.0",
                        "repo": "/home/u/dotfiles",
                        "host": "dev-box",
                        "profiles": ["base", "linux"],
                        "fileCount": 1
                    })),
                    error: None,
                })
                .unwrap(),
                serde_json::to_string(&RpcResponse {
                    id: 1,
                    ok: true,
                    result: Some(json!({
                        "items": [
                            {
                                "id": "/home/u/.zshrc",
                                "target": "~/.zshrc",
                                "source": "files/zshrc",
                                "mode": "link",
                                "profile": "base",
                                "action": "create",
                                "reason": null,
                                "diff": null,
                                "canAdopt": false
                            }
                        ],
                        "packages": [],
                        "macos": []
                    })),
                    error: None,
                })
                .unwrap(),
            ])),
            inputs: Mutex::new(Vec::new()),
            args: Mutex::new(Vec::new()),
        };

        let status = probe_remote(&sample_remote(), &mock);
        assert!(status.reachable, "{status:?}");
        assert_eq!(status.host.as_deref(), Some("dev-box"));
        assert_eq!(status.pending_count, 1);
        assert_eq!(status.conflict_count, 0);
        assert!(status.error.is_none());

        let args = mock.args.lock().unwrap();
        assert_eq!(args.len(), 2);
        assert!(args[0].contains(&"-p".to_string()));
        assert!(args[0].contains(&"2222".to_string()));
        assert!(args[0].contains(&"--".to_string()));

        let inputs = mock.inputs.lock().unwrap();
        assert!(inputs[0].contains(r#""method":"overview""#));
        assert!(inputs[1].contains(r#""method":"plan""#));
    }

    #[test]
    fn probe_remote_reports_ssh_unavailable() {
        let fake = Fake::default();
        let status = probe_remote(&sample_remote(), &fake);
        assert!(!status.reachable);
        assert!(status.error.as_deref().unwrap().contains("ssh"));
    }

    #[test]
    fn is_version_older_compares_semver_triples() {
        assert!(is_version_older("0.1.0", "0.2.0"));
        assert!(is_version_older("v0.1.9", "0.2.0"));
        assert!(is_version_older("0.2.0", "0.2.1"));
        assert!(!is_version_older("0.2.0", "0.2.0"));
        assert!(!is_version_older("0.3.0", "0.2.0"));
        assert!(!is_version_older("dev", "0.2.0"));
    }

    #[test]
    fn setup_remote_validates_inputs_and_passes_quoted_args() {
        use std::sync::Mutex;

        struct CaptureSsh {
            args: Mutex<Vec<String>>,
            stdin: Mutex<String>,
        }
        impl Executor for CaptureSsh {
            fn available(&self, program: &str) -> bool {
                program == "ssh"
            }
            fn output(&self, _program: &str, _args: &[&str]) -> Result<String> {
                bail!("unexpected output")
            }
            fn output_env(
                &self,
                _program: &str,
                _args: &[&str],
                _env: &[(&str, &str)],
            ) -> Result<String> {
                bail!("unexpected output_env")
            }
            fn output_input(&self, program: &str, args: &[&str], input: &str) -> Result<String> {
                assert_eq!(program, "ssh");
                *self.args.lock().unwrap() = args.iter().map(|s| (*s).to_string()).collect();
                *self.stdin.lock().unwrap() = input.to_string();
                Ok("using existing repo at /home/u/dotfiles\n/home/u/dotfiles\n".into())
            }
            fn run(
                &self,
                _program: &str,
                _args: &[&str],
                _on_line: &mut dyn FnMut(crate::runner::Line<'_>),
            ) -> Result<()> {
                bail!("unexpected run")
            }
        }

        let ssh = CaptureSsh {
            args: Mutex::new(Vec::new()),
            stdin: Mutex::new(String::new()),
        };
        assert!(setup_remote(&sample_remote(), "-bad", "~/dotfiles", "work", &ssh).is_err());
        assert!(
            setup_remote(
                &sample_remote(),
                "git@github.com:u/dotfiles.git",
                "~/dotfiles",
                "bad host",
                &ssh
            )
            .is_err()
        );

        let res = setup_remote(
            &sample_remote(),
            "git@github.com:u/dotfiles.git",
            "~/dotfiles",
            "work-mbp",
            &ssh,
        )
        .unwrap();
        assert_eq!(res.host, "work-mbp");
        assert_eq!(res.dest, "/home/u/dotfiles");
        let args = ssh.args.lock().unwrap();
        assert!(
            args.last()
                .unwrap()
                .contains("sh -s -- 'git@github.com:u/dotfiles.git' '~/dotfiles' 'work-mbp'")
        );
        assert!(ssh.stdin.lock().unwrap().contains("git clone --"));
    }

    #[test]
    fn install_remote_binary_passes_script_via_stdin_and_parses_output() {
        use std::sync::Mutex;

        struct CaptureSsh {
            args: Mutex<Vec<String>>,
            stdin: Mutex<String>,
        }
        impl Executor for CaptureSsh {
            fn available(&self, program: &str) -> bool {
                program == "ssh"
            }
            fn output(&self, _program: &str, _args: &[&str]) -> Result<String> {
                bail!("unexpected output")
            }
            fn output_env(
                &self,
                _program: &str,
                _args: &[&str],
                _env: &[(&str, &str)],
            ) -> Result<String> {
                bail!("unexpected output_env")
            }
            fn output_input(&self, program: &str, args: &[&str], input: &str) -> Result<String> {
                assert_eq!(program, "ssh");
                *self.args.lock().unwrap() = args.iter().map(|s| (*s).to_string()).collect();
                *self.stdin.lock().unwrap() = input.to_string();
                Ok("/home/ubuntu/.local/bin/kitout\nkitout 0.2.0\n".into())
            }
            fn run(
                &self,
                _program: &str,
                _args: &[&str],
                _on_line: &mut dyn FnMut(crate::runner::Line<'_>),
            ) -> Result<()> {
                bail!("unexpected run")
            }
        }

        let ssh = CaptureSsh {
            args: Mutex::new(Vec::new()),
            stdin: Mutex::new(String::new()),
        };
        let remote = RemoteMachine {
            binary: Some("~/bin/kitout".into()),
            ..sample_remote()
        };
        let res = install_remote_binary(&remote, &ssh).unwrap();
        assert_eq!(res.version, "0.2.0");
        assert_eq!(res.path, "/home/ubuntu/.local/bin/kitout");
        let args = ssh.args.lock().unwrap();
        assert!(args.last().unwrap().contains("sh -s -- '~/bin/kitout'"));
        let stdin = ssh.stdin.lock().unwrap();
        assert!(stdin.contains("releases/latest"));
        assert!(stdin.contains("sha256sum -c"));
        assert!(stdin.contains("releases/download/${VERSION}"));
    }
}
