use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::num::NonZeroU32;
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};

fn socket(addr: SocketAddr) -> io::Result<Socket> {
    Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))
}

/// Connect and turn the socket into a stream. macOS can report a connect as failed ("no error
/// set after POLLHUP") when the far end accepted and closed at once; a socket that has a peer
/// did connect, and the closed connection shows up as end-of-file on the first read.
fn connect(socket: Socket, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    if let Err(e) = socket.connect_timeout(&addr.into(), timeout) {
        if socket.peer_addr().is_err() {
            return Err(e);
        }
    }
    socket.set_tcp_nodelay(true)?;
    Ok(socket.into())
}

/// Connect out of the interface with this index (`SO_BINDTODEVICE` / `IP_BOUND_IF`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn dial_via_index(index: u32, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let socket = socket(addr)?;
    let index = NonZeroU32::new(index);
    if addr.is_ipv4() {
        socket.bind_device_by_index_v4(index)?;
    } else {
        socket.bind_device_by_index_v6(index)?;
    }
    connect(socket, addr, timeout)
}

/// Connect from a link's own address. This is the portable fallback and the Windows method:
/// the OS picks the route that owns that source address.
pub fn dial_from_ip(local: IpAddr, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let socket = socket(addr)?;
    socket.bind(&SocketAddr::new(local, 0).into())?;
    connect(socket, addr, timeout)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    fn server() -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let _ = s.write_all(b"hi");
            }
        });
        addr
    }

    fn read_hi(mut s: TcpStream) {
        let mut b = [0u8; 2];
        s.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"hi");
    }

    #[test]
    fn dials_from_a_local_address() {
        let addr = server();
        let s = dial_from_ip("127.0.0.1".parse().unwrap(), addr, Duration::from_secs(2)).unwrap();
        assert_eq!(s.local_addr().unwrap().ip().to_string(), "127.0.0.1");
        read_hi(s);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dials_via_the_loopback_index() {
        read_hi(dial_via_index(1, server(), Duration::from_secs(2)).unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_bad_index_is_an_error_not_a_hang() {
        assert!(dial_via_index(999_999, server(), Duration::from_secs(2)).is_err());
    }
}
