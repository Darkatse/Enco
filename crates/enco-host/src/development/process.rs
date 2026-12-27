//! Running one build command and collecting its output.
//!
//! A build that is cancelled has stopped, with everything it started, before another operation may
//! change the plugin's files. Every build process gets the registered variables and runs under the
//! SDK's toolchain, which rustup must not install on the way: an install is a download the owner
//! decides on. Its output comes back with the secrets it was given masked.
use super::{CommonError, HostFault};
use crate::{environment::ChildEnvironment, process_group::ProcessGroup};
use std::process::ExitStatus;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};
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
) -> Result<Output, CommonError> {
    if cancel.is_cancelled() {
        return Err(CommonError::Cancelled);
    }
    let mut command = environment.command(program);
    configure(&mut command);
    command
        .env("RUSTUP_TOOLCHAIN", toolchain)
        .env("RUSTUP_AUTO_INSTALL", "0");
    let (mut build, stdout, stderr) = ProcessGroup::start(command).map_err(host)?;
    let (stdout, stderr) = (tokio::spawn(all(stdout)), tokio::spawn(all(stderr)));
    let status = tokio::select! {
        status = build.ended() => Some(status.map_err(host)?),
        () = cancel.cancelled() => {
            let killed = build.kill().await;
            killed.map_err(|error| host(format!("cannot stop the build: {error}")))?;
            None
        }
    };
    // The compilers write to the same pipes, so these end only once they are gone as well.
    let (stdout, stderr) = (stdout.await, stderr.await);
    let stdout = stdout.map_err(host)?.map_err(host)?;
    let stderr = stderr.map_err(host)?.map_err(host)?;
    let status = status.ok_or(CommonError::Cancelled)?;
    Ok(Output {
        status,
        stdout: environment.mask(&stdout).into_owned(),
        stderr: environment.mask(&stderr).into_owned(),
    })
}

/// Everything that comes on `pipe` until no process holds its other end.
async fn all(mut pipe: impl AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes).await?;
    Ok(bytes)
}

/// The build process is the host's own machinery; its failures are host failures.
fn host(error: impl std::fmt::Display) -> HostFault {
    HostFault::Other(error.to_string())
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
                scope: enco_core::Scope::Space,
                number: 1,
            },
        };
        let environment = ChildEnvironment::new(
            enco_core::Home::new("/home/enco".into()).unwrap(),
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
