//! What this computer is.

use nbk_link::words::Facts;
use std::process::Stdio;
use std::time::Duration;
use sysinfo::{MemoryRefreshKind, RefreshKind, System};

/// How long Docker may take to answer. It can hang while it starts.
const PATIENCE: Duration = Duration::from_secs(10);

/// Finds out. Asks Docker or Podman whether they are there, by asking them.
pub async fn facts() -> Facts {
    let memory = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
    let system = System::new_with_specifics(memory);
    let cores = std::thread::available_parallelism();
    Facts {
        host: System::host_name().unwrap_or_default(),
        system: std::env::consts::OS.to_owned(),
        version: System::long_os_version().unwrap_or_default(),
        processor: match std::env::consts::ARCH {
            "x86_64" => "x64".to_owned(),
            "aarch64" => "arm64".to_owned(),
            other => other.to_owned(),
        },
        cores: cores.map_or(1, |cores| cores.get() as u32),
        memory: system
            .cgroup_limits()
            .map_or(system.total_memory(), |limit| {
                limit.total_memory.min(system.total_memory())
            }),
        containers: containers().await.unwrap_or_default(),
        contained: is_contained(),
    }
}

/// What runs containers here, with its version. The first that answers.
async fn containers() -> Option<String> {
    for (program, version) in [
        ("docker", "{{.Server.Version}}"),
        ("podman", "{{.Client.Version}}"),
    ] {
        let mut ask = tokio::process::Command::new(program);
        ask.args(["version", "--format", version])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let Ok(Ok(said)) = tokio::time::timeout(PATIENCE, ask.output()).await else {
            continue;
        };
        let version = String::from_utf8_lossy(&said.stdout).trim().to_owned();
        if said.status.success() && !version.is_empty() {
            return Some(format!("{program} {version}"));
        }
    }
    None
}

/// Whether this program is in a container itself.
fn is_contained() -> bool {
    let marks = ["/.dockerenv", "/run/.containerenv"];
    marks.iter().any(|mark| std::path::Path::new(mark).exists())
}
