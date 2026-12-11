use std::process::ExitCode;

#[cfg(target_os = "macos")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match luzeflowd::run_helper().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() -> ExitCode {
    eprintln!("Luzeflow Gateway requires macOS.");
    ExitCode::FAILURE
}
