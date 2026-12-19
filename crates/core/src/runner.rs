//! Running external commands, and the seam that keeps tests hermetic.
//!
//! Packages, the dock and default applications all shell out. Everything goes
//! through [`Executor`] so unit tests can replay canned output instead of
//! touching the machine.

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::sync::mpsc;
use std::thread;

use anyhow::{Context as _, Result};

pub trait Executor: Send + Sync {
    /// Whether `program` is on `PATH`.
    fn available(&self, program: &str) -> bool;
    /// Runs `program`, returning its stdout. Errors carry stderr.
    fn output(&self, program: &str, args: &[&str]) -> Result<String>;
    /// Runs `program`, handing each output line to `on_line` as it arrives.
    /// Errors carry the tail of stderr.
    fn run(&self, program: &str, args: &[&str], on_line: &mut dyn FnMut(Line<'_>)) -> Result<()>;
}

/// One line of a running command's output.
#[derive(Debug, Clone, Copy)]
pub struct Line<'a> {
    /// `true` when the line came from stderr.
    pub stderr: bool,
    pub text: &'a str,
}

/// What a system layer needs: the home directory and a way to run commands.
pub struct SystemContext<'a> {
    pub home: &'a Path,
    pub exec: &'a dyn Executor,
}

/// The real thing: `PATH` lookups and `std::process`.
#[derive(Debug, Default)]
pub struct Command;

/// Sudo can only prompt for a password on a terminal, and the app is a GUI
/// process without one: `mas uninstall` would fail with "a terminal is
/// required to read the password". With no terminal sudo falls back to
/// `SUDO_ASKPASS`, so this helper shows the macOS password dialog and prints
/// what was typed. That output goes to sudo; loadout never sees the password.
#[cfg(target_os = "macos")]
fn askpass() -> Option<&'static Path> {
    use std::sync::OnceLock;

    const SCRIPT: &str = r#"#!/bin/sh
exec osascript -e 'text returned of (display dialog "loadout needs your administrator password to continue." default answer "" with hidden answer buttons {"Cancel", "OK"} default button "OK" with title "loadout")'
"#;

    static HELPER: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            let path = std::env::temp_dir().join("loadout-askpass.sh");
            std::fs::write(&path, SCRIPT).ok()?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).ok()?;
            Some(path)
        })
        .as_deref()
}

#[cfg(not(target_os = "macos"))]
fn askpass() -> Option<&'static Path> {
    None
}

impl Command {
    fn process(program: &str, args: &[&str]) -> Process {
        let mut process = Process::new(program);
        process.args(args);
        if let Some(helper) = askpass() {
            process.env("SUDO_ASKPASS", helper);
        }
        process
    }

    fn spawn(program: &str, args: &[&str]) -> Result<std::process::Output> {
        Command::process(program, args)
            .output()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))
    }

    fn failure(program: &str, args: &[&str], stderr: &str) -> anyhow::Error {
        let stderr = stderr.trim();
        if stderr.is_empty() {
            anyhow::anyhow!("runner: {program} {} failed", args.join(" "))
        } else {
            anyhow::anyhow!("runner: {program} {} failed: {stderr}", args.join(" "))
        }
    }
}

/// How much stderr a failure keeps; enough for the cause, not a whole build log.
const STDERR_TAIL: usize = 40;

impl Executor for Command {
    fn available(&self, program: &str) -> bool {
        if program.contains('/') {
            return is_executable(std::path::Path::new(program));
        }
        let Some(path) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&path).any(|dir| is_executable(&dir.join(program)))
    }

    fn output(&self, program: &str, args: &[&str]) -> Result<String> {
        let out = Command::spawn(program, args)?;
        if !out.status.success() {
            return Err(Command::failure(
                program,
                args,
                &String::from_utf8_lossy(&out.stderr),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn run(&self, program: &str, args: &[&str], on_line: &mut dyn FnMut(Line<'_>)) -> Result<()> {
        let mut child = Command::process(program, args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        // Each pipe is read on its own thread; the lines meet again here in
        // whatever order the process wrote them.
        let (tx, rx) = mpsc::channel::<(bool, String)>();
        let err_tx = tx.clone();
        let out_reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                if tx.send((false, line)).is_err() {
                    break;
                }
            }
        });
        let err_reader = thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                if err_tx.send((true, line)).is_err() {
                    break;
                }
            }
        });

        let mut tail: VecDeque<String> = VecDeque::new();
        for (is_stderr, text) in rx {
            if is_stderr {
                if tail.len() == STDERR_TAIL {
                    tail.pop_front();
                }
                tail.push_back(text.clone());
            }
            on_line(Line {
                stderr: is_stderr,
                text: &text,
            });
        }
        let _ = out_reader.join();
        let _ = err_reader.join();

        let status = child
            .wait()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))?;
        if !status.success() {
            let stderr = tail.into_iter().collect::<Vec<_>>().join("\n");
            return Err(Command::failure(program, args, &stderr));
        }
        Ok(())
    }
}

fn is_executable(path: &std::path::Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Test double: replays canned output and records every call.
#[cfg(test)]
pub(crate) mod fake {
    use super::{Executor, Line};
    use anyhow::{Result, anyhow};
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Fake {
        available: Vec<String>,
        output: HashMap<String, String>,
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        pub fn new(available: &[&str], output: &[(&str, &str)]) -> Fake {
            Fake {
                available: available.iter().map(|s| s.to_string()).collect(),
                output: output
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                ..Fake::default()
            }
        }

        fn key(program: &str, args: &[&str]) -> String {
            format!("{program} {}", args.join(" "))
                .trim_end()
                .to_string()
        }

        pub fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Executor for Fake {
        fn available(&self, program: &str) -> bool {
            self.available.iter().any(|p| p == program)
        }

        fn output(&self, program: &str, args: &[&str]) -> Result<String> {
            let key = Fake::key(program, args);
            self.calls.lock().unwrap().push(key.clone());
            self.output
                .get(&key)
                .cloned()
                .ok_or_else(|| anyhow!("no canned output for {key:?}"))
        }

        fn run(
            &self,
            program: &str,
            args: &[&str],
            _on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            let key = Fake::key(program, args);
            self.calls.lock().unwrap().push(key);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_lookup_finds_a_known_binary_and_misses_a_fake_one() {
        let cmd = Command;
        assert!(cmd.available("sh"));
        assert!(!cmd.available("loadout-no-such-binary"));
    }

    #[test]
    fn output_returns_stdout_and_failures_carry_stderr() {
        let cmd = Command;
        assert_eq!(cmd.output("sh", &["-c", "printf hi"]).unwrap(), "hi");
        let err = format!(
            "{:#}",
            cmd.output("sh", &["-c", "echo nope 1>&2; exit 3"])
                .unwrap_err()
        );
        assert!(err.contains("nope"), "{err}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn commands_can_ask_for_a_password_without_a_terminal() {
        let out = Command
            .output("sh", &["-c", r#"printf %s "$SUDO_ASKPASS""#])
            .unwrap();
        let helper = Path::new(&out);
        assert!(helper.is_file(), "no askpass helper: {out:?}");
        assert!(is_executable(helper), "{out}");
    }

    #[test]
    fn run_streams_each_line_and_failures_carry_stderr() {
        let cmd = Command;
        let mut lines = Vec::new();
        cmd.run("sh", &["-c", "echo one; echo two 1>&2"], &mut |line| {
            lines.push((line.stderr, line.text.to_string()));
        })
        .unwrap();
        assert!(lines.contains(&(false, "one".to_string())), "{lines:?}");
        assert!(lines.contains(&(true, "two".to_string())), "{lines:?}");

        let mut seen = 0;
        let err = format!(
            "{:#}",
            cmd.run("sh", &["-c", "echo oops 1>&2; exit 2"], &mut |_| seen += 1)
                .unwrap_err()
        );
        assert!(seen > 0);
        assert!(err.contains("oops"), "{err}");
    }
}
