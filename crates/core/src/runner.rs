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
    /// Like [`Executor::output`], with extra environment variables set.
    fn output_env(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<String>;
    /// Like [`Executor::output`], with `input` written to stdin.
    fn output_input(&self, program: &str, args: &[&str], input: &str) -> Result<String> {
        let _ = input;
        self.output(program, args)
    }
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

/// Sudo only prompts for a password on a terminal, and only when `-A` is
/// passed does it accept `SUDO_ASKPASS`. `mas uninstall` runs `/usr/bin/sudo`
/// without `-A` (it moves the app to the Trash), so from the app — which has
/// no terminal — it fails outright. [`Command::run_pty`] covers that case.
/// These are the messages sudo uses when it has nowhere to prompt.
#[cfg(target_os = "macos")]
fn needs_a_terminal(err: &anyhow::Error) -> bool {
    let text = err.to_string();
    [
        "a terminal is required to read the password",
        "no tty present and no askpass program specified",
        "must have a tty to run sudo",
    ]
    .iter()
    .any(|hint| text.contains(hint))
}

/// How many times sudo asks before giving up.
#[cfg(target_os = "macos")]
const PASSWORD_TRIES: usize = 3;

impl Command {
    fn process(program: &str, args: &[&str]) -> Process {
        let mut process = Process::new(program);
        process.args(args);
        process
    }

    fn spawn(program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<std::process::Output> {
        let mut process = Command::process(program, args);
        for (key, value) in env {
            process.env(key, value);
        }
        process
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
        self.output_env(program, args, &[])
    }

    fn output_env(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<String> {
        let out = Command::spawn(program, args, env)?;
        if !out.status.success() {
            return Err(Command::failure(
                program,
                args,
                &String::from_utf8_lossy(&out.stderr),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn output_input(&self, program: &str, args: &[&str], input: &str) -> Result<String> {
        use std::io::Write as _;

        let mut child = Command::process(program, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))?;
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(input.as_bytes())
            .with_context(|| format!("runner: {program} {}", args.join(" ")))?;
        let out = child
            .wait_with_output()
            .with_context(|| format!("runner: {program} {}", args.join(" ")))?;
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
        let result = Command::run_direct(program, args, on_line);
        match result {
            #[cfg(target_os = "macos")]
            Err(err) if needs_a_terminal(&err) => Command::run_pty(program, args, on_line),
            other => other,
        }
    }
}

impl Command {
    fn run_direct(program: &str, args: &[&str], on_line: &mut dyn FnMut(Line<'_>)) -> Result<()> {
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

    /// Runs the command again on a pseudo-terminal so sudo can ask for a
    /// password, and answers each prompt with the macOS password dialog.
    ///
    /// `/usr/bin/script` allocates the pty and passes the exit status through.
    /// The password goes straight from the dialog into the terminal and is
    /// never logged, kept, or handed to the caller.
    #[cfg(target_os = "macos")]
    fn run_pty(program: &str, args: &[&str], on_line: &mut dyn FnMut(Line<'_>)) -> Result<()> {
        use std::io::Write as _;

        let mut child = Process::new("/usr/bin/script")
            .args(["-q", "/dev/null"])
            .arg(program)
            .args(args)
            .env("TERM", "dumb")
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("runner: {program} {} on a terminal", args.join(" ")))?;

        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let err_tx = tx.clone();
        thread::spawn(move || Command::forward(stdout, tx));
        thread::spawn(move || Command::forward(stderr, err_tx));

        let mut pending = String::new();
        let mut tail: VecDeque<String> = VecDeque::new();
        let mut asked = 0;
        for chunk in rx {
            pending.push_str(&String::from_utf8_lossy(&chunk).replace('\r', ""));
            while let Some(cut) = pending.find('\n') {
                let line: String = pending.drain(..=cut).collect();
                let line = line.trim_end_matches(['\n', '\u{8}']);
                if !line.is_empty() && line != "^D" {
                    Command::keep(&mut tail, line);
                    on_line(Line {
                        stderr: false,
                        text: line,
                    });
                }
            }
            // Sudo writes "Password:" without a newline and then blocks, so
            // the prompt has to be spotted in the partial line.
            if !is_password_prompt(&pending) {
                continue;
            }
            let prompt = pending.trim_end();
            on_line(Line {
                stderr: false,
                text: prompt,
            });
            pending.clear();

            if asked == PASSWORD_TRIES {
                drop(stdin);
                break;
            }
            asked += 1;
            match request_password() {
                Some(password) => {
                    if writeln!(stdin, "{password}").is_err() || stdin.flush().is_err() {
                        break;
                    }
                }
                None => {
                    // Cancelled: close the terminal so sudo gives up instead
                    // of waiting for a password that will never come.
                    drop(stdin);
                    let _ = child.kill();
                    break;
                }
            }
        }

        let status = child
            .wait()
            .with_context(|| format!("runner: {program} {} on a terminal", args.join(" ")))?;
        if !status.success() {
            let stderr = tail.into_iter().collect::<Vec<_>>().join("\n");
            return Err(Command::failure(program, args, &stderr));
        }
        Ok(())
    }

    /// Moves `pipe` into `tx` as raw chunks: a pty has no line boundaries to
    /// lean on, and the password prompt has no trailing newline.
    #[cfg(target_os = "macos")]
    fn forward<R: std::io::Read>(mut pipe: R, tx: mpsc::Sender<Vec<u8>>) {
        let mut buffer = [0u8; 4096];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if tx.send(buffer[..read].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn keep(tail: &mut VecDeque<String>, line: &str) {
        if tail.len() == STDERR_TAIL {
            tail.pop_front();
        }
        tail.push_back(line.to_string());
    }
}

/// Sudo has finished printing its prompt and is waiting for the password.
#[cfg(target_os = "macos")]
fn is_password_prompt(text: &str) -> bool {
    let text = text.trim_end().to_ascii_lowercase();
    text.ends_with(':') && text.contains("password")
}

/// Asks for the password in the macOS dialog and returns what was typed.
/// `None` means the user cancelled.
#[cfg(target_os = "macos")]
fn request_password() -> Option<String> {
    const ASK: &str = r#"text returned of (display dialog "kitout needs your administrator password to let sudo finish." default answer "" with hidden answer buttons {"Cancel", "OK"} default button "OK" with title "kitout")"#;
    let out = Process::new("osascript").args(["-e", ASK]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .trim_end_matches('\n')
            .to_string(),
    )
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
        lines: HashMap<String, Vec<(bool, String)>>,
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

        /// Lines a `run` call streams to its callback, as stdout.
        pub fn with_lines(mut self, program: &str, args: &[&str], lines: &[&str]) -> Fake {
            self.lines.insert(
                Fake::key(program, args),
                lines.iter().map(|line| (false, line.to_string())).collect(),
            );
            self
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

        fn output_env(
            &self,
            program: &str,
            args: &[&str],
            _env: &[(&str, &str)],
        ) -> Result<String> {
            self.output(program, args)
        }

        fn output_input(&self, program: &str, args: &[&str], _input: &str) -> Result<String> {
            let key = Fake::key(program, args);
            self.calls.lock().unwrap().push(key.clone());
            Ok(self.output.get(&key).cloned().unwrap_or_default())
        }

        fn run(
            &self,
            program: &str,
            args: &[&str],
            on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            let key = Fake::key(program, args);
            self.calls.lock().unwrap().push(key.clone());
            if let Some(lines) = self.lines.get(&key) {
                for (stderr, text) in lines {
                    on_line(Line {
                        stderr: *stderr,
                        text,
                    });
                }
            }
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
        assert!(!cmd.available("kitout-no-such-binary"));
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
    fn the_password_prompt_is_recognised() {
        assert!(is_password_prompt("Password:"));
        assert!(is_password_prompt("[sudo] password for me: "));
        assert!(!is_password_prompt("Password: wrong"));
        assert!(!is_password_prompt("installing packages"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_failure_for_want_of_a_terminal_is_retried_on_a_pty() {
        let mut lines = 0;
        let result = Command.run(
            "sh",
            &[
                "-c",
                "echo 'sudo: a terminal is required to read the password' 1>&2; exit 1",
            ],
            &mut |_| lines += 1,
        );
        assert!(result.is_err());
        assert!(lines >= 2, "no retry: {lines} lines");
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
