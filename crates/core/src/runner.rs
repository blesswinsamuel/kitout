//! Running external commands, and the seam that keeps tests hermetic.
//!
//! Packages, the dock and default applications all shell out. Everything goes
//! through [`Executor`] so unit tests can replay canned output instead of
//! touching the machine.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command as Process;

use anyhow::{Context as _, Result};

pub trait Executor: Send + Sync {
    /// Whether `program` is on `PATH`.
    fn available(&self, program: &str) -> bool;
    /// Runs `program`, returning its stdout. Errors carry stderr.
    fn output(&self, program: &str, args: &[&str]) -> Result<String>;
    /// Runs `program` for its side effect.
    fn run(&self, program: &str, args: &[&str]) -> Result<()>;
}

/// What a system layer needs: the home directory and a way to run commands.
pub struct SystemContext<'a> {
    pub home: &'a Path,
    pub exec: &'a dyn Executor,
}

/// The real thing: `PATH` lookups and `std::process`.
#[derive(Debug, Default)]
pub struct Command;

impl Command {
    fn spawn(program: &str, args: &[&str]) -> Result<std::process::Output> {
        Process::new(program)
            .args(args)
            .output()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))
    }

    fn failure(program: &str, args: &[&str], stderr: &[u8]) -> anyhow::Error {
        let stderr = String::from_utf8_lossy(stderr);
        let stderr = stderr.trim();
        if stderr.is_empty() {
            anyhow::anyhow!("runner: {program} {} failed", args.join(" "))
        } else {
            anyhow::anyhow!("runner: {program} {} failed: {stderr}", args.join(" "))
        }
    }
}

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
            return Err(Command::failure(program, args, &out.stderr));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<()> {
        let out = Command::spawn(program, args)?;
        if !out.status.success() {
            return Err(Command::failure(program, args, &out.stderr));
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
    use super::Executor;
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

        fn run(&self, program: &str, args: &[&str]) -> Result<()> {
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
}
