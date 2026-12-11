use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub fn run(args: impl Iterator<Item = OsString>) -> io::Result<ExitStatus> {
    let args: Vec<_> = args.collect();
    if args.len() != 5 || args[1] != "-d" || args[3] != "-f" || unsafe { libc::geteuid() } == 0 {
        return Err(io::Error::other(
            "内核需要以普通用户身份启动，并使用工作台提供的配置。",
        ));
    }
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]).env_clear().stdin(Stdio::null());
    unsafe { command.pre_exec(|| Ok(())) };
    supervise(command.spawn()?, io::stdin().as_raw_fd())
}

fn supervise(mut child: Child, lifeline: RawFd) -> io::Result<ExitStatus> {
    let mut descriptor = libc::pollfd {
        fd: lifeline,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let ready = unsafe { libc::poll(&mut descriptor, 1, 150) };
        if ready > 0
            || (ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted)
        {
            break;
        }
    }
    unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill()?;
    child.wait()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn parent_eof_terminates_and_reaps_the_owned_child() {
        let (parent, lifeline) = UnixStream::pair().unwrap();
        let child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        drop(parent);
        let status = supervise(child, lifeline.as_raw_fd()).unwrap();
        assert_eq!(status.signal(), Some(libc::SIGTERM));
    }
}
