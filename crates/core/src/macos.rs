//! macOS: the dock (`dockutil` + `defaults`) and default applications
//! (`utiluti`). Declarative state compared against the live machine.

use std::path::Path;

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::{Dock, DockEntry, Macos};
use crate::events::ApplyEvent;
use crate::files::{Action, ApplyResult, Outcome, diff};
use crate::paths;
use crate::runner::SystemContext;
use crate::template;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum MacosKind {
    Dock,
    DockSetting,
    DefaultApp,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MacosItem {
    pub id: String,
    pub kind: MacosKind,
    /// What the item changes, without a path.
    pub target: String,
    pub action: Action,
    pub reason: Option<String>,
    pub diff: Option<String>,
}

fn is_macos() -> bool {
    template::os() == "darwin"
}

fn item(id: &str, kind: MacosKind, target: &str) -> MacosItem {
    MacosItem {
        id: id.to_string(),
        kind,
        target: target.to_string(),
        action: Action::Ok,
        reason: None,
        diff: None,
    }
}

pub fn plan(macos: &Macos, ctx: &SystemContext) -> Result<Vec<MacosItem>> {
    if macos.dock.is_none() && macos.default_apps.is_empty() {
        return Ok(Vec::new());
    }
    if !is_macos() {
        let mut it = item("macos", MacosKind::Dock, "macOS settings");
        it.action = Action::Blocked;
        it.reason = Some(format!("macOS only (this is {})", template::os()));
        return Ok(vec![it]);
    }

    let mut items = Vec::new();
    if let Some(dock) = &macos.dock {
        items.extend(dock_plan(dock, ctx)?);
    }
    for (key, app) in &macos.default_apps {
        items.push(default_app_plan(key, app, ctx)?);
    }
    Ok(items)
}

/// A dock entry as the machine sees it: URL and section.
type Entry = (String, String);

fn normalize_section(section: &str) -> String {
    section
        .trim()
        .trim_start_matches("persistent")
        .to_ascii_lowercase()
}

fn section_of(entry: &DockEntry) -> String {
    entry.section.clone().unwrap_or_else(|| "apps".into())
}

/// What `dockutil --add` receives: a path, or a URL as written.
fn add_target(entry: &DockEntry, home: &Path) -> String {
    match (&entry.path, &entry.kind) {
        (Some(path), _) if path.contains("://") => path.clone(),
        (Some(path), _) => paths::expand(path, home).display().to_string(),
        _ => String::new(),
    }
}

fn url_of(entry: &DockEntry, home: &Path) -> String {
    let target = add_target(entry, home);
    if target.is_empty() || target.contains("://") {
        target
    } else {
        format!("file://{target}")
    }
}

fn wanted_entries(dock: &Dock, home: &Path) -> Vec<Entry> {
    dock.entries
        .iter()
        // `dockutil --list` prints URLs with a trailing slash; compare without.
        .map(|e| {
            (
                url_of(e, home).trim_end_matches('/').to_string(),
                section_of(e),
            )
        })
        .collect()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_escape(bytes: &[u8]) -> Option<u8> {
    match bytes {
        [b'%', high, low, ..] => Some(hex_digit(*high)? * 16 + hex_digit(*low)?),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(byte) = decode_escape(&bytes[i..]) {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `dockutil --list` prints file URLs percent-encoded; a path with a space
/// must compare and render the way the config writes it.
fn decode_file_url(url: &str) -> String {
    match url.strip_prefix("file://") {
        Some(path) => format!("file://{}", percent_decode(path)),
        None => url.to_string(),
    }
}

/// The sections kitout declares. `recent-apps` is macOS history the config
/// has no way to express, so comparing it would never converge.
fn managed_section(section: &str) -> bool {
    matches!(section, "apps" | "others")
}

fn actual_entries(ctx: &SystemContext) -> Result<Vec<Entry>> {
    let out = ctx.exec.output("dockutil", &["--list"])?;
    Ok(out
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let _label = fields.next();
            let url = decode_file_url(fields.next().unwrap_or_default());
            let section = normalize_section(fields.next().unwrap_or_default());
            managed_section(&section).then(|| (url.trim_end_matches('/').to_string(), section))
        })
        .collect())
}

fn render(entries: &[Entry]) -> String {
    let mut out = String::new();
    for (url, section) in entries {
        let label = if url.is_empty() {
            "<spacer>".to_string()
        } else {
            url.trim_start_matches("file://")
                .trim_end_matches('/')
                .to_string()
        };
        out.push_str(&format!("{label:<56} {section}\n"));
    }
    out
}

fn dock_plan(dock: &Dock, ctx: &SystemContext) -> Result<Vec<MacosItem>> {
    let wanted = wanted_entries(dock, ctx.home);
    let mut items = Vec::new();

    let mut entries = item(
        "dock",
        MacosKind::Dock,
        &format!("Dock ({} items)", wanted.len()),
    );
    if !ctx.exec.available("dockutil") {
        entries.action = Action::Blocked;
        entries.reason = Some("dockutil not found on PATH (brew install dockutil)".into());
    } else {
        let current = actual_entries(ctx)?;
        if current != wanted {
            entries.action = Action::Update;
            entries.reason = Some(format!("replace {} dock items", wanted.len()));
            entries.diff = diff(
                render(&current).as_bytes(),
                render(&wanted).as_bytes(),
                "Dock",
            );
        }
    }
    items.push(entries);

    for (key, value) in &dock.settings {
        items.push(setting_plan(key, value, ctx)?);
    }
    Ok(items)
}

#[derive(Clone, Copy)]
enum ValueType {
    Bool,
    Int,
    Float,
    Text,
}

impl ValueType {
    fn flag(self) -> &'static str {
        match self {
            ValueType::Bool => "-bool",
            ValueType::Int => "-int",
            ValueType::Float => "-float",
            ValueType::Text => "-string",
        }
    }
}

fn setting_value(value: &serde_yaml_ng::Value) -> Result<(String, ValueType)> {
    use serde_yaml_ng::Value;
    Ok(match value {
        Value::Bool(b) => (b.to_string(), ValueType::Bool),
        Value::Number(n) if n.is_i64() || n.is_u64() => (n.to_string(), ValueType::Int),
        Value::Number(n) => (n.to_string(), ValueType::Float),
        Value::String(s) => (s.clone(), ValueType::Text),
        _ => bail!("macos.dock.settings: only booleans, numbers and strings are supported"),
    })
}

fn normalize(value: &str) -> String {
    match value.trim() {
        "true" | "1" => "1".into(),
        "false" | "0" => "0".into(),
        other => other.to_string(),
    }
}

fn setting_plan(key: &str, value: &serde_yaml_ng::Value, ctx: &SystemContext) -> Result<MacosItem> {
    let (want, _) = setting_value(value)?;
    let current = ctx
        .exec
        .output("defaults", &["read", "com.apple.dock", key])
        .ok()
        .map(|v| v.trim().to_string());
    let mut it = item(&format!("dock:{key}"), MacosKind::DockSetting, key);
    if current.as_deref().map(normalize) != Some(normalize(&want)) {
        it.action = Action::Update;
        it.reason = Some(format!(
            "{} → {want}",
            current.as_deref().unwrap_or("unset")
        ));
    }
    Ok(it)
}

/// `uti:public.html` → `("type", "public.html")`; `scheme:https` → `("url", "https")`.
fn split_key(key: &str) -> Result<(&'static str, &str)> {
    let (prefix, name) = key
        .split_once(':')
        .ok_or_else(|| anyhow!("macos.defaultApps: {key:?} needs a uti: or scheme: prefix"))?;
    Ok(match prefix {
        "uti" if !name.is_empty() => ("type", name),
        "scheme" if !name.is_empty() => ("url", name),
        _ => bail!("macos.defaultApps: {key:?} needs a uti: or scheme: prefix"),
    })
}

fn app_path(app: &str, home: &Path) -> String {
    paths::expand(app, home).display().to_string()
}

fn current_app(key: &str, ctx: &SystemContext) -> Option<String> {
    let (kind, name) = split_key(key).ok()?;
    ctx.exec
        .output("utiluti", &[kind, name])
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
}

fn default_app_plan(key: &str, app: &str, ctx: &SystemContext) -> Result<MacosItem> {
    let (_, name) = split_key(key)?;
    let want = app_path(app, ctx.home);
    let mut it = item(&format!("defaultApp:{key}"), MacosKind::DefaultApp, name);
    if !ctx.exec.available("utiluti") {
        it.action = Action::Blocked;
        it.reason = Some("utiluti not found on PATH (brew install utiluti)".into());
        return Ok(it);
    }
    let current = current_app(key, ctx);
    if current.as_deref().map(|c| c.trim_end_matches('/')) != Some(want.trim_end_matches('/')) {
        it.action = Action::Update;
        it.reason = Some(format!(
            "{} → {}",
            basename(current.as_deref().unwrap_or("unset")),
            basename(&want)
        ));
    }
    Ok(it)
}

fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// One line for the apply log: the command, or what kitout itself is doing.
fn describe(it: &MacosItem, macos: &Macos, home: &Path) -> (String, bool) {
    match it.kind {
        MacosKind::DefaultApp => {
            let key = it.id.trim_start_matches("defaultApp:");
            let app = macos
                .default_apps
                .get(key)
                .map(String::as_str)
                .unwrap_or("");
            let app = basename(&app_path(app, home));
            (format!("set {} to open {app}", it.target), false)
        }
        MacosKind::DockSetting => {
            let key = it.id.trim_start_matches("dock:");
            let value = macos
                .dock
                .as_ref()
                .and_then(|d| d.settings.get(key))
                .and_then(|v| setting_value(v).ok());
            match value {
                Some((want, kind)) => (
                    format!("defaults write com.apple.dock {key} {} {want}", kind.flag()),
                    true,
                ),
                None => (format!("write dock setting {key}"), false),
            }
        }
        MacosKind::Dock => ("replace the dock".into(), false),
    }
}

pub fn apply(
    macos: &Macos,
    ctx: &SystemContext,
    on_event: &mut dyn FnMut(ApplyEvent),
) -> Result<Vec<ApplyResult>> {
    let items = plan(macos, ctx)?;
    let mut results = Vec::new();
    let mut dock_changed = false;

    let restart = items
        .iter()
        .any(|i| i.action == Action::Update && i.kind != MacosKind::DefaultApp);
    on_event(ApplyEvent::Stage {
        label: "macOS".into(),
        total: items.iter().filter(|i| i.action == Action::Update).count() + usize::from(restart),
    });
    let mut index = 0;

    for it in &items {
        let run = || -> Result<()> {
            match it.kind {
                MacosKind::DefaultApp => {
                    let key = it.id.trim_start_matches("defaultApp:");
                    let app = macos
                        .default_apps
                        .get(key)
                        .ok_or_else(|| anyhow!("macos: {key} disappeared from the config"))?;
                    let (kind, name) = split_key(key)?;
                    let path = app_path(app, ctx.home);
                    let bundle = ctx.exec.output("utiluti", &["app", "identifier", &path])?;
                    ctx.exec
                        .run("utiluti", &[kind, "set", name, bundle.trim()], &mut |_| {})
                }
                MacosKind::DockSetting => {
                    let key = it.id.trim_start_matches("dock:");
                    let value = macos
                        .dock
                        .as_ref()
                        .and_then(|d| d.settings.get(key))
                        .ok_or_else(|| anyhow!("macos: dock setting {key} disappeared"))?;
                    let (want, kind) = setting_value(value)?;
                    ctx.exec.run(
                        "defaults",
                        &["write", "com.apple.dock", key, kind.flag(), &want],
                        &mut |_| {},
                    )
                }
                MacosKind::Dock => {
                    let dock = macos
                        .dock
                        .as_ref()
                        .ok_or_else(|| anyhow!("macos: dock disappeared"))?;
                    dock_replace(dock, ctx)
                }
            }
        };

        if it.action != Action::Update {
            results.push(ApplyResult {
                id: it.id.clone(),
                target: it.target.clone(),
                outcome: match it.action {
                    Action::Ok => Outcome::Unchanged,
                    _ => Outcome::Skipped,
                },
                message: it.reason.clone(),
            });
            continue;
        }
        if it.kind != MacosKind::DefaultApp {
            dock_changed = true;
        }
        index += 1;
        let (text, command) = describe(it, macos, ctx.home);
        on_event(ApplyEvent::Step {
            index,
            text,
            command,
        });
        match run() {
            Ok(()) => results.push(ApplyResult {
                id: it.id.clone(),
                target: it.target.clone(),
                outcome: Outcome::Applied,
                message: it.reason.clone(),
            }),
            Err(e) => {
                on_event(ApplyEvent::Output {
                    stderr: true,
                    text: format!("{e:#}"),
                });
                results.push(ApplyResult {
                    id: it.id.clone(),
                    target: it.target.clone(),
                    outcome: Outcome::Failed,
                    message: Some(format!("{e:#}")),
                });
            }
        }
    }

    if dock_changed {
        index += 1;
        on_event(ApplyEvent::Step {
            index,
            text: "killall Dock".into(),
            command: true,
        });
        if let Err(e) = ctx.exec.run("killall", &["Dock"], &mut |_| {}) {
            on_event(ApplyEvent::Output {
                stderr: true,
                text: format!("{e:#}"),
            });
            results.push(ApplyResult {
                id: "dock:restart".into(),
                target: "Dock restart".into(),
                outcome: Outcome::Failed,
                message: Some(format!("{e:#}")),
            });
        }
    }
    Ok(results)
}

fn dock_replace(dock: &Dock, ctx: &SystemContext) -> Result<()> {
    // `dockutil --remove all` also empties `recent-apps`, which the config
    // cannot declare. Reset only the sections kitout owns.
    for section in ["persistent-apps", "persistent-others"] {
        ctx.exec.run(
            "defaults",
            &["write", "com.apple.dock", section, "-array"],
            &mut |_| {},
        )?;
    }
    for entry in &dock.entries {
        let mut args: Vec<String> = vec![
            "--no-restart".into(),
            "--add".into(),
            add_target(entry, ctx.home),
        ];
        if let Some(kind) = &entry.kind {
            args.push("--type".into());
            args.push(kind.clone());
        }
        args.push("--section".into());
        args.push(section_of(entry));
        for (key, value) in &entry.options {
            args.push(format!("--{key}"));
            args.push(value.clone());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        ctx.exec.run("dockutil", &refs, &mut |_| {})?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::SystemContext;
    use crate::runner::fake::Fake;
    use std::path::Path;

    /// One dock icon, as `dockutil --list` prints it.
    const LIST: &str =
        "Safari\tfile:///Applications/Safari.app/\tpersistentApps\t\tcom.apple.Safari\n";

    fn macos(yaml: &str) -> Macos {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    fn ctx<'a>(fake: &'a Fake) -> SystemContext<'a> {
        SystemContext {
            home: Path::new("/home/u"),
            exec: fake,
        }
    }

    #[test]
    fn matching_dock_is_ok_and_trailing_slashes_do_not_matter() {
        if !is_macos() {
            return;
        }
        let m = macos("dock:\n  entries:\n    - path: /Applications/Safari.app\n");
        let fake = Fake::new(&["dockutil"], &[("dockutil --list", LIST)]);
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].action, Action::Ok);
        assert!(items[0].diff.is_none());
    }

    #[test]
    fn folders_and_sections_compare_like_dockutil_reports_them() {
        if !is_macos() {
            return;
        }
        let m = macos(
            "dock:\n  entries:\n    - { path: /Applications/, section: others, options: { view: grid } }\n",
        );
        let fake = Fake::new(
            &["dockutil"],
            &[(
                "dockutil --list",
                "Applications\tfile:///Applications/\tpersistentOthers\t\t\n",
            )],
        );
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items[0].action, Action::Ok);
    }

    #[test]
    fn a_different_dock_is_replaced_with_a_diff() {
        if !is_macos() {
            return;
        }
        let m =
            macos("dock:\n  entries:\n    - path: /Applications/Safari.app\n    - type: spacer\n");
        let fake = Fake::new(&["dockutil"], &[("dockutil --list", LIST)]);
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items[0].action, Action::Update);
        assert_eq!(items[0].reason.as_deref(), Some("replace 2 dock items"));
        assert!(items[0].diff.as_deref().unwrap().contains("<spacer>"));
    }

    #[test]
    fn dock_settings_compare_normalized_values() {
        if !is_macos() {
            return;
        }
        let m = macos("dock:\n  entries: []\n  settings:\n    autohide: true\n    tilesize: 122\n");
        let fake = Fake::new(
            &["dockutil"],
            &[
                ("dockutil --list", ""),
                ("defaults read com.apple.dock autohide", "1\n"),
                ("defaults read com.apple.dock tilesize", "40\n"),
            ],
        );
        let items = plan(&m, &ctx(&fake)).unwrap();
        let autohide = items.iter().find(|i| i.target == "autohide").unwrap();
        assert_eq!(autohide.action, Action::Ok);
        let tilesize = items.iter().find(|i| i.target == "tilesize").unwrap();
        assert_eq!(tilesize.action, Action::Update);
        assert_eq!(tilesize.reason.as_deref(), Some("40 → 122"));
    }

    #[test]
    fn default_apps_compare_resolved_paths() {
        if !is_macos() {
            return;
        }
        let m = macos(
            "defaultApps:\n  \"uti:public.html\": /Applications/Visual Studio Code.app\n  \"scheme:https\": /Applications/Safari.app\n",
        );
        let fake = Fake::new(
            &["utiluti"],
            &[
                ("utiluti type public.html", "/Applications/Zen.app/\n"),
                ("utiluti url https", "/Applications/Safari.app\n"),
            ],
        );
        let items = plan(&m, &ctx(&fake)).unwrap();
        let html = items.iter().find(|i| i.target == "public.html").unwrap();
        assert_eq!(html.action, Action::Update);
        assert_eq!(
            html.reason.as_deref(),
            Some("Zen.app → Visual Studio Code.app")
        );
        let https = items.iter().find(|i| i.target == "https").unwrap();
        assert_eq!(https.action, Action::Ok);
    }

    #[test]
    fn recent_apps_are_not_compared_or_listed() {
        if !is_macos() {
            return;
        }
        let m = macos("dock:\n  entries:\n    - path: /Applications/Safari.app\n");
        let fake = Fake::new(
            &["dockutil"],
            &[(
                "dockutil --list",
                "Safari\tfile:///Applications/Safari.app/\tpersistentApps\t\tcom.apple.Safari\n\
                 RustDesk\tfile:///Applications/RustDesk.app/\trecentApps\t\tcom.rustdesk.RustDesk\n",
            )],
        );
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items[0].action, Action::Ok);
        assert!(items[0].diff.is_none());
    }

    #[test]
    fn the_dock_list_has_no_line_numbers() {
        let entries = vec![
            (
                "file:///Applications/Safari.app".to_string(),
                "apps".to_string(),
            ),
            (String::new(), "apps".to_string()),
        ];
        assert_eq!(
            render(&entries),
            format!(
                "{:<56} {}\n{:<56} {}\n",
                "/Applications/Safari.app", "apps", "<spacer>", "apps"
            )
        );
    }

    #[test]
    fn apply_replaces_the_dock_then_restarts_it() {
        if !is_macos() {
            return;
        }
        let m = macos("dock:\n  entries:\n    - path: /Applications/Safari.app\n");
        let fake = Fake::new(&["dockutil"], &[("dockutil --list", "")]);
        let results = apply(&m, &ctx(&fake), &mut |_| {}).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].outcome, Outcome::Applied);
        assert_eq!(
            fake.calls(),
            [
                "dockutil --list",
                "defaults write com.apple.dock persistent-apps -array",
                "defaults write com.apple.dock persistent-others -array",
                "dockutil --no-restart --add /Applications/Safari.app --section apps",
                "killall Dock",
            ]
        );
    }

    #[test]
    fn percent_encoded_urls_compare_equal_to_plain_paths() {
        if !is_macos() {
            return;
        }
        let m = macos("dock:\n  entries:\n    - path: /Applications/Home Assistant.app\n");
        let fake = Fake::new(
            &["dockutil"],
            &[(
                "dockutil --list",
                "Home Assistant\tfile:///Applications/Home%20Assistant.app/\tpersistentApps\t\tio.robbie.HomeAssistant\n",
            )],
        );
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items[0].action, Action::Ok);
        assert!(items[0].diff.is_none());
    }

    #[test]
    fn percent_decoding_round_trips_literal_percent_signs_and_utf8() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("100%25.app"), "100%.app");
        assert_eq!(percent_decode("%2520"), "%20");
        assert_eq!(percent_decode("Caf%C3%A9.app"), "Café.app");
        assert_eq!(percent_decode("100%.app"), "100%.app");
        assert_eq!(percent_decode("bad%2"), "bad%2");
        assert_eq!(percent_decode("bad%zz"), "bad%zz");
        assert_eq!(decode_file_url("https://x/%20"), "https://x/%20");
    }

    #[test]
    fn the_section_is_blocked_outside_macos() {
        if is_macos() {
            return;
        }
        let m = macos("dock:\n  entries: []\n");
        let fake = Fake::new(&[], &[]);
        let items = plan(&m, &ctx(&fake)).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].action, Action::Blocked);
        assert!(items[0].reason.as_deref().unwrap().contains("macOS only"));
    }
}
