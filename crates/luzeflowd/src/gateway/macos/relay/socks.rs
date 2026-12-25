use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

pub(super) fn udp_header(target: SocketAddrV4) -> [u8; 10] {
    let mut frame = [0; 10];
    frame[3] = 1;
    frame[4..8].copy_from_slice(&target.ip().octets());
    frame[8..].copy_from_slice(&target.port().to_be_bytes());
    frame
}

pub(super) async fn handshake(port: u16) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    stream.write_all(&[5, 1, 0]).await?;
    if stream.read_u16().await? != 0x0500 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(stream)
}

// A UDP association lives for the lifetime of the returned control stream.
pub(super) async fn open(port: u16, target: Option<SocketAddrV4>) -> io::Result<(TcpStream, u16)> {
    let mut stream = handshake(port).await?;
    let mut request = udp_header(target.unwrap_or(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)));
    request[0] = 5;
    request[1] = if target.is_some() { 1 } else { 3 };
    stream.write_all(&request).await?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    if header[..3] != [5, 0, 0] {
        return Err(io::ErrorKind::ConnectionRefused.into());
    }
    let length = match header[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await?),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    let mut address = [0; 255];
    stream.read_exact(&mut address[..length]).await?;
    let relay_port = stream.read_u16().await?;
    if target.is_none() && relay_port == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((stream, relay_port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    #[tokio::test]
    async fn local_socks_receives_original_destination_and_udp_association() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let worker = tokio::spawn(async move {
            for expected in [
                [5, 1, 0, 1, 100, 90, 10, 20, 0, 22],
                [5, 3, 0, 1, 0, 0, 0, 0, 0, 0],
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut hello = [0; 3];
                stream.read_exact(&mut hello).await.unwrap();
                assert_eq!(hello, [5, 1, 0]);
                stream.write_all(&[5, 0]).await.unwrap();
                let mut frame = [0; 10];
                stream.read_exact(&mut frame).await.unwrap();
                assert_eq!(frame, expected);
                stream
                    .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0x1e, 0xd2])
                    .await
                    .unwrap();
            }
        });
        let target = "100.90.10.20:22".parse().unwrap();
        open(port, Some(target)).await.unwrap();
        assert_eq!(open(port, None).await.unwrap().1, 7890);
        worker.await.unwrap();
    }
}
