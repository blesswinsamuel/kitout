//! Interactive terminal prompts for conflict resolution and secret entry.

use std::io::{BufRead as _, IsTerminal as _, Write as _};

use anyhow::{Result, bail};
use kitout_core::{PlanItem, Resolution};

use crate::render::{paint, print_diff};

pub(crate) fn read_secret_value() -> Result<String> {
    let stdin = std::io::stdin();
    let hidden = stdin.is_terminal();
    if hidden {
        let _ = std::process::Command::new("stty").arg("-echo").status();
        print!("Value: ");
        std::io::stdout().flush()?;
    }
    let mut line = String::new();
    let read = stdin.read_line(&mut line);
    if hidden {
        let _ = std::process::Command::new("stty").arg("echo").status();
        println!();
    }
    read?;
    let value = line.trim_end_matches(['\r', '\n']).to_string();
    if value.is_empty() {
        bail!("secret: the value is empty");
    }
    Ok(value)
}

fn prompt(q: &str) -> Result<String> {
    print!("{q} ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_lowercase())
}

pub(crate) fn confirm(q: &str) -> Result<bool> {
    Ok(matches!(
        prompt(&format!("{q} [y/N]"))?.as_str(),
        "y" | "yes"
    ))
}

pub(crate) fn ask_conflict(item: &PlanItem) -> Result<Resolution> {
    let opts = if item.can_adopt {
        "[o]verwrite, [a]dopt, [s]kip, [d]iff"
    } else {
        "[o]verwrite, [s]kip, [d]iff"
    };
    loop {
        match prompt(&format!(
            "{} {}: {opts}?",
            paint("1;35", "conflict"),
            item.target
        ))?
        .as_str()
        {
            "o" | "overwrite" => return Ok(Resolution::Overwrite),
            "a" | "adopt" if item.can_adopt => return Ok(Resolution::Adopt),
            "s" | "skip" | "" => return Ok(Resolution::Skip),
            "d" | "diff" => match &item.diff {
                Some(d) => print_diff(d),
                None => println!("    (no text diff available)"),
            },
            _ => {}
        }
    }
}
