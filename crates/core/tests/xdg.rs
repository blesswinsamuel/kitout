//! `packages.mise` writes where mise reads: `$XDG_CONFIG_HOME` when set.
//!
//! This is an integration test because it mutates the process environment; it
//! is the only test in this binary, so nothing reads the variable concurrently.

use std::path::Path;
use std::sync::Arc;

use loadout_core::config::Mode;
use loadout_core::resolve::resolve;
use loadout_core::{Command, Config, Context, Engine};

#[test]
fn the_mise_config_follows_xdg_config_home() {
    // SAFETY: this binary has a single test and no other thread reads the env.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", "/xdg") };

    // resolve takes the config home explicitly; Engine wires it from the env.
    let cfg = Config::parse(
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: { packages: { mise: { tools: { bun: latest } } } } }",
    )
    .unwrap();
    let r = resolve(
        &cfg,
        "h",
        Path::new("/repo"),
        Path::new("/home/u"),
        &loadout_core::paths::config_home(Path::new("/home/u")),
    )
    .unwrap();
    let mise = r.files.iter().find(|f| f.mode == Mode::Generated).unwrap();
    assert_eq!(mise.path, Path::new("/xdg/mise/config.toml"));

    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join("loadout.yaml"),
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: { packages: { mise: { tools: { bun: latest } } } } }",
    )
    .unwrap();
    let engine = Engine::with_executor(
        Context {
            repo: repo.path().to_path_buf(),
            host: "h".into(),
            home: Path::new("/home/u").to_path_buf(),
            state_dir: Path::new("/state").to_path_buf(),
        },
        Arc::new(Command),
    )
    .unwrap();
    let r = engine.resolve().unwrap();
    let mise = r.files.iter().find(|f| f.mode == Mode::Generated).unwrap();
    assert_eq!(mise.path, Path::new("/xdg/mise/config.toml"));

    unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
}
