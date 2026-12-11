use std::io;
use std::mem::{size_of, size_of_val, zeroed};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::fd::{AsRawFd, RawFd};
use std::ptr;

use tokio::io::Interest;
use tokio::net::UdpSocket;

use super::socket_result;

pub(super) fn receive_interface(fd: RawFd) -> io::Result<()> {
    let enabled: libc::c_int = 1;
    socket_result(unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            libc::IP_PKTINFO,
            ptr::from_ref(&enabled).cast(),
            size_of_val(&enabled) as libc::socklen_t,
        )
    })
    .map(|_| ())
}

pub(super) async fn receive(
    socket: &UdpSocket,
    buffer: &mut [u8],
    expected_index: u32,
) -> io::Result<Option<(usize, SocketAddrV4)>> {
    socket
        .async_io(Interest::READABLE, || {
            let mut address: libc::sockaddr_in = unsafe { zeroed() };
            let mut vector = libc::iovec {
                iov_base: buffer.as_mut_ptr().cast(),
                iov_len: buffer.len(),
            };
            let mut control = [0usize; 16];
            let mut message: libc::msghdr = unsafe { zeroed() };
            message.msg_name = ptr::from_mut(&mut address).cast();
            message.msg_namelen = size_of_val(&address) as libc::socklen_t;
            message.msg_iov = &mut vector;
            message.msg_iovlen = 1;
            message.msg_control = control.as_mut_ptr().cast();
            message.msg_controllen = size_of_val(&control) as libc::socklen_t;
            let count = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut message, 0) };
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            if message.msg_flags & (libc::MSG_CTRUNC | libc::MSG_TRUNC) != 0
                || i32::from(address.sin_family) != libc::AF_INET
            {
                return Ok(None);
            }
            let mut header = unsafe { libc::CMSG_FIRSTHDR(&message) };
            while !header.is_null() {
                let expected_length =
                    unsafe { libc::CMSG_LEN(size_of::<libc::in_pktinfo>() as u32) };
                let matching = unsafe {
                    (*header).cmsg_level == libc::IPPROTO_IP
                        && (*header).cmsg_type == libc::IP_PKTINFO
                        && (*header).cmsg_len >= expected_length
                };
                if matching {
                    let packet = unsafe {
                        libc::CMSG_DATA(header)
                            .cast::<libc::in_pktinfo>()
                            .read_unaligned()
                    };
                    if packet.ipi_ifindex == expected_index {
                        let ip = Ipv4Addr::from(address.sin_addr.s_addr.to_ne_bytes());
                        return Ok(Some((
                            count as usize,
                            SocketAddrV4::new(ip, u16::from_be(address.sin_port)),
                        )));
                    }
                    return Ok(None);
                }
                header = unsafe { libc::CMSG_NXTHDR(&message, header) };
            }
            Ok(None)
        })
        .await
}

pub(super) async fn send(
    socket: &UdpSocket,
    data: &[u8],
    source: Ipv4Addr,
    target: SocketAddrV4,
) -> io::Result<usize> {
    socket
        .async_io(Interest::WRITABLE, || {
            let mut address = libc::sockaddr_in {
                sin_family: libc::AF_INET as u8,
                sin_len: size_of::<libc::sockaddr_in>() as u8,
                sin_addr: libc::in_addr {
                    s_addr: u32::from_ne_bytes(target.ip().octets()),
                },
                sin_port: target.port().to_be(),
                sin_zero: [0; 8],
            };
            let mut vector = libc::iovec {
                iov_base: data.as_ptr().cast_mut().cast(),
                iov_len: data.len(),
            };
            let mut control = [0usize; 16];
            let mut message: libc::msghdr = unsafe { zeroed() };
            message.msg_name = ptr::from_mut(&mut address).cast();
            message.msg_namelen = size_of_val(&address) as libc::socklen_t;
            message.msg_iov = &mut vector;
            message.msg_iovlen = 1;
            message.msg_control = control.as_mut_ptr().cast();
            let length = size_of::<libc::in_pktinfo>() as u32;
            message.msg_controllen = unsafe { libc::CMSG_SPACE(length) };
            let mut info: libc::in_pktinfo = unsafe { zeroed() };
            info.ipi_spec_dst.s_addr = u32::from_ne_bytes(source.octets());
            let count = unsafe {
                let header = libc::CMSG_FIRSTHDR(&message);
                (*header).cmsg_level = libc::IPPROTO_IP;
                (*header).cmsg_type = libc::IP_PKTINFO;
                (*header).cmsg_len = libc::CMSG_LEN(length);
                libc::CMSG_DATA(header)
                    .cast::<libc::in_pktinfo>()
                    .write_unaligned(info);
                libc::sendmsg(socket.as_raw_fd(), &message, 0)
            };
            usize::try_from(count).map_err(|_| io::Error::last_os_error())
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::time::Duration;

    #[tokio::test]
    async fn datagrams_require_the_selected_ingress_and_use_requested_source() {
        let rx = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let tx = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.unwrap();
        receive_interface(rx.as_raw_fd()).unwrap();
        let SocketAddr::V4(target) = rx.local_addr().unwrap() else {
            unreachable!()
        };
        let index = super::super::interface_index("lo0").unwrap();
        super::super::bind_interface(tx.as_raw_fd(), index).unwrap();
        for (expected, accepted) in [(index + 10000, false), (index, true)] {
            send(&tx, b"gateway", Ipv4Addr::LOCALHOST, target)
                .await
                .unwrap();
            let mut packet = [0; 20];
            let result =
                tokio::time::timeout(Duration::from_secs(2), receive(&rx, &mut packet, expected))
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(result.is_some(), accepted);
            if let Some((count, source)) = result {
                assert_eq!(*source.ip(), Ipv4Addr::LOCALHOST);
                assert_eq!(source.port(), tx.local_addr().unwrap().port());
                assert_eq!(&packet[..count], b"gateway");
            }
        }
    }
}
