use std::io;
use std::path::Path;

use tokio::net::UnixStream;

pub(super) struct Clients {
    uid: u32,
    daemon: [u8; 20],
    desktop: [u8; 20],
}

impl Clients {
    pub fn load(directory: &Path, uid: u32) -> Result<Self, String> {
        let text = std::fs::read_to_string(directory.join("clients"))
            .map_err(|_| "请重新安装网关助手以登记桌面程序。")?;
        let mut lines = text.lines();
        let daemon = lines.next().and_then(parse_hash);
        let desktop = lines.next().and_then(parse_hash);
        match (daemon, desktop, lines.next()) {
            (Some(daemon), Some(desktop), None) => Ok(Self {
                uid,
                daemon,
                desktop,
            }),
            _ => Err("网关助手的客户端签名记录无效。".into()),
        }
    }

    pub fn accepts(&self, stream: &UnixStream) -> bool {
        let Ok(peer) = stream.peer_cred() else {
            return false;
        };
        let Some(pid) = peer.pid().filter(|pid| *pid > 1) else {
            return false;
        };
        if peer.uid() != self.uid || code_hash(pid).ok() != Some(self.daemon) {
            return false;
        }
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let length = std::mem::size_of_val(&info) as libc::c_int;
        let count = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                std::ptr::from_mut(&mut info).cast(),
                length,
            )
        };
        count == length
            && info.pbi_uid == self.uid
            && info.pbi_ppid > 1
            && code_hash(info.pbi_ppid as i32).ok() == Some(self.desktop)
    }
}

fn parse_hash(text: &str) -> Option<[u8; 20]> {
    if text.len() != 40 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 20];
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(hash)
}

fn code_hash(pid: libc::pid_t) -> io::Result<[u8; 20]> {
    extern "C" {
        fn csops(
            pid: libc::pid_t,
            operation: u32,
            output: *mut libc::c_void,
            length: usize,
        ) -> libc::c_int;
    }
    const CS_OPS_CDHASH: u32 = 5;
    let mut hash = [0u8; 20];
    super::socket_result(unsafe {
        csops(pid, CS_OPS_CDHASH, hash.as_mut_ptr().cast(), hash.len())
    })?;
    Ok(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_pinned_macho_hash_format() {
        assert_eq!(parse_hash(&"ed".repeat(20)), Some([0xed; 20]));
        for invalid in ["", "1234", &"xx".repeat(20), &"é".repeat(20)] {
            assert_eq!(parse_hash(invalid), None);
        }
    }
}
