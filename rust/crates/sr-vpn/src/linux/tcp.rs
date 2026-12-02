//! One app TCP connection: find its rule, connect over the chosen link, relay both ways.

use std::io;
use std::sync::Arc;

use ipstack::IpStackTcpStream;
use sr_core::limits::Direction;
use sr_core::scheduler::Lease;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use super::dial::{self, Choice};
use super::{pace, record, release, rule_for};
use crate::{AppChoice, Options};

const BUFFER: usize = 64 << 10;

pub async fn flow(app: IpStackTcpStream, options: Arc<Options>) {
    let remote = app.peer_addr();
    let app_port = app.local_addr().port();
    let rule = rule_for(&options, false, app_port, remote).await;
    let choice = Choice::new(&options, rule.as_ref(), app_port);
    let Some((lease, link, stream)) = dial::connect(&options, remote, &choice).await else {
        if let Some(rule) = rule.as_ref().filter(|r| !r.allowed.is_empty()) {
            (options.log)(&format!(
                "{} is set to use only {}, which cannot connect now",
                rule.name,
                rule.allowed.join(", ")
            ));
        }
        // Dropping the app side resets its connection, so the app fails fast.
        return;
    };
    match net_stream(stream) {
        Ok(net) => {
            let ctx = Ctx {
                options: &options,
                lease,
                link: &link,
                rule: rule.as_ref(),
            };
            relay(app, net, &ctx).await;
        }
        Err(e) => (options.log)(&format!("cannot use the connection over {link}: {e}")),
    }
    release(&options.scheduler, lease);
}

fn net_stream(stream: std::net::TcpStream) -> io::Result<TcpStream> {
    stream.set_nonblocking(true)?;
    let _ = stream.set_nodelay(true);
    TcpStream::from_std(stream)
}

struct Ctx<'a> {
    options: &'a Arc<Options>,
    lease: Lease,
    link: &'a str,
    rule: Option<&'a AppChoice>,
}

/// Both directions run independently. When one side has sent everything, its end is passed on
/// (a half-close) and the other direction keeps going: an app that closes its sending side after
/// a request still gets the whole reply. An error on either side ends both.
async fn relay(app: IpStackTcpStream, net: TcpStream, ctx: &Ctx<'_>) {
    let (app_rd, app_wr) = tokio::io::split(app);
    let (net_rd, net_wr) = net.into_split();
    let up = copy(app_rd, net_wr, ctx, Direction::Up);
    let down = copy(net_rd, app_wr, ctx, Direction::Down);
    tokio::pin!(up, down);
    let (mut up_done, mut down_done) = (false, false);
    while !(up_done && down_done) {
        tokio::select! {
            r = &mut up, if !up_done => match r {
                Ok(()) => up_done = true,
                Err(_) => return,
            },
            r = &mut down, if !down_done => match r {
                Ok(()) => down_done = true,
                Err(_) => return,
            },
        }
    }
}

async fn copy<R, W>(mut from: R, mut to: W, ctx: &Ctx<'_>, dir: Direction) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; BUFFER];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        pace(&ctx.options.scheduler, ctx.link, ctx.rule, dir, n).await;
        to.write_all(&buf[..n]).await?;
        record(&ctx.options.scheduler, ctx.lease, dir, n);
    }
    to.shutdown().await
}
