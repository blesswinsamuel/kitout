//! Progress streamed while an apply runs.
//!
//! A slow `brew install` should visibly be doing something, so apply is not a
//! black box: each stage reports how many steps it has, each step what it is
//! doing, and commands stream their output.

use serde::{Deserialize, Serialize};

/// What an apply is doing, streamed as it runs.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum ApplyEvent {
    /// A stage of the apply starts, and how many steps it will take.
    Stage {
        label: String,
        #[ts(type = "number")]
        total: usize,
    },
    /// A step starts. `text` is the command line, or what kitout itself is
    /// doing when `command` is false.
    Step {
        #[ts(type = "number")]
        index: usize,
        text: String,
        command: bool,
    },
    /// One line of a command's output.
    Output { stderr: bool, text: String },
}
