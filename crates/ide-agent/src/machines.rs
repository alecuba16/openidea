//! Other machines a swarm member's agent can run on. The host crate reaches them over SSH; the
//! agent runs there in a checkout of the member's branch while its task, conversation and
//! approvals stay here, and this computer's worktree follows the commits it makes.
//!
//! Ported from TS crates/ide-agent/src/machines.rs. Adaptation for the GPUI port's first cut:
//! the port has no SSH host crate (`Shared::machines`, `TaskRemote`, `connect_remote` and the
//! `native::*` remote drivers do not exist yet), so the execution-half of this module
//! (`lazy_io`, `peer_over`, `Task::connect_remote`) is left out; `Machines` remains the seam
//! the host crate will implement, and the swarm runs local-only until it does.

use ide_core::CancellationToken;
use ide_core::{IdeResult, settings::AgentSwarmSettings};

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use tokio::io::{AsyncRead, AsyncWrite};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A machine members may be sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// The SSH configuration's id.
    pub id: String,
    /// Its name in Tools › SSH Configurations.
    pub label: String,
}

impl Machine {
    /// How the coordinator and `@` mentions name it: the label in lowercase, other characters
    /// as dashes (`Build 01` → `build-01`).
    pub fn handle(&self) -> String {
        handle_of(&self.label)
    }
}

pub fn handle_of(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

/// A program to start on a machine, in `cwd` there. Its environment and `files` reach it through
/// a private folder there, never its command line, which other users of the machine can see.
#[derive(Clone, Debug)]
pub struct RemoteLaunch {
    pub program: String,
    /// An argument [`RemoteLaunch::file_arg`] becomes that file's path there.
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: String,
    /// `(name, contents)`: files written there for the program, removed when it ends.
    pub files: Vec<(String, String)>,
}

impl RemoteLaunch {
    /// The argument that stands for file `name` of [`RemoteLaunch::files`].
    pub fn file_arg(name: &str) -> String {
        format!("\u{1}file:{name}\u{1}")
    }
}

/// A program running on another machine: its stdin and stdout (stdout ending means it is gone),
/// and a token that stops it.
pub struct RemoteIo {
    pub stdin: Pin<Box<dyn AsyncWrite + Send>>,
    pub stdout: Pin<Box<dyn AsyncRead + Send>>,
    pub kill: CancellationToken,
}

/// What the host crate does on other machines for swarm members.
pub trait Machines: Send + Sync {
    /// The SSH configurations, whether members may use them or not.
    fn list(&self) -> Vec<Machine>;
    /// Settings › Agents › Swarm.
    fn settings(&self) -> AgentSwarmSettings;
    /// Connects to `machine` again on the next call, even if it couldn't be reached a moment ago
    /// (the user asked, after fixing it perhaps).
    fn retry(&self, _machine: &str) {}
    /// Whether `program` is on the machine's `PATH` (its login shell's).
    fn has_program<'a>(&'a self, machine: &'a str, program: &'a str) -> BoxFuture<'a, IdeResult<bool>>;
    /// A stable, private working folder for a task that does not use project files.
    fn scratch_dir<'a>(&'a self, machine: &'a str, task: &'a str) -> BoxFuture<'a, IdeResult<String>>;
    /// Copies `branch` of the repository at `repo` there and checks it out in a folder of its
    /// own; returns that folder.
    fn checkout<'a>(&'a self, machine: &'a str, repo: &'a Path, branch: &'a str) -> BoxFuture<'a, IdeResult<String>>;
    /// Brings `branches` there up to date, for a member to read the others' work.
    fn push<'a>(&'a self, machine: &'a str, repo: &'a Path, branches: Vec<String>) -> BoxFuture<'a, IdeResult<()>>;
    /// Brings the commits on `branch` in `remote_cwd` there to the worktree `local` here, which
    /// has that branch checked out. Returns whether anything came.
    fn pull<'a>(
        &'a self,
        machine: &'a str,
        remote_cwd: &'a str,
        branch: &'a str,
        local: &'a Path,
    ) -> BoxFuture<'a, IdeResult<bool>>;
    /// Starts a program there.
    fn launch<'a>(&'a self, machine: &'a str, launch: RemoteLaunch) -> BoxFuture<'a, IdeResult<RemoteIo>>;
    /// Forward the private board endpoint for the lifetime of a remote member connection.
    fn forward_swarm<'a>(&'a self, machine: &'a str, port: u16) -> BoxFuture<'a, IdeResult<SwarmForward>>;
}

pub struct SwarmForward {
    pub port: u16,
    /// Dropping the lease closes the SSH forward.
    pub lease: Box<dyn Send + Sync>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_is_mentioned_by_its_name_in_lowercase() {
        assert_eq!(handle_of("Build 01"), "build-01");
        assert_eq!(handle_of("gpu.box"), "gpu.box");
        assert_eq!(handle_of("  Mac mini (office) "), "mac-mini-office");
    }
}
