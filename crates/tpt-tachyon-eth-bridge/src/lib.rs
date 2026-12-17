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
//! * **Authentication (`auth` mode).** When a key is set with [`Bridge::with_key`],
//!   every data, CREDIT and RESET cell carries an 8-byte tag, and data cells
//!   are checked against a per-VC replay window. The PING handshake stays plain,
//!   and the negotiated security mode must match on both ends.
//! * **Reset and close.** [`Bridge::reset`] tears the session down on both
//!   ends. After a reset, both sides run [`Bridge::handshake`] again.
//!
//! The tag is the PLACEHOLDER checksum from `tpt-tachyon-link::auth`. It is not
//! cryptographic (decision D-11), so `auth` mode here detects corruption and
//! naive forgery only.
//!
//! Not implemented: retransmission. The spec has no ACK opcode yet, so this
//! PHY is loss-tolerant (R0/R1-like) until that protocol decision is made
//! (open decision D-14 in `docs/spec-decisions.md`). Encrypted and isolated
//! modes are not implemented.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use tpt_tachyon_core::cell::{self, flags, CellSize, Header, MAX_VC};
use tpt_tachyon_core::error::Error as CellError;
use tpt_tachyon_core::opcode::Opcode;
use tpt_tachyon_core::session::{
    ContractError, FastPathContract, SecurityMode, CONTRACT_WIRE_LEN, MAX_LANES,
};
use tpt_tachyon_link::auth::{placeholder_tag, ReplayWindow, KEY_LEN};
use tpt_tachyon_link::credit::{decode_credit_body, encode_credit_body, CreditTable};
use tpt_tachyon_link::lane::{stripe_lane, Inserted, LaneMask, ReorderBuffer};
use tpt_tachyon_link::telemetry::Telemetry;
use tpt_tachyon_link::training::{step, LinkEvent, LinkState};

/// Length of the authentication tag appended in `auth` mode.
pub const TAG_LEN: usize = 8;

/// Cell size used for the session handshake, before a size is negotiated.
pub const BOOTSTRAP_CELL: CellSize = CellSize::B256;

/// Reorder window per VC, cells. Must be at least the negotiated reorder window.
pub const REORDER_CAPACITY: usize = 64;

/// Largest cell this bridge handles.
const MAX_CELL: usize = 512;

/// Errors from the bridge.
#[derive(Debug, PartialEq, Eq)]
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
    /// The bridge was closed with [`Bridge::close`].
    Closed,
    /// The operation is not allowed in the current session state.
    Session(&'static str),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::Io(k) => write!(f, "socket error: {k:?}"),
            BridgeError::NotConnected => write!(f, "peers not set or lane count mismatch"),
            BridgeError::HandshakeTimeout => write!(f, "timed out"),
            BridgeError::NoCredit => write!(f, "no credit returned in time"),
            BridgeError::Contract(e) => write!(f, "contract negotiation failed: {e:?}"),
            BridgeError::Cell(e) => write!(f, "cell error: {e:?}"),
            BridgeError::InvalidVc(vc) => write!(f, "virtual channel {vc} out of range"),
            BridgeError::Closed => write!(f, "bridge is closed"),
            BridgeError::Session(m) => write!(f, "session error: {m}"),
        }
    }
}

impl std::error::Error for BridgeError {}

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
    /// Cells rejected because the authentication tag did not verify.
    pub auth_failures: u64,
    /// Data cells rejected by the replay window.
    pub replays: u64,
    /// Sessions reset (by this side or by the peer).
    pub resets: u64,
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
    key: Option<[u8; KEY_LEN]>,
    replay: Vec<ReplayWindow>,
    state: LinkState,
    closed: bool,
    telemetry: Telemetry,
    /// Session generation, carried in `key_epoch` of data, CREDIT and RESET
    /// cells. Cells from an older generation are dropped, so a reset cannot
    /// be undone by stragglers from the old session.
    epoch: u8,
}

/// Tag over a data cell. Covers the fields the receiver relies on, so that
/// none of them can be changed without invalidating the tag.
fn data_tag(
    key: &[u8; KEY_LEN],
    epoch: u8,
    vc: u16,
    seq: u32,
    last: bool,
    txn: u64,
    body: &[u8],
) -> u64 {
    let mut m = Vec::with_capacity(body.len() + 17);
    m.push(b'D');
    m.push(epoch);
    m.extend_from_slice(&vc.to_le_bytes());
    m.extend_from_slice(&seq.to_le_bytes());
    m.push(u8::from(last));
    m.extend_from_slice(&txn.to_le_bytes());
    m.extend_from_slice(body);
    placeholder_tag(key, &m)
}

/// Tag over a CREDIT cell.
fn credit_tag(key: &[u8; KEY_LEN], epoch: u8, vc: u16, credits: u16) -> u64 {
    let mut m = [0u8; 6];
    m[0] = b'C';
    m[1] = epoch;
    m[2..4].copy_from_slice(&vc.to_le_bytes());
    m[4..6].copy_from_slice(&credits.to_le_bytes());
    placeholder_tag(key, &m)
}

/// Tag over a RESET cell.
fn reset_tag(key: &[u8; KEY_LEN], epoch: u8) -> u64 {
    placeholder_tag(key, &[b'R', epoch])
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
            key: None,
            replay: (0..MAX_VC).map(|_| ReplayWindow::new()).collect(),
            state: LinkState::Down,
            closed: false,
            telemetry: Telemetry::new(u32::try_from(BOOTSTRAP_CELL.bytes()).unwrap_or(256)),
            epoch: 0,
        })
    }

    /// Enables `auth` mode with `key`. Must be called before [`Bridge::handshake`],
    /// and on both ends with the same key. Sets the local security mode to
    /// [`SecurityMode::Auth`], which the negotiation requires to match.
    #[must_use]
    pub fn with_key(mut self, key: [u8; KEY_LEN]) -> Self {
        self.key = Some(key);
        self.local.security = SecurityMode::Auth;
        self
    }

    /// Current link state (see `tpt_tachyon_link::training`).
    #[must_use]
    pub fn link_state(&self) -> LinkState {
        self.state
    }

    /// Link telemetry collected so far (sent and corrupt cell counts).
    #[must_use]
    pub fn telemetry(&self) -> &Telemetry {
        &self.telemetry
    }

    fn transition(&mut self, event: LinkEvent) {
        // RESET is accepted in every state. Other events are applied only where
        // the state machine defines them, so an out-of-order event is ignored.
        if let Ok(next) = step(self.state, event) {
            self.state = next;
        }
    }

    fn clear_session(&mut self) {
        self.agreed = None;
        self.peer_contract = None;
        self.credits = CreditTable::uniform(self.local.reorder_window);
        self.tx_seq = [0; MAX_VC as usize];
        self.rx = (0..MAX_VC).map(|_| ReorderBuffer::new(0)).collect();
        self.assembly = (0..MAX_VC).map(|_| Vec::new()).collect();
        self.inbox.clear();
        self.replay = (0..MAX_VC).map(|_| ReplayWindow::new()).collect();
        self.transition(LinkEvent::Reset);
    }

    /// Tears the session down on both ends. Sends a RESET cell to the peer,
    /// clears all session state and returns the link to `Down`. Both sides must
    /// call [`Bridge::handshake`] again to reconnect.
    ///
    /// # Errors
    /// [`BridgeError::Closed`] after [`Bridge::close`], or a socket error.
    pub fn reset(&mut self) -> Result<(), BridgeError> {
        if self.closed {
            return Err(BridgeError::Closed);
        }
        // Start a new session generation. The peer adopts it from the RESET cell.
        self.epoch = self.epoch.wrapping_add(1);
        if !self.peers.is_empty() {
            self.send_reset()?;
        }
        self.clear_session();
        self.stats.resets += 1;
        Ok(())
    }

    /// Shuts the bridge down: sends RESET, clears the session and refuses all
    /// further sends and handshakes. Idempotent.
    ///
    /// # Errors
    /// Socket errors while sending the RESET cell.
    pub fn close(&mut self) -> Result<(), BridgeError> {
        if self.closed {
            return Ok(());
        }
        if !self.peers.is_empty() {
            self.send_reset()?;
        }
        self.clear_session();
        self.closed = true;
        Ok(())
    }

    fn send_reset(&mut self) -> Result<(), BridgeError> {
        let body: Vec<u8> = match self.key {
            Some(k) => reset_tag(&k, self.epoch).to_le_bytes().to_vec(),
            None => Vec::new(),
        };
        let mut h = Header::new(Opcode::Reset, 0, 0, body.len() as u16);
        h.key_epoch = self.epoch;
        let size = self.agreed.map_or(BOOTSTRAP_CELL, |a| a.cell_size);
        let mut buf = [0u8; MAX_CELL];
        let n = cell::encode(&h, &body, size, &mut buf)?;
        for i in 0..self.peers.len() {
            send_datagram(&self.sockets[i], &buf[..n], self.peers[i])?;
            self.stats.sent += 1;
        }
        Ok(())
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
        if self.closed {
            return Err(BridgeError::Closed);
        }
        if peers.len() != self.sockets.len() {
            return Err(BridgeError::NotConnected);
        }
        self.peers = peers;
        self.transition(LinkEvent::Start);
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
        if self.closed {
            return Err(BridgeError::Closed);
        }
        if self.peers.is_empty() {
            return Err(BridgeError::NotConnected);
        }
        self.transition(LinkEvent::Start);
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
            if self.peer_contract.is_some() {
                let agreed = self.try_agree()?.ok_or(BridgeError::NotConnected)?;
                return Ok(agreed);
            }
            if Instant::now() >= deadline {
                return Err(BridgeError::HandshakeTimeout);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Negotiates the session once the peer's contract is known. Returns the
    /// agreed contract, or `None` while the peer has not been heard from.
    fn try_agree(&mut self) -> Result<Option<FastPathContract>, BridgeError> {
        if let Some(a) = self.agreed {
            return Ok(Some(a));
        }
        let Some(peer) = self.peer_contract else {
            return Ok(None);
        };
        let agreed =
            FastPathContract::negotiate(&self.local, &peer).map_err(BridgeError::Contract)?;
        self.agreed = Some(agreed);
        self.credits = CreditTable::uniform(agreed.reorder_window);
        self.transition(LinkEvent::PeerFound);
        self.transition(LinkEvent::TrainComplete);
        Ok(Some(agreed))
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
        if self.closed {
            return Err(BridgeError::Closed);
        }
        let agreed = self.agreed.ok_or(BridgeError::NotConnected)?;
        if u16::from(vc) >= MAX_VC {
            return Err(BridgeError::InvalidVc(vc));
        }
        let size = agreed.cell_size;
        let tag_room = if self.key.is_some() { TAG_LEN } else { 0 };
        let max = size.max_payload(0) - tag_room;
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
            let last = i + 1 == n_chunks;
            let body = self.seal_data(u16::from(vc), seq, last, txn, chunk);
            let mut h = Header::new(Opcode::Stream, u16::from(vc), seq, body.len() as u16);
            h.transaction_id = txn;
            h.key_epoch = self.epoch;
            if last {
                h.flags = flags::LAST_IN_TXN;
            }
            let mut buf = [0u8; MAX_CELL];
            let n = cell::encode(&h, &body, size, &mut buf)?;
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

    /// Appends the authentication tag to a data body when auth is enabled.
    fn seal_data(&self, vc: u16, seq: u32, last: bool, txn: u64, chunk: &[u8]) -> Vec<u8> {
        let mut body = chunk.to_vec();
        if let Some(k) = self.key {
            let tag = data_tag(&k, self.epoch, vc, seq, last, txn, chunk);
            body.extend_from_slice(&tag.to_le_bytes());
        }
        body
    }

    /// Checks the epoch, then checks and strips the tag from a received data body.
    /// Returns `None` if the cell must be dropped.
    fn open_data<'a>(&mut self, h: &Header, body: &'a [u8]) -> Option<&'a [u8]> {
        if h.key_epoch != self.epoch {
            self.stats.rejected += 1;
            return None;
        }
        let Some(k) = self.key else {
            return Some(body);
        };
        if body.len() < TAG_LEN {
            self.stats.auth_failures += 1;
            return None;
        }
        let (payload, tag) = body.split_at(body.len() - TAG_LEN);
        let got = u64::from_le_bytes(tag.try_into().unwrap_or([0; TAG_LEN]));
        let last = h.flags & flags::LAST_IN_TXN != 0;
        let want = data_tag(
            &k,
            h.key_epoch,
            h.vc,
            h.sequence,
            last,
            h.transaction_id,
            payload,
        );
        if want != got {
            self.stats.auth_failures += 1;
            return None;
        }
        match self.replay[usize::from(h.vc)].accept(u64::from(h.sequence)) {
            Ok(()) => Some(payload),
            Err(_) => {
                self.stats.replays += 1;
                None
            }
        }
    }

    /// Checks a CREDIT body and returns `(vc, credits)` when it is valid.
    fn open_credit(&mut self, h: &Header, body: &[u8]) -> Option<(u16, u16)> {
        if h.key_epoch != self.epoch {
            self.stats.rejected += 1;
            return None;
        }
        let Some(k) = self.key else {
            return decode_credit_body(body).ok();
        };
        if body.len() != 4 + TAG_LEN {
            self.stats.auth_failures += 1;
            return None;
        }
        let (vc, n) = decode_credit_body(&body[..4]).ok()?;
        let got = u64::from_le_bytes(body[4..].try_into().unwrap_or([0; TAG_LEN]));
        if vc != h.vc || credit_tag(&k, h.key_epoch, vc, n) != got {
            self.stats.auth_failures += 1;
            return None;
        }
        Some((vc, n))
    }

    /// Checks a RESET body against the epoch in its header: empty in plain
    /// mode, a tag in auth mode.
    fn verify_reset(&mut self, body: &[u8], epoch: u8) -> bool {
        match self.key {
            None => body.is_empty(),
            Some(k) => {
                let ok = body.len() == TAG_LEN
                    && u64::from_le_bytes(body.try_into().unwrap_or([0; TAG_LEN]))
                        == reset_tag(&k, epoch);
                if !ok {
                    self.stats.auth_failures += 1;
                }
                ok
            }
        }
    }

    fn transmit(&mut self, datagram: &[u8]) -> Result<(), BridgeError> {
        let mask = LaneMask::all(self.peers.len() as u8);
        let lane = stripe_lane(self.tx_counter, mask).unwrap_or(0);
        self.tx_counter = self.tx_counter.wrapping_add(1);
        let l = usize::from(lane);
        send_datagram(&self.sockets[l], datagram, self.peers[l])?;
        self.stats.sent += 1;
        self.telemetry.on_sent();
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
            self.telemetry.on_corrupt();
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
                if let Some((vc, n)) = self.open_credit(&h, body) {
                    let _ = self.credits.restore(vc, n);
                }
            }
            Opcode::Stream => {
                // Data is accepted once the session is agreed. A cell that arrives
                // before the handshake has finished, or after a reset, is dropped
                // (not fatal). Negotiating here means a cell read in the same
                // poll as the peer's PING is not lost.
                let agreed = self.try_agree().ok().flatten();
                if agreed.is_none() {
                    self.stats.rejected += 1;
                } else if let Some(payload) = self.open_data(&h, body) {
                    self.receive_data(h, payload)?;
                }
            }
            Opcode::Reset => {
                if self.verify_reset(body, h.key_epoch) {
                    self.clear_session();
                    self.epoch = h.key_epoch;
                    self.stats.resets += 1;
                }
            }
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
        let mut body = encode_credit_body(vc, 1).to_vec();
        if let Some(k) = self.key {
            body.extend_from_slice(&credit_tag(&k, self.epoch, vc, 1).to_le_bytes());
        }
        let mut h = Header::new(Opcode::Credit, vc, 0, body.len() as u16);
        h.key_epoch = self.epoch;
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

    /// Builds a connected pair on loopback, each side with its own key (or none),
    /// and runs both handshakes.
    fn connected_pair(
        lanes: u8,
        key_a: Option<[u8; KEY_LEN]>,
        key_b: Option<[u8; KEY_LEN]>,
    ) -> (Bridge, Bridge) {
        let mut a = Bridge::bind_loopback(lanes, contract(ClockMode::Master, lanes)).unwrap();
        let mut b = Bridge::bind_loopback(lanes, contract(ClockMode::Follower, lanes)).unwrap();
        if let Some(k) = key_a {
            a = a.with_key(k);
        }
        if let Some(k) = key_b {
            b = b.with_key(k);
        }
        a.connect(b.local_addrs().unwrap()).unwrap();
        b.connect(a.local_addrs().unwrap()).unwrap();
        (a, b)
    }

    const KEY: [u8; KEY_LEN] = *b"tachyon-test-key";

    #[test]
    fn auth_mode_delivers_messages_with_matching_keys() {
        let (mut a, mut b) = connected_pair(2, Some(KEY), Some(KEY));
        let t = std::thread::spawn(move || {
            b.handshake(Duration::from_secs(5)).unwrap();
            let got = b.recv_timeout(Duration::from_secs(10)).unwrap();
            (got, b)
        });
        a.handshake(Duration::from_secs(5)).unwrap();
        let msg: Vec<u8> = (0..700u32).map(|i| i as u8).collect();
        a.send(2, &msg).unwrap();
        let ((vc, got), b) = t.join().unwrap();
        assert_eq!((vc, got), (2, msg));
        assert_eq!(b.stats().auth_failures, 0);
        assert_eq!(b.link_state(), LinkState::Up);
    }

    #[test]
    fn auth_mode_drops_cells_from_a_peer_with_the_wrong_key() {
        let wrong = *b"not-the-same-key";
        let (mut a, mut b) = connected_pair(1, Some(KEY), Some(wrong));
        let t = std::thread::spawn(move || {
            // The handshake is plain, so it succeeds even though keys differ.
            let r = b.handshake(Duration::from_secs(5));
            (r.is_err(), b)
        });
        // Both sides must negotiate Auth, which they do, so the handshake
        // completes on the initiating side too.
        let _ = a.handshake(Duration::from_secs(5));
        let _ = a.send(2, b"secret");
        let (_, mut b) = t.join().unwrap();
        assert!(matches!(
            b.recv_timeout(Duration::from_millis(300)),
            Err(BridgeError::HandshakeTimeout)
        ));
        assert!(b.stats().auth_failures > 0);
    }

    #[test]
    fn plain_and_auth_peers_do_not_negotiate() {
        let (mut a, mut b) = connected_pair(1, Some(KEY), None);
        let t = std::thread::spawn(move || b.handshake(Duration::from_secs(2)));
        let ra = a.handshake(Duration::from_secs(2));
        assert!(matches!(ra, Err(BridgeError::Contract(_))));
        let _ = t.join();
    }

    #[test]
    fn reset_tears_down_and_both_sides_reconnect() {
        let (mut a, mut b) = connected_pair(2, None, None);
        let t = std::thread::spawn(move || {
            b.handshake(Duration::from_secs(5)).unwrap();
            // Wait for the peer's RESET to be processed, then reconnect. Bounded,
            // so a lost RESET fails the test instead of hanging it.
            let deadline = Instant::now() + Duration::from_secs(5);
            while b.stats().resets == 0 {
                assert!(Instant::now() < deadline, "peer reset was never seen");
                let _ = b.poll();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(b.link_state(), LinkState::Down);
            b.handshake(Duration::from_secs(5)).unwrap();
            let got = b.recv_timeout(Duration::from_secs(5)).unwrap();
            (got, b)
        });
        a.handshake(Duration::from_secs(5)).unwrap();
        a.send(0, b"before").unwrap();
        a.reset().unwrap();
        assert!(a.agreed().is_none());
        assert_eq!(a.link_state(), LinkState::Down);
        a.handshake(Duration::from_secs(5)).unwrap();
        a.send(0, b"after").unwrap();
        let (got, b) = t.join().unwrap();
        assert_eq!(got, (0, b"after".to_vec()));
        assert!(b.stats().resets >= 1);
    }

    #[test]
    fn closed_bridge_refuses_work() {
        let (mut a, _b) = connected_pair(1, None, None);
        a.close().unwrap();
        assert!(matches!(a.send(0, b"x"), Err(BridgeError::Closed)));
        assert!(matches!(
            a.handshake(Duration::from_millis(10)),
            Err(BridgeError::Closed)
        ));
        assert!(a.close().is_ok(), "close is idempotent");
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
