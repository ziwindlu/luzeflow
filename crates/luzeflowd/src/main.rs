use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use luzeflowd::{ControlPlane, ControlPlaneConfig, ControlPlaneError};

#[cfg(target_os = "macos")]
mod supervisor;

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--supervise-kernel")) {
        return match supervisor::run(std::env::args_os().skip(2)) {
            Ok(status) if status.success() => ExitCode::SUCCESS,
            Ok(_) => ExitCode::FAILURE,
            Err(error) => {
                eprintln!("Clash Meta 进程管理失败。{error}");
                ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(first), Some(second), None) = (args.next(), args.next(), args.next()) else {
        return Err("用法：luzeflowd <数据目录> <Clash Meta 内核路径> 或 luzeflowd --gateway-only <数据目录>".into());
    };
    let mut token = String::new();
    io::stdin().read_line(&mut token)?;
    let (parent_closed, shutdown) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut buffer = String::new();
        while matches!(input.read_line(&mut buffer), Ok(bytes) if bytes > 0) {
            buffer.clear();
        }
        let _ = parent_closed.send(());
    });

    let token = token.trim().to_owned();
    let plane = if first == "--gateway-only" {
        ControlPlane::bind_gateway(ControlPlaneConfig::new(PathBuf::from(second)), token).await
    } else {
        ControlPlane::bind_workbench(
            ControlPlaneConfig::new(PathBuf::from(first)),
            PathBuf::from(second),
            token,
        )
        .await
    }
    .map_err(|error| match error {
        ControlPlaneError::PortInUse => "本地控制面端口 9780 已被占用".to_owned(),
        other => other.to_string(),
    })?;

    let mut output = io::stdout().lock();
    output.write_all(b"ready\n")?;
    output.flush()?;
    drop(output);

    plane
        .serve_until(async {
            let _ = shutdown.await;
        })
        .await?;
    Ok(())
}
