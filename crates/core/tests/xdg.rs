//! `packages.mise` writes where mise reads: `$XDG_CONFIG_HOME` when set.
//!
//! This is an integration test because it mutates the process environment; it
//! is the only test in this binary, so nothing reads the variable concurrently.

use std::path::Path;

use loadout_core::Config;
use loadout_core::config::Mode;
use loadout_core::resolve::resolve;

#[test]
fn the_mise_config_follows_xdg_config_home() {
    // SAFETY: this binary has a single test and no other thread reads the env.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", "/xdg") };
    let cfg = Config::parse(
        "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: { packages: { mise: { tools: { bun: latest } } } } }",
    )
    .unwrap();
    let r = resolve(&cfg, "h", Path::new("/repo"), Path::new("/home/u")).unwrap();
    let mise = r.files.iter().find(|f| f.mode == Mode::Generated).unwrap();
    assert_eq!(mise.path, Path::new("/xdg/mise/config.toml"));
    unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
}
