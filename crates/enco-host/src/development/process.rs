//! Running one build command in its own process group and collecting its output.
//!
//! A build owns its process group and waits for it to stop before another operation may change
//! the plugin's files. Every build process gets the registered variables and runs under the SDK's
//! toolchain, which rustup must not install on the way: an install is a download the owner
//! decides on. Its output comes back with the secrets it was given masked.
use super::DevelopmentError;
use crate::environment::ChildEnvironment;
use std::{
    os::unix::process::CommandExt,
    process::{ExitStatus, Stdio},
};
use tokio::{io::AsyncReadExt, process::Command};
use tokio_util::sync::CancellationToken;

pub(super) struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Run `program` to its end with `environment`; `configure` gives it its directory and
/// arguments.
///
/// What `configure` sets outranks the registered variables, and the toolchain outranks both.
pub(super) async fn run(
    program: &str,
    configure: impl FnOnce(&mut Command),
    environment: &ChildEnvironment,
    toolchain: &str,
    cancel: &CancellationToken,
) -> Result<Output, DevelopmentError> {
    if cancel.is_cancelled() {
        return Err(DevelopmentError::Cancelled);
    }
    let mut command = environment.command(program);
    configure(&mut command);
    command.as_std_mut().process_group(0);
    let mut child = command
        .env("RUSTUP_TOOLCHAIN", toolchain)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(host)?;
    let pid = child
        .id()
        .ok_or_else(|| DevelopmentError::Host("build process has no PID".into()))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| DevelopmentError::Host("build stdout is not piped".into()))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| DevelopmentError::Host("build stderr is not piped".into()))?;
    let stdout = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(bytes)
    });
    let stderr = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(bytes)
    });
    let (status, cancelled) = tokio::select! {
        status = child.wait() => (status.map_err(host)?, false),
        _ = cancel.cancelled() => {
            let killed = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{pid}")]).output().await.map_err(host)?;
            if !killed.status.success() && child.try_wait().map_err(host)?.is_none() {
                return Err(DevelopmentError::Host(format!("cannot stop build group {pid}: {}", String::from_utf8_lossy(&killed.stderr))));
            }
            (child.wait().await.map_err(host)?, true)
        }
    };
    let stdout = stdout.await;
    let stderr = stderr.await;
    let stdout = stdout.map_err(host)?.map_err(host)?;
    let stderr = stderr.map_err(host)?.map_err(host)?;
    if cancelled {
        return Err(DevelopmentError::Cancelled);
    }
    Ok(Output {
        status,
        stdout: environment.mask(&stdout).into_owned(),
        stderr: environment.mask(&stderr).into_owned(),
    })
}

/// The build process is the host's own machinery; its failures are host failures.
fn host(error: impl std::fmt::Display) -> DevelopmentError {
    DevelopmentError::Host(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use enco_core::Scope;
    use enco_kernel::{Environment, OpenSecret, SecretValue, SecretVersion};
    use std::sync::Arc;

    #[tokio::test]
    async fn the_command_outranks_the_registered_variables_and_the_toolchain_outranks_both() {
        let registered = serde_json::json!({ "env": {
            "ENCO_TEST_REGISTERED": "registered",
            "ENCO_TEST_FIXED": "registered",
            "RUSTUP_TOOLCHAIN": "registered",
            "ENCO_TEST_TOKEN": { "secret": "token" },
        } });
        let secret = OpenSecret {
            value: SecretValue::new("given-token".into()).unwrap(),
            version: SecretVersion {
                scope: enco_core::SecretScope::Space,
                number: 1,
            },
        };
        let environment = ChildEnvironment::new(
            Arc::new(Environment::from_document(&registered, Scope::Space).unwrap()),
            Arc::new([("token".parse().unwrap(), secret)].into_iter().collect()),
        );
        let script = r#"printf '%s|%s|%s|%s' "$ENCO_TEST_REGISTERED" "$ENCO_TEST_FIXED" "$RUSTUP_TOOLCHAIN" "$ENCO_TEST_TOKEN"; printf '%s' "$ENCO_TEST_TOKEN" >&2"#;
        let output = run(
            "/bin/sh",
            |command| {
                command
                    .args(["-c", script])
                    .env("ENCO_TEST_FIXED", "fixed by the host");
            },
            &environment,
            "pinned",
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        // The secret the process was given comes back by its name, on either stream.
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "registered|fixed by the host|pinned|[redacted:token]"
        );
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "[redacted:token]"
        );
    }
}
