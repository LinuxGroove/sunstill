//! The seam between the netcode and the wire. `Peer` makes and takes byte packets;
//! a `Link` moves them. Inputs and checks are small and can be lost (they repeat),
//! so they go as datagrams; snapshots are big and must arrive, so a real transport
//! sends them on a stream (`Link::send_reliable`). The iroh link (QUIC datagrams plus
//! one stream) implements this trait in the game; `UdpLink` here is for tests and LAN.

#[cfg(feature = "iroh")]
pub mod iroh_link;

use std::net::{SocketAddr, UdpSocket};
use sunstill_sim::net::Peer;
use sunstill_sim::world::Input;

pub trait Link {
    /// Best effort, may be lost or reordered.
    fn send(&mut self, bytes: &[u8]);
    /// Must arrive, in order, for big packets (snapshots).
    fn send_reliable(&mut self, bytes: &[u8]) {
        self.send(bytes)
    }
    /// The next packet that has arrived, if any.
    fn recv(&mut self) -> Option<Vec<u8>>;
}

/// Packets above this go the reliable way.
pub const DATAGRAM_MAX: usize = 1200;

pub struct UdpLink {
    sock: UdpSocket,
    to: SocketAddr,
}

impl UdpLink {
    pub fn pair() -> std::io::Result<(UdpLink, UdpLink)> {
        let a = UdpSocket::bind("127.0.0.1:0")?;
        let b = UdpSocket::bind("127.0.0.1:0")?;
        let (aa, ba) = (a.local_addr()?, b.local_addr()?);
        a.set_nonblocking(true)?;
        b.set_nonblocking(true)?;
        Ok((UdpLink { sock: a, to: ba }, UdpLink { sock: b, to: aa }))
    }
}

impl Link for UdpLink {
    fn send(&mut self, bytes: &[u8]) {
        let _ = self.sock.send_to(bytes, self.to);
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 65536];
        match self.sock.recv_from(&mut buf) {
            Ok((n, from)) if from == self.to => {
                buf.truncate(n);
                Some(buf)
            }
            _ => None,
        }
    }
}

/// Runs one peer over one link: call `frame` once per 1/60 s.
pub struct Session<L: Link> {
    pub peer: Peer,
    pub link: L,
}

impl<L: Link> Session<L> {
    pub fn new(peer: Peer, link: L) -> Self {
        Session { peer, link }
    }

    /// Reads what has arrived, plays a frame with `local`, sends what that made.
    /// Returns whether the frame was played (false: waiting for the other side).
    pub fn frame(&mut self, local: &[Input]) -> bool {
        let mut out = Vec::new();
        while let Some(b) = self.link.recv() {
            self.peer.receive(&b, &mut out);
        }
        let played = self.peer.tick(local, &mut out);
        for p in out {
            if p.len() > DATAGRAM_MAX {
                self.link.send_reliable(&p);
            } else {
                self.link.send(&p);
            }
        }
        played
    }
}
