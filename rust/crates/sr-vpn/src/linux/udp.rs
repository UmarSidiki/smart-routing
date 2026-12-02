//! One UDP association (an app address and a remote address): pick a link, then relay datagrams
//! both ways until the association goes quiet.

use std::collections::HashSet;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use ipstack::IpStackUdpStream;
use sr_core::family::Family;
use sr_core::limits::Direction;
use sr_core::scheduler::{Lease, SlotId};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UdpSocket;

use super::{lock, pace, record, release, rule_for};
use crate::{AppChoice, Options};

const IDLE: Duration = Duration::from_secs(60);
const IDLE_DNS: Duration = Duration::from_secs(30);

pub async fn flow(mut app: IpStackUdpStream, options: Arc<Options>) {
    let remote = app.peer_addr();
    let app_port = app.local_addr().port();
    let rule = rule_for(&options, true, app_port, remote).await;
    let Some((lease, link, socket)) = pick(&options, remote, app_port, rule.as_ref()) else {
        return;
    };
    // DNS, NTP, QUIC (web pages) and mDNS are not games; only other UDP pins an app for game mode.
    let game_like = !matches!(remote.port(), 53 | 123 | 443 | 5353);
    if game_like {
        lock(&options.scheduler).track_udp(lease.slot, app_port);
    }
    let idle = if remote.port() == 53 { IDLE_DNS } else { IDLE };
    let timer = tokio::time::sleep(idle);
    tokio::pin!(timer);
    let mut up = vec![0u8; 64 << 10];
    let mut down = vec![0u8; 64 << 10];
    loop {
        tokio::select! {
            () = &mut timer => break,
            read = app.read(&mut up) => match read {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pace(&options.scheduler, &link, rule.as_ref(), Direction::Up, n).await;
                    if socket.send(&up[..n]).await.is_err() {
                        break;
                    }
                    record(&options.scheduler, lease, Direction::Up, n);
                    timer.as_mut().reset(tokio::time::Instant::now() + idle);
                }
            },
            read = socket.recv(&mut down) => match read {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pace(&options.scheduler, &link, rule.as_ref(), Direction::Down, n).await;
                    if app.write_all(&down[..n]).await.is_err() {
                        break;
                    }
                    record(&options.scheduler, lease, Direction::Down, n);
                    timer.as_mut().reset(tokio::time::Instant::now() + idle);
                }
            },
        }
    }
    if game_like {
        lock(&options.scheduler).untrack_udp(app_port);
    }
    release(&options.scheduler, lease);
}

/// A link with an adapter of its own. A proxy slot cannot carry UDP (a socket without an adapter
/// would follow the routes straight back into this adapter), so it is skipped; on route mode's
/// phone adapter that means UDP leaves through a direct link.
fn pick(
    options: &Options,
    remote: SocketAddr,
    app_port: u16,
    rule: Option<&AppChoice>,
) -> Option<(Lease, String, UdpSocket)> {
    let family = Family::of(&remote.ip());
    let (allowed, backup): (Option<HashSet<String>>, Option<&str>) =
        match (&options.forced_link, rule) {
            (None, Some(r)) if !r.allowed.is_empty() => (
                Some(r.allowed.iter().cloned().collect()),
                r.backup.as_deref(),
            ),
            _ => (None, None),
        };
    let mut skip: Vec<SlotId> = Vec::new();
    loop {
        let (lease, link) = {
            let mut sched = lock(&options.scheduler);
            let lease =
                sched.acquire_app(family, &skip, Some(app_port), allowed.as_ref(), backup)?;
            match sched.slot_name(lease.slot) {
                Some(link) => (lease, link),
                None => {
                    sched.release(lease);
                    return None;
                }
            }
        };
        if let Some(index) = (options.index_of)(&link) {
            if let Ok(socket) = bind(index, remote) {
                return Some((lease, link, socket));
            }
        }
        release(&options.scheduler, lease);
        skip.push(lease.slot);
    }
}

fn bind(index: u32, remote: SocketAddr) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(
        Domain::for_address(remote),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    let index = NonZeroU32::new(index);
    let any = if remote.is_ipv4() {
        socket.bind_device_by_index_v4(index)?;
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))
    } else {
        socket.bind_device_by_index_v6(index)?;
        SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))
    };
    socket.bind(&any.into())?;
    socket.connect(&remote.into())?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}
