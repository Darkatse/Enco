//! Reads what machine this node runs on.
use enco_core::Machine;

/// The machine this node runs on, read once as Enco starts.
///
/// A machine that does not say how much memory it has is described without it.
pub async fn this_machine() -> Machine {
    let uname = rustix::system::uname();
    let system = match uname.sysname().to_string_lossy().as_ref() {
        "Darwin" => "macOS".into(),
        system => system.to_owned(),
    };
    let memory = memory()
        .await
        .inspect_err(|error| tracing::warn!(%error, "the machine did not say its memory"));
    Machine {
        system,
        architecture: uname.machine().to_string_lossy().into_owned(),
        cores: std::thread::available_parallelism()
            .map_or(1, |cores| u32::try_from(cores.get()).unwrap_or(u32::MAX)),
        memory: memory.ok(),
    }
}

/// The total memory in bytes.
#[cfg(target_os = "macos")]
async fn memory() -> std::io::Result<u64> {
    let output = tokio::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .await?;
    let bytes = String::from_utf8_lossy(&output.stdout);
    bytes.trim().parse().map_err(std::io::Error::other)
}

/// The total memory in bytes.
#[cfg(not(target_os = "macos"))]
async fn memory() -> std::io::Result<u64> {
    let told = rustix::system::sysinfo();
    Ok(told.totalram * u64::from(told.mem_unit))
}
