// SPDX-License-Identifier: MIT OR Apache-2.0
//! `eth-bridge` PHY (spec §9.1, Phase 1): Tachyon cells carried over UDP.
//!
//! Each lane is one UDP socket. A cell is one datagram. The bridge provides:
//!
//! * **Session setup.** Both sides send a PING whose body is their
//!   [`FastPathContract`] (33 bytes). Each side negotiates the agreed contract
//!   (D-06) and then uses the negotiated cell size. The agreed contract is
//!   stated from the local side, so its `clock` field is the local role.
//! * **Lane striping.** Cells are sent over the active lanes in round-robin
//!   order (D-07).
//! * **Flow control.** The sender consumes one credit per data cell. The
//!   receiver returns it with a CREDIT cell after delivery (spec §16).
//! * **Ordering.** Each VC has a bounded reorder buffer, which delivers cells
//!   in sequence and suppresses duplicates (spec §17).
//!
//! Not implemented: retransmission. The spec has no ACK opcode yet, so this
//! PHY is loss-tolerant (R0/R1-like) until that protocol decision is made
//! (open decision D-14 in `docs/spec-decisions.md`). Security modes beyond
//! plain are not applied to the wire yet.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use tpt_tachyon_core::cell::{self, flags, CellSize, Header, MAX_VC};
use tpt_tachyon_core::error::Error as CellError;
use tpt_tachyon_core::opcode::Opcode;
use tpt_tachyon_core::session::{ContractError, FastPathContract, CONTRACT_WIRE_LEN, MAX_LANES};
use tpt_tachyon_link::credit::{decode_credit_body, encode_credit_body, CreditTable};
use tpt_tachyon_link::lane::{stripe_lane, Inserted, LaneMask, ReorderBuffer};

/// Cell size used for the session handshake, before a size is negotiated.
pub const BOOTSTRAP_CELL: CellSize = CellSize::B256;

/// Reorder window per VC, cells. Must be at least the negotiated reorder window.
pub const REORDER_CAPACITY: usize = 64;

/// Largest cell this bridge handles.
const MAX_CELL: usize = 512;

/// Errors from the bridge.
#[derive(Debug)]
pub enum BridgeError {
    /// Socket operation failed.
    Io(ErrorKind),
    /// Peer addresses were not set, or the lane count does not match.
    NotConnected,
    /// Handshake did not complete in time.
    HandshakeTimeout,
    /// No credit became available in time.
    NoCredit,
    /// The two contracts cannot be negotiated.
    Contract(ContractError),
    /// A cell could not be built.
    Cell(CellError),
    /// The virtual channel is out of range.
    InvalidVc(u8),
}

impl From<CellError> for BridgeError {
    fn from(e: CellError) -> Self {
        BridgeError::Cell(e)
    }
}

/// Per-bridge counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Datagrams sent.
    pub sent: u64,
    /// Datagrams received and accepted.
    pub received: u64,
    /// Datagrams rejected by decode or by the reorder window.
    pub rejected: u64,
    /// Duplicate data cells suppressed.
    pub duplicates: u64,
    /// CREDIT cells sent.
    pub credit_returns: u64,
}

/// Slot stored in the reorder buffer: one fragment of a message.
#[derive(Clone, Copy)]
struct Fragment {
    len: u16,
    last: bool,
    body: [u8; MAX_CELL],
}

impl Default for Fragment {
    fn default() -> Self {
        Self {
            len: 0,
            last: false,
            body: [0; MAX_CELL],
        }
    }
}

/// Sends one datagram. A ConnectionReset caused by an earlier unreachable
/// peer is ignored: the cell is simply lost, which the loss-tolerant modes accept.
fn send_datagram(sock: &UdpSocket, datagram: &[u8], to: SocketAddr) -> Result<(), BridgeError> {
    match sock.send_to(datagram, to) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::ConnectionReset => Ok(()),
        Err(e) => Err(BridgeError::Io(e.kind())),
    }
}

/// One end of an eth-bridge link.
pub struct Bridge {
    sockets: Vec<UdpSocket>,
    peers: Vec<SocketAddr>,
    local: FastPathContract,
    agreed: Option<FastPathContract>,
    peer_contract: Option<FastPathContract>,
    credits: CreditTable,
    tx_seq: [u32; MAX_VC as usize],
    tx_counter: u32,
    txn: u64,
    rx: Vec<ReorderBuffer<REORDER_CAPACITY, Fragment>>,
    assembly: Vec<Vec<u8>>,
    inbox: VecDeque<(u8, Vec<u8>)>,
    stats: Stats,
}

impl Bridge {
    /// Binds `lanes` UDP sockets on the loopback interface with OS-chosen ports.
    ///
    /// # Errors
    /// Returns [`BridgeError::Io`] if a socket cannot be bound.
    pub fn bind_loopback(lanes: u8, local: FastPathContract) -> Result<Self, BridgeError> {
        if lanes == 0 || lanes > MAX_LANES {
            return Err(BridgeError::Contract(ContractError::InvalidLaneCount(
                lanes,
            )));
        }
        let mut sockets = Vec::with_capacity(usize::from(lanes));
        for _ in 0..lanes {
            let s = UdpSocket::bind("127.0.0.1:0").map_err(|e| BridgeError::Io(e.kind()))?;
            s.set_nonblocking(true)
                .map_err(|e| BridgeError::Io(e.kind()))?;
            sockets.push(s);
        }
        Ok(Self {
            sockets,
            peers: Vec::new(),
            local,
            agreed: None,
            peer_contract: None,
            credits: CreditTable::uniform(local.reorder_window),
            tx_seq: [0; MAX_VC as usize],
            tx_counter: 0,
            txn: 0,
            rx: (0..MAX_VC).map(|_| ReorderBuffer::new(0)).collect(),
            assembly: (0..MAX_VC).map(|_| Vec::new()).collect(),
            inbox: VecDeque::new(),
            stats: Stats::default(),
        })
    }

    /// Local lane addresses, in lane order.
    ///
    /// # Errors
    /// Returns [`BridgeError::Io`] if an address cannot be read.
    pub fn local_addrs(&self) -> Result<Vec<SocketAddr>, BridgeError> {
        self.sockets
            .iter()
            .map(|s| s.local_addr().map_err(|e| BridgeError::Io(e.kind())))
            .collect()
    }

    /// Sets the peer lane addresses. Lane `i` talks to `peers[i]`.
    ///
    /// # Errors
    /// Returns [`BridgeError::NotConnected`] if the count differs from the lane count.
    pub fn connect(&mut self, peers: Vec<SocketAddr>) -> Result<(), BridgeError> {
        if peers.len() != self.sockets.len() {
            return Err(BridgeError::NotConnected);
        }
        self.peers = peers;
        Ok(())
    }

    /// Negotiated contract, once the handshake has completed.
    #[must_use]
    pub fn agreed(&self) -> Option<&FastPathContract> {
        self.agreed.as_ref()
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Runs the session handshake until both contracts are exchanged and
    /// negotiated, or `timeout` expires.
    ///
    /// # Errors
    /// [`BridgeError::HandshakeTimeout`], [`BridgeError::Contract`] or I/O errors.
    pub fn handshake(&mut self, timeout: Duration) -> Result<FastPathContract, BridgeError> {
        if self.peers.is_empty() {
            return Err(BridgeError::NotConnected);
        }
        let deadline = Instant::now() + timeout;
        let mut last_sent: Option<Instant> = None;
        loop {
            if self.peer_contract.is_none()
                && last_sent.is_none_or(|t| t.elapsed() >= Duration::from_millis(20))
            {
                self.send_ping_contract()?;
                last_sent = Some(Instant::now());
            }
            self.poll()?;
            if let Some(peer) = self.peer_contract {
                let agreed = FastPathContract::negotiate(&self.local, &peer)
                    .map_err(BridgeError::Contract)?;
                self.agreed = Some(agreed);
                self.credits = CreditTable::uniform(agreed.reorder_window);
                return Ok(agreed);
            }
            if Instant::now() >= deadline {
                return Err(BridgeError::HandshakeTimeout);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn send_ping_contract(&mut self) -> Result<(), BridgeError> {
        let body = self.local.to_wire();
        let mut h = Header::new(Opcode::Ping, 0, 0, CONTRACT_WIRE_LEN as u16);
        h.flags = 0;
        let mut buf = [0u8; MAX_CELL];
        let n = cell::encode(&h, &body, BOOTSTRAP_CELL, &mut buf)?;
        for (i, peer) in self.peers.clone().iter().enumerate() {
            send_datagram(&self.sockets[i], &buf[..n], *peer)?;
            self.stats.sent += 1;
        }
        Ok(())
    }

    /// Sends one message on `vc`, fragmenting it into cells. Waits for credit
    /// for each cell.
    ///
    /// # Errors
    /// [`BridgeError::NoCredit`] if credit does not return within 10 s, or other errors.
    pub fn send(&mut self, vc: u8, payload: &[u8]) -> Result<(), BridgeError> {
        let agreed = self.agreed.ok_or(BridgeError::NotConnected)?;
        if u16::from(vc) >= MAX_VC {
            return Err(BridgeError::InvalidVc(vc));
        }
        let size = agreed.cell_size;
        let max = size.max_payload(0);
        let chunks: Vec<&[u8]> = if payload.is_empty() {
            vec![&[][..]]
        } else {
            payload.chunks(max).collect()
        };
        self.txn += 1;
        let txn = self.txn;
        let n_chunks = chunks.len();
        for (i, chunk) in chunks.into_iter().enumerate() {
            self.wait_for_credit(vc)?;
            let v = usize::from(vc);
            let seq = self.tx_seq[v];
            self.tx_seq[v] = seq.wrapping_add(1);
            let mut h = Header::new(Opcode::Stream, u16::from(vc), seq, chunk.len() as u16);
            h.transaction_id = txn;
            if i + 1 == n_chunks {
                h.flags = flags::LAST_IN_TXN;
            }
            let mut buf = [0u8; MAX_CELL];
            let n = cell::encode(&h, chunk, size, &mut buf)?;
            self.transmit(&buf[..n])?;
        }
        Ok(())
    }

    fn wait_for_credit(&mut self, vc: u8) -> Result<(), BridgeError> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if self.credits.try_consume(u16::from(vc), 1).is_ok() {
                return Ok(());
            }
            self.poll()?;
            if Instant::now() >= deadline {
                return Err(BridgeError::NoCredit);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn transmit(&mut self, datagram: &[u8]) -> Result<(), BridgeError> {
        let mask = LaneMask::all(self.peers.len() as u8);
        let lane = stripe_lane(self.tx_counter, mask).unwrap_or(0);
        self.tx_counter = self.tx_counter.wrapping_add(1);
        let l = usize::from(lane);
        send_datagram(&self.sockets[l], datagram, self.peers[l])?;
        self.stats.sent += 1;
        Ok(())
    }

    /// Processes all datagrams waiting on every lane. Never blocks.
    ///
    /// # Errors
    /// Only unexpected socket errors are returned; bad frames are counted.
    pub fn poll(&mut self) -> Result<usize, BridgeError> {
        let mut handled = 0;
        let mut buf = [0u8; MAX_CELL];
        for lane in 0..self.sockets.len() {
            loop {
                let n = match self.sockets[lane].recv_from(&mut buf) {
                    Ok((n, _)) => n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    // Windows reports an ICMP port-unreachable from an earlier send
                    // as ConnectionReset on the next receive. It is not a fault here.
                    Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
                    Err(e) => return Err(BridgeError::Io(e.kind())),
                };
                handled += 1;
                self.dispatch(&buf[..n])?;
            }
        }
        Ok(handled)
    }

    fn dispatch(&mut self, datagram: &[u8]) -> Result<(), BridgeError> {
        let Ok((h, body)) = cell::decode(datagram) else {
            self.stats.rejected += 1;
            return Ok(());
        };
        self.stats.received += 1;
        match h.opcode {
            Opcode::Ping => {
                if self.peer_contract.is_none() {
                    if let Ok(c) = FastPathContract::from_wire(body) {
                        self.peer_contract = Some(c);
                        // Answer so the peer can finish its handshake too.
                        self.send_ping_contract()?;
                    }
                }
            }
            Opcode::Credit => {
                if let Ok((vc, n)) = decode_credit_body(body) {
                    let _ = self.credits.restore(vc, n);
                }
            }
            Opcode::Stream => self.receive_data(h, body)?,
            _ => self.stats.rejected += 1,
        }
        Ok(())
    }

    fn receive_data(&mut self, h: Header, body: &[u8]) -> Result<(), BridgeError> {
        let v = usize::from(h.vc);
        let mut frag = Fragment {
            len: body.len() as u16,
            last: h.flags & flags::LAST_IN_TXN != 0,
            ..Fragment::default()
        };
        frag.body[..body.len()].copy_from_slice(body);
        match self.rx[v].insert(h.sequence, frag) {
            Ok(Inserted::Duplicate) => {
                self.stats.duplicates += 1;
                return Ok(());
            }
            Ok(Inserted::Buffered) => {}
            Err(_) => {
                self.stats.rejected += 1;
                return Ok(());
            }
        }
        while let Some((_, f)) = self.rx[v].pop_ready() {
            self.assembly[v].extend_from_slice(&f.body[..usize::from(f.len)]);
            if f.last {
                let msg = std::mem::take(&mut self.assembly[v]);
                self.inbox.push_back((h.vc as u8, msg));
            }
            self.return_credit(h.vc)?;
        }
        Ok(())
    }

    fn return_credit(&mut self, vc: u16) -> Result<(), BridgeError> {
        let agreed = self.agreed.ok_or(BridgeError::NotConnected)?;
        let body = encode_credit_body(vc, 1);
        let h = Header::new(Opcode::Credit, vc, 0, body.len() as u16);
        let mut buf = [0u8; MAX_CELL];
        let n = cell::encode(&h, &body, agreed.cell_size, &mut buf)?;
        self.transmit(&buf[..n])?;
        self.stats.credit_returns += 1;
        Ok(())
    }

    /// Takes the next fully reassembled message, if any.
    pub fn recv(&mut self) -> Option<(u8, Vec<u8>)> {
        self.inbox.pop_front()
    }

    /// Polls until a message arrives or `timeout` expires.
    ///
    /// # Errors
    /// Returns [`BridgeError::HandshakeTimeout`] when nothing arrives in time.
    pub fn recv_timeout(&mut self, timeout: Duration) -> Result<(u8, Vec<u8>), BridgeError> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(m) = self.recv() {
                return Ok(m);
            }
            self.poll()?;
            if Instant::now() >= deadline {
                return Err(BridgeError::HandshakeTimeout);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tpt_tachyon_core::session::{ClockMode, Profile, SecurityMode};
    use tpt_tachyon_core::version::ProtocolVersion;

    fn contract(clock: ClockMode, lanes: u8) -> FastPathContract {
        FastPathContract {
            version: ProtocolVersion::CURRENT,
            opcodes: Profile::Stream.allowed_opcodes(),
            cell_size_set: CellSize::B256.set_bit() | CellSize::B64.set_bit(),
            cell_size: CellSize::B256,
            vc_reliability: tpt_tachyon_core::session::DEFAULT_VC_RELIABILITY,
            lane_count: lanes,
            lane_rate_mbps: 25_000,
            retry_limit: 0,
            reorder_window: 16,
            security: SecurityMode::Plain,
            clock,
            profile: Profile::Stream,
        }
    }

    #[test]
    fn handshake_negotiates_on_both_ends() {
        let mut a = Bridge::bind_loopback(2, contract(ClockMode::Master, 2)).unwrap();
        let mut b = Bridge::bind_loopback(2, contract(ClockMode::Follower, 2)).unwrap();
        let (aa, ba) = (a.local_addrs().unwrap(), b.local_addrs().unwrap());
        a.connect(ba).unwrap();
        b.connect(aa).unwrap();
        let t = std::thread::spawn(move || {
            let c = b.handshake(Duration::from_secs(5)).unwrap();
            (c, b)
        });
        let ca = a.handshake(Duration::from_secs(5)).unwrap();
        let (cb, _b) = t.join().unwrap();
        // Each side's agreed contract carries its own clock role, so compare
        // everything else.
        assert_eq!(ca.opcodes, cb.opcodes);
        assert_eq!(ca.cell_size, cb.cell_size);
        assert_eq!(ca.vc_reliability, cb.vc_reliability);
        assert_eq!(ca.lane_count, 2);
        assert_eq!(
            (ca.clock, cb.clock),
            (ClockMode::Master, ClockMode::Follower)
        );
    }

    #[test]
    fn messages_cross_lanes_intact_and_in_order() {
        let mut a = Bridge::bind_loopback(4, contract(ClockMode::Master, 4)).unwrap();
        let mut b = Bridge::bind_loopback(4, contract(ClockMode::Follower, 4)).unwrap();
        a.connect(b.local_addrs().unwrap()).unwrap();
        b.connect(a.local_addrs().unwrap()).unwrap();
        let payloads: Vec<Vec<u8>> = (0..6u8)
            .map(|i| {
                (0..(i as usize * 150 + 1))
                    .map(|k| (k as u8).wrapping_add(i))
                    .collect()
            })
            .collect();
        let expect = payloads.clone();
        let t = std::thread::spawn(move || {
            b.handshake(Duration::from_secs(5)).unwrap();
            let mut got = Vec::new();
            for _ in 0..expect.len() {
                got.push(b.recv_timeout(Duration::from_secs(10)).unwrap());
            }
            (got, b)
        });
        a.handshake(Duration::from_secs(5)).unwrap();
        for (i, p) in payloads.iter().enumerate() {
            a.send(if i % 2 == 0 { 2 } else { 0 }, p).unwrap();
        }
        let (got, b) = t.join().unwrap();
        // Order is guaranteed within a VC. Across VCs, lanes may interleave them.
        for vc in [0u8, 2u8] {
            let want: Vec<&Vec<u8>> = payloads
                .iter()
                .enumerate()
                .filter(|(i, _)| if vc == 2 { i % 2 == 0 } else { i % 2 == 1 })
                .map(|(_, p)| p)
                .collect();
            let have: Vec<&Vec<u8>> = got
                .iter()
                .filter(|(v, _)| *v == vc)
                .map(|(_, m)| m)
                .collect();
            assert_eq!(have, want, "vc {vc}");
        }
        assert_eq!(b.stats().duplicates, 0);
    }

    #[test]
    fn handshake_times_out_without_peer() {
        let mut a = Bridge::bind_loopback(1, contract(ClockMode::Master, 1)).unwrap();
        let dead = std::net::UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        a.connect(vec![dead]).unwrap();
        assert!(matches!(
            a.handshake(Duration::from_millis(100)),
            Err(BridgeError::HandshakeTimeout)
        ));
    }
}
