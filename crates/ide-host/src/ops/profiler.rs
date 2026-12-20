//! Run with Profiler: launch plans and profile collection.
//!
//! `profiler_collect` runs the same here and on the desktop. `profiler_prepare` and
//! `profiler_gc_before_stop` keep a desktop body in `src-tauri/src/commands/profiler.rs`,
//! which is the one the desktop calls: it resolves the .NET launch profile and the
//! IDE-installed dotnet-trace, and it knows which local pid belongs to a run, neither of
//! which a server can answer for the client's machine. Everything else is here, so a client
//! on another machine profiles the host it runs on.
use crate::Host;
use ide_command::command;

use super::blocking;
use ide_core::{IdeError, IdeResult};
use ide_profiler::{Profile, ProfileMode, ProfilePrepared, ProfileSpec};
use ide_run::RunConfig;

/// Output directories kept per mode (older runs' data is deleted).
pub const KEEP_PROFILES: usize = 10;

/// How to run `config` under a profiler, or which profiler is missing.
#[command(trust = trusted, desktop_body = async)]
pub async fn profiler_prepare(
    host: &Host,
    window: &str,
    config: RunConfig,
    mode: ProfileMode,
) -> IdeResult<ProfilePrepared> {
    host.require_trust(window)?;
    let project = host.project(window)?;
    let root = project.root.clone();
    let cache = project.cache_dir.join("profiles");
    let python_profiler = project.settings.effective().languages.python.profiler.clone();
    let dotnet = config.kind == "dotnet" && mode == ProfileMode::Cpu;
    if dotnet {
        // The desktop path rewrites the configuration with the built program and the
        // IDE-installed dotnet-trace. A `.NET` launch we cannot resolve would profile the
        // wrong process, so it is refused rather than guessed at.
        return Err(IdeError::unavailable(
            "Profiling a .NET project is not available on this host yet: it needs the resolved launch profile and dotnet-trace.",
        ));
    }
    blocking(move || {
        let out = ide_run::wrap::new_output_dir(&cache, KEEP_PROFILES)?;
        Ok(ide_profiler::prepare(&root, &config, &out, mode, &python_profiler))
    })
    .await
}

/// Collects the profile a prepared run left behind.
#[command(trust = trusted)]
pub async fn profiler_collect(host: &Host, window: &str, spec: ProfileSpec) -> IdeResult<Profile> {
    host.require_trust(window)?;
    blocking(move || ide_profiler::collect(&spec)).await
}

/// Bytes the run's collector would free, for the "GC before stopping" control.
///
/// A run started in another process (a remote target) has no local pid; handing its
/// number to `jcmd` would attach to whatever local JVM happened to own it, so the
/// answer is `0` and nothing is touched.
#[command(trust = trusted, desktop_body = async)]
pub async fn profiler_gc_before_stop(host: &Host, window: &str, run: ide_core::RunId) -> IdeResult<u32> {
    host.require_trust(window)?;
    let pid = host.processes.list().into_iter().find(|r| r.id == run && r.running).and_then(|r| r.pid);
    let Some(pid) = pid else { return Ok(0) };
    #[cfg(unix)]
    {
        let Ok(pid) = i32::try_from(pid) else { return Ok(0) };
        blocking(move || Ok(ide_profiler::gc_before_stop(&ide_core::process::process_tree(pid)))).await
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        Ok(0)
    }
}

ide_command::domain!(profiler: profiler_collect, profiler_gc_before_stop, profiler_prepare);
