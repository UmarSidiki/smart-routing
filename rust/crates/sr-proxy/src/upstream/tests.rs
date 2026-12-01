use std::net::TcpListener;
use std::thread;

use super::*;

const T: Duration = Duration::from_secs(2);

fn echo(mut s: TcpStream) {
    let mut b = [0u8; 256];
    while let Ok(n) = s.read(&mut b) {
        if n == 0 || s.write_all(&b[..n]).is_err() {
            break;
        }
    }
}

/// Fake SOCKS5 phone: optional login, then echoes. Returns its address and the target it was asked for.
fn fake_socks(
    login: Option<(&'static str, &'static str)>,
    refuse: bool,
) -> (SocketAddr, std::sync::mpsc::Receiver<SocketAddr>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let Ok((mut s, _)) = l.accept() else { return };
        let mut g = [0u8; 2];
        s.read_exact(&mut g).unwrap();
        let mut methods = vec![0u8; g[1] as usize];
        s.read_exact(&mut methods).unwrap();
        if let Some((u, p)) = login {
            s.write_all(&[5, 2]).unwrap();
            let mut h = [0u8; 2];
            s.read_exact(&mut h).unwrap();
            let mut user = vec![0u8; h[1] as usize];
            s.read_exact(&mut user).unwrap();
            let mut pl = [0u8; 1];
            s.read_exact(&mut pl).unwrap();
            let mut pass = vec![0u8; pl[0] as usize];
            s.read_exact(&mut pass).unwrap();
            let ok = user == u.as_bytes() && pass == p.as_bytes();
            s.write_all(&[1, u8::from(!ok)]).unwrap();
            if !ok {
                return;
            }
        } else {
            s.write_all(&[5, 0]).unwrap();
        }
        let mut r = [0u8; 10];
        s.read_exact(&mut r).unwrap();
        let ip = std::net::Ipv4Addr::new(r[4], r[5], r[6], r[7]);
        let _ = tx.send(SocketAddr::new(ip.into(), u16::from_be_bytes([r[8], r[9]])));
        s.write_all(&[5, if refuse { 5 } else { 0 }, 0, 1, 0, 0, 0, 0, 0, 0])
            .unwrap();
        if !refuse {
            echo(s);
        }
    });
    (addr, rx)
}

fn fake_http(
    expect_auth: Option<&'static str>,
    status: &'static str,
) -> (SocketAddr, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let Ok((mut s, _)) = l.accept() else { return };
        let head = http::read_head(&mut s).unwrap();
        let authed =
            expect_auth.is_none_or(|a| head.contains(&format!("Proxy-Authorization: Basic {a}")));
        let _ = tx.send(head.lines().next().unwrap().to_owned());
        let code = if authed {
            status
        } else {
            "407 Proxy Authentication Required"
        };
        s.write_all(format!("HTTP/1.1 {code}\r\n\r\n").as_bytes())
            .unwrap();
        if authed && status.starts_with("200") {
            echo(s);
        }
    });
    (addr, rx)
}

fn up(kind: ProxyKind, addr: SocketAddr, auth: Option<(&str, &str)>) -> Upstream {
    Upstream {
        name: "phone".into(),
        kind,
        addr,
        auth: auth.map(|(u, p)| (u.into(), p.into())),
        via: None,
    }
}

fn assert_echo(mut s: TcpStream) {
    s.write_all(b"ping").unwrap();
    let mut b = [0u8; 4];
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"ping");
}

#[test]
fn socks5_without_login_passes_the_target_and_relays() {
    let (addr, seen) = fake_socks(None, false);
    let s = connect(
        &up(ProxyKind::Socks5, addr, None),
        "93.184.216.34:443".parse().unwrap(),
        T,
    )
    .unwrap();
    assert_eq!(seen.recv().unwrap(), "93.184.216.34:443".parse().unwrap());
    assert_echo(s);
}

#[test]
fn socks5_login_works_and_a_wrong_password_is_an_error() {
    let (addr, _) = fake_socks(Some(("me", "secret")), false);
    assert_echo(
        connect(
            &up(ProxyKind::Socks5, addr, Some(("me", "secret"))),
            "1.2.3.4:80".parse().unwrap(),
            T,
        )
        .unwrap(),
    );
    let (addr, _) = fake_socks(Some(("me", "secret")), false);
    let err = connect(
        &up(ProxyKind::Socks5, addr, Some(("me", "nope"))),
        "1.2.3.4:80".parse().unwrap(),
        T,
    )
    .unwrap_err();
    assert!(err.to_string().contains("username or password"), "{err}");
    assert_ne!(
        err.kind(),
        std::io::ErrorKind::ConnectionRefused,
        "a login problem is the link's fault, not the site's answer"
    );
}

#[test]
fn socks5_refusal_is_an_error() {
    let (addr, _) = fake_socks(None, true);
    let err = connect(
        &up(ProxyKind::Socks5, addr, None),
        "1.2.3.4:80".parse().unwrap(),
        T,
    )
    .unwrap_err();
    assert!(err.to_string().contains("code 5"), "{err}");
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
}

#[test]
fn a_proxy_that_is_not_listening_is_a_link_problem() {
    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let err = connect(
        &up(ProxyKind::Socks5, dead, None),
        "1.2.3.4:80".parse().unwrap(),
        T,
    )
    .unwrap_err();
    assert_ne!(err.kind(), std::io::ErrorKind::ConnectionRefused);
    assert!(err.to_string().contains("did not answer"), "{err}");
}

#[test]
fn http_connect_sends_target_and_basic_auth() {
    let token = base64::engine::general_purpose::STANDARD.encode("u:p");
    let token: &'static str = Box::leak(token.into_boxed_str());
    let (addr, seen) = fake_http(Some(token), "200 Connection Established");
    let s = connect(
        &up(ProxyKind::Http, addr, Some(("u", "p"))),
        "5.6.7.8:443".parse().unwrap(),
        T,
    )
    .unwrap();
    assert_eq!(seen.recv().unwrap(), "CONNECT 5.6.7.8:443 HTTP/1.1");
    assert_echo(s);
}

#[test]
fn http_407_and_5xx_are_errors() {
    let (addr, _) = fake_http(Some("x"), "200 OK");
    assert!(connect(
        &up(ProxyKind::Http, addr, None),
        "1.1.1.1:1".parse().unwrap(),
        T
    )
    .unwrap_err()
    .to_string()
    .contains("407"));
    let (addr, _) = fake_http(None, "502 Bad Gateway");
    assert!(connect(
        &up(ProxyKind::Http, addr, None),
        "1.1.1.1:1".parse().unwrap(),
        T
    )
    .is_err());
}

#[test]
fn an_unreachable_proxy_fails_the_probe() {
    let dead: SocketAddr = "127.0.0.1:1".parse().unwrap();
    assert!(!probe(
        &up(ProxyKind::Socks5, dead, None),
        Duration::from_millis(300)
    ));
}

#[test]
fn a_working_proxy_passes_the_probe() {
    let (addr, _) = fake_socks(None, false);
    assert!(probe(&up(ProxyKind::Socks5, addr, None), T));
}
