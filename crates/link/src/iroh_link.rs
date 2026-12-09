//! The iroh link: QUIC datagrams for inputs and checks, one uni stream per snapshot.
//! Direct addresses only for now (LAN and loopback); the market's relay and
//! introductions come with Potluck's sharing code.

use crate::Link;
use bytes::Bytes;
use iroh::endpoint::{presets, Connection};
use iroh::{Endpoint, EndpointAddr, RelayMode, SecretKey};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub const ALPN: &[u8] = b"sunstill/1";
const MAX_SNAPSHOT: usize = 1 << 20;

pub struct IrohLink {
    out: tokio::sync::mpsc::UnboundedSender<(bool, Vec<u8>)>,
    inc: Receiver<Vec<u8>>,
    _rt: tokio::runtime::Runtime,
    pub key: String,
    pub addrs: Vec<String>,
}

async fn bind(accepting: bool) -> Result<Endpoint, String> {
    let mut b = Endpoint::builder(presets::Minimal).secret_key(SecretKey::generate()).relay_mode(RelayMode::Disabled);
    if accepting {
        b = b.alpns(vec![ALPN.to_vec()]);
    }
    b.bind().await.map_err(|e| e.to_string())
}

async fn pump(conn: Connection, mut out: tokio::sync::mpsc::UnboundedReceiver<(bool, Vec<u8>)>, inc: Sender<Vec<u8>>) {
    let (c1, i1) = (conn.clone(), inc.clone());
    let datagrams = tokio::spawn(async move {
        while let Ok(d) = c1.read_datagram().await {
            if i1.send(d.to_vec()).is_err() {
                return;
            }
        }
    });
    let (c2, i2) = (conn.clone(), inc.clone());
    let streams = tokio::spawn(async move {
        while let Ok(mut r) = c2.accept_uni().await {
            if let Ok(b) = r.read_to_end(MAX_SNAPSHOT).await {
                if i2.send(b).is_err() {
                    return;
                }
            }
        }
    });
    while let Some((reliable, bytes)) = out.recv().await {
        if reliable {
            if let Ok(mut s) = conn.open_uni().await {
                let _ = s.write_all(&bytes).await;
                let _ = s.finish();
            }
        } else {
            let _ = conn.send_datagram(Bytes::from(bytes));
        }
    }
    datagrams.abort();
    streams.abort();
}

impl IrohLink {
    fn start(accepting: bool, to: Option<EndpointAddr>) -> Result<IrohLink, String> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e| e.to_string())?;
        let ep = rt.block_on(bind(accepting))?;
        let key = ep.id().to_string();
        let addrs = ep.addr().ip_addrs().map(|a| a.to_string()).collect();
        let (out_tx, out_rx) = tokio::sync::mpsc::unbounded_channel();
        let (in_tx, in_rx) = channel();
        rt.spawn(async move {
            let conn = match to {
                Some(addr) => match tokio::time::timeout(Duration::from_secs(25), ep.connect(addr, ALPN)).await {
                    Ok(Ok(c)) => c,
                    _ => return,
                },
                None => match ep.accept().await {
                    Some(inc) => match inc.await {
                        Ok(c) if c.alpn() == ALPN => c,
                        _ => return,
                    },
                    None => return,
                },
            };
            pump(conn, out_rx, in_tx).await;
            ep.close().await;
        });
        Ok(IrohLink { out: out_tx, inc: in_rx, _rt: rt, key, addrs })
    }

    /// Waits for one friend. Share `key` and `addrs` with them.
    pub fn host() -> Result<IrohLink, String> {
        Self::start(true, None)
    }

    /// Dials a host by its key and a direct address ("ip:port").
    pub fn join(key: &str, addr: &str) -> Result<IrohLink, String> {
        let id: iroh::EndpointId = key.parse().map_err(|_| "that key isn't one".to_string())?;
        let ip: std::net::SocketAddr = addr.parse().map_err(|_| "that address isn't one".to_string())?;
        Self::start(false, Some(EndpointAddr::from_parts(id, [iroh::TransportAddr::Ip(ip)])))
    }
}

impl Link for IrohLink {
    fn send(&mut self, bytes: &[u8]) {
        let _ = self.out.send((false, bytes.to_vec()));
    }
    fn send_reliable(&mut self, bytes: &[u8]) {
        let _ = self.out.send((true, bytes.to_vec()));
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        self.inc.try_recv().ok()
    }
}
