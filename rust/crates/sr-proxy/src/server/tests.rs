use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sr_core::clock::SystemClock;
use sr_core::scheduler::{LinkState, NicSpec, Settings, V6Mode};

use super::*;

/// "Links" are just names; dialing connects to the real target and records which link was used.
struct Fake {
    broken: Vec<String>,
    resolved: Vec<SocketAddr>,
    used: Mutex<HashMap<String, usize>>,
    dials: AtomicUsize,
}

impl Dialer for Fake {
    fn resolve(&self, _: &str, _: u16) -> io::Result<Vec<SocketAddr>> {
        if self.resolved.is_empty() {
            Err(io::Error::other("no dns in tests"))
        } else {
            Ok(self.resolved.clone())
        }
    }

    fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        self.dials.fetch_add(1, Ordering::Relaxed);
        if addr.is_ipv6() {
            return Err(io::Error::new(
                io::ErrorKind::NetworkUnreachable,
                "no v6 path",
            ));
        }
        if self.broken.iter().any(|b| b == link) {
            return Err(io::Error::new(
                io::ErrorKind::NetworkUnreachable,
                "link down",
            ));
        }
        *self.used.lock().unwrap().entry(link.into()).or_default() += 1;
        TcpStream::connect_timeout(&addr, timeout)
    }
}

fn echo_server() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            thread::spawn(move || {
                let mut b = [0u8; 4096];
                while let Ok(n) = s.read(&mut b) {
                    if n == 0 || s.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

fn nics(v6: bool) -> Vec<NicSpec> {
    ["linkA", "linkB"]
        .iter()
        .enumerate()
        .map(|(i, n)| NicSpec {
            name: (*n).into(),
            index: i as u32,
            ip4: Some(Ipv4Addr::new(10, 0, i as u8, 2).into()),
            ip6: v6.then(|| "2001:db8::2".parse().unwrap()),
            weight: 1.0,
            phone: false,
            usable: true,
        })
        .collect()
}

fn start(broken: &[&str]) -> (SocketAddr, Arc<Fake>, Arc<Mutex<Scheduler>>) {
    start_with(broken, vec![], false)
}

fn start_with(
    broken: &[&str],
    resolved: Vec<SocketAddr>,
    v6: bool,
) -> (SocketAddr, Arc<Fake>, Arc<Mutex<Scheduler>>) {
    let mut sched = Scheduler::new(
        Arc::new(SystemClock::new()),
        3,
        Settings {
            auto: false,
            v6: if v6 { V6Mode::On } else { V6Mode::Auto },
            ..Settings::default()
        },
    );
    sched.update(&nics(v6));
    for (id, f) in sched.probes_due() {
        sched.report_probe(id, f, true);
    }
    let sched = Arc::new(Mutex::new(sched));
    let fake = Arc::new(Fake {
        broken: broken.iter().map(|s| s.to_string()).collect(),
        resolved,
        used: Mutex::default(),
        dials: AtomicUsize::new(0),
    });
    let proxy = Arc::new(Proxy::new(
        sched.clone(),
        fake.clone(),
        // Windows retries a refused connect for about 2 s before reporting it.
        Duration::from_secs(if cfg!(windows) { 5 } else { 2 }),
    ));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    thread::spawn(move || proxy.serve(l));
    (addr, fake, sched)
}

/// Do a SOCKS5 CONNECT to `target` and return the stream plus the reply code.
fn connect_via(proxy: SocketAddr, target: SocketAddr) -> (TcpStream, u8) {
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut m = [0u8; 2];
    c.read_exact(&mut m).unwrap();
    assert_eq!(m, [5, 0]);
    let SocketAddr::V4(t) = target else { panic!() };
    let mut req = vec![5, 1, 0, 1];
    req.extend(t.ip().octets());
    req.extend(t.port().to_be_bytes());
    c.write_all(&req).unwrap();
    let mut r = [0u8; 10];
    c.read_exact(&mut r).unwrap();
    (c, r[1])
}

fn roundtrip(c: &mut TcpStream, msg: &[u8]) {
    c.write_all(msg).unwrap();
    let mut got = vec![0u8; msg.len()];
    c.read_exact(&mut got).unwrap();
    assert_eq!(got, msg);
}

#[test]
fn relays_data_and_uses_both_links() {
    let echo = echo_server();
    let (proxy, fake, _) = start(&[]);
    let mut conns: Vec<TcpStream> = (0..20)
        .map(|_| {
            let (c, code) = connect_via(proxy, echo);
            assert_eq!(code, socks5::REP_OK);
            c
        })
        .collect();
    for (i, c) in conns.iter_mut().enumerate() {
        roundtrip(c, format!("hello {i}").as_bytes());
    }
    let used = fake.used.lock().unwrap();
    assert_eq!(used.len(), 2, "{used:?}");
    assert_eq!(used.values().sum::<usize>(), 20);
    assert!(
        used.values().all(|&n| n == 10),
        "even spread with equal shares: {used:?}"
    );
}

#[test]
fn a_failing_link_is_skipped_and_connections_still_succeed() {
    let echo = echo_server();
    let (proxy, fake, sched) = start(&["linkA"]);
    for i in 0..6 {
        let (mut c, code) = connect_via(proxy, echo);
        assert_eq!(code, socks5::REP_OK);
        roundtrip(&mut c, format!("m{i}").as_bytes());
    }
    let used = fake.used.lock().unwrap();
    assert_eq!(used.get("linkB"), Some(&6));
    assert!(used.get("linkA").is_none());
    let snap = sched.lock().unwrap().snapshot();
    assert_eq!(
        snap.iter().find(|s| s.name == "linkA").unwrap().failed,
        1,
        "cooldown keeps new flows off it after one failure"
    );
}

#[test]
fn every_link_failing_returns_a_socks_error() {
    let echo = echo_server();
    let (proxy, _, _) = start(&["linkA", "linkB"]);
    let (_, code) = connect_via(proxy, echo);
    assert_eq!(code, socks5::REP_UNREACHABLE);
}

#[test]
fn a_refused_destination_is_answered_at_once_and_blames_no_link() {
    let closed = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let (proxy, fake, sched) = start(&[]);
    let (_, code) = connect_via(proxy, closed);
    assert_eq!(code, socks5::REP_REFUSED);
    assert_eq!(
        fake.dials.load(Ordering::Relaxed),
        1,
        "no retry on the other link"
    );
    let failed: u64 = sched
        .lock()
        .unwrap()
        .snapshot()
        .iter()
        .map(|s| s.failed)
        .sum();
    assert_eq!(failed, 0);
}

#[test]
fn flows_are_released_and_bytes_counted_after_close() {
    let echo = echo_server();
    let (proxy, _, sched) = start(&[]);
    {
        let (mut c, _) = connect_via(proxy, echo);
        roundtrip(&mut c, &[7u8; 1000]);
    }
    for _ in 0..50 {
        let snap = sched.lock().unwrap().snapshot();
        if snap.iter().all(|s| s.active == 0) {
            let moved: u64 = snap.iter().map(|s| s.bytes_in + s.bytes_out).sum();
            assert_eq!(moved, 2000);
            assert!(snap.iter().any(|s| s.state[0] == LinkState::Up));
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("flow never released");
}

#[test]
fn a_domain_that_cannot_resolve_is_unreachable() {
    let (proxy, _, _) = start(&[]);
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut m = [0u8; 2];
    c.read_exact(&mut m).unwrap();
    let mut req = vec![5, 1, 0, 3, 7];
    req.extend(b"nope.zz");
    req.extend([0, 80]);
    c.write_all(&req).unwrap();
    let mut r = [0u8; 10];
    c.read_exact(&mut r).unwrap();
    assert_eq!(r[1], socks5::REP_UNREACHABLE);
}

fn http_connect(proxy: SocketAddr, target: &str) -> (TcpStream, String) {
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes())
        .unwrap();
    let head = http::read_head(&mut c).unwrap();
    (c, head.lines().next().unwrap().to_owned())
}

#[test]
fn http_connect_tunnels_data_over_the_same_port() {
    let echo = echo_server();
    let (proxy, fake, _) = start(&[]);
    let (mut c, status) = http_connect(proxy, &echo.to_string());
    assert_eq!(status, "HTTP/1.1 200 Connection Established");
    roundtrip(&mut c, b"through connect");
    assert_eq!(fake.used.lock().unwrap().values().sum::<usize>(), 1);
}

#[test]
fn http_connect_failure_is_a_502() {
    let echo = echo_server();
    let (proxy, _, _) = start(&["linkA", "linkB"]);
    assert!(http_connect(proxy, &echo.to_string()).1.contains("502"));
}

/// A tiny web server that answers every request with the request head it received.
fn head_echo_server() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let head = http::read_head(&mut s).unwrap_or_default();
            let _ = s.write_all(http::response("200 OK", "text/plain", &head).as_bytes());
        }
    });
    addr
}

#[test]
fn plain_http_is_forwarded_to_the_origin() {
    let origin = head_echo_server();
    let (proxy, fake, _) = start(&[]);
    let mut c = TcpStream::connect(proxy).unwrap();
    let req = format!(
        "GET http://{origin}/hello?x=1 HTTP/1.1\r\nHost: {origin}\r\nProxy-Connection: keep-alive\r\n\r\n"
    );
    c.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 200 OK"), "{out}");
    assert!(out.contains("GET /hello?x=1 HTTP/1.1\r\n"), "{out}");
    assert!(out.contains("Connection: close\r\n"), "{out}");
    assert!(!out.contains("Proxy-Connection"), "{out}");
    assert_eq!(fake.used.lock().unwrap().values().sum::<usize>(), 1);
}

#[test]
fn other_requests_get_a_clear_501() {
    let (proxy, _, _) = start(&[]);
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(b"GET /index.html HTTP/1.1\r\n\r\n").unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 501"), "{out}");
}

#[test]
fn stats_endpoint_reports_links_and_bytes() {
    let echo = echo_server();
    let (proxy, _, _) = start(&[]);
    {
        let (mut c, _) = connect_via(proxy, echo);
        roundtrip(&mut c, &[1u8; 500]);
    }
    thread::sleep(Duration::from_millis(200));
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(b"GET /stats HTTP/1.1\r\n\r\n").unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    let body: serde_json::Value =
        serde_json::from_str(out.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    let links = body["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    let moved: u64 = links
        .iter()
        .map(|l| l["bytes_in"].as_u64().unwrap() + l["bytes_out"].as_u64().unwrap())
        .sum();
    assert_eq!(moved, 1000);
}

#[test]
fn a_dead_ipv6_path_falls_back_to_ipv4() {
    let echo = echo_server();
    let dual = vec!["[2001:db8::99]:443".parse().unwrap(), echo];
    let (proxy, fake, _) = start_with(&[], dual, true);
    let mut c = TcpStream::connect(proxy).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut m = [0u8; 2];
    c.read_exact(&mut m).unwrap();
    let mut req = vec![5, 1, 0, 3, 8];
    req.extend(b"dual.zzz");
    req.extend([1, 0xBB]);
    c.write_all(&req).unwrap();
    let mut r = [0u8; 10];
    c.read_exact(&mut r).unwrap();
    assert_eq!(r[1], socks5::REP_OK);
    roundtrip(&mut c, b"v4 after v6 failed");
    assert_eq!(fake.used.lock().unwrap().values().sum::<usize>(), 1);
}

#[test]
fn serve_until_relays_and_then_stops() {
    let sched = Arc::new(Mutex::new(Scheduler::new(
        Arc::new(SystemClock::new()),
        3,
        Settings::default(),
    )));
    let fake = Arc::new(Fake {
        broken: vec![],
        resolved: vec![],
        used: Mutex::default(),
        dials: AtomicUsize::new(0),
    });
    let proxy = Arc::new(Proxy::new(sched, fake, Duration::from_secs(1)));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let server = thread::spawn(move || proxy.serve_until(l, &flag));
    // It accepts: a stats request gets an answer.
    let mut c = TcpStream::connect(addr).unwrap();
    c.write_all(b"GET /stats HTTP/1.1\r\n\r\n").unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    assert!(out.contains("\"links\""), "{out}");
    stop.store(true, Ordering::Relaxed);
    wake(addr);
    server.join().unwrap();
}
