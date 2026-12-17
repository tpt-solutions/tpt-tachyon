# tpt-tachyon — Project Todo

Owner: TPT Solutions · Licence: MIT OR Apache-2.0 · Source of truth: `spec.txt` (Draft v0.1)

Legend: `[ ]` todo · `[x]` done · `[~]` in progress (edit by hand) · (§N) = spec section

**Policies**
- Dependencies must be MIT, BSD, ISC, Unlicense/CC0, or dual `MIT OR Apache-2.0`. No Apache-2.0-only, no copyleft.
- Stable Rust, Windows + Linux. Core crates `no_std`-friendly.
- Spec-first: no fast-path feature lands without a spec entry and an invariant/test.
- Never claim wireless-RAM or DDR-equivalent latency (§4, §30).

---

## Phase -1 — Project setup

### Repo and licensing
- [x] `git init`, set default branch, add `.gitignore` (Rust, editor, build output)
- [x] Create `LICENSE-MIT` (copyright TPT Solutions)
- [x] Create `LICENSE-APACHE` (Apache-2.0, copyright TPT Solutions)
- [x] Add licence section to README ("MIT OR Apache-2.0, at your option")
- [x] Add `license = "MIT OR Apache-2.0"` to every `Cargo.toml`
- [x] Add SPDX header (`// SPDX-License-Identifier: MIT OR Apache-2.0`) to every source file; add a CI check
- [x] Add contribution-licensing notice (contributions dual-licensed by default)
- [x] Add `deny.toml` for cargo-deny: allow MIT/BSD/ISC/Unlicense/CC0/`MIT OR Apache-2.0`; deny Apache-2.0-only and copyleft
- [x] Audit every dependency's licence expression before adding it

### Workspace
- [x] Create Cargo workspace root with `crates/`, `tools/`, `formal/`, `docs/`, `configs/`
- [x] Prefix every crate and tool directory and package name with `tpt-tachyon-` (binary names unchanged)
- [x] Per-crate `README.md` and `CHANGELOG.md`, plus `categories` and `keywords` in each manifest
- [x] Pin toolchain (`rust-toolchain.toml`, stable) and set MSRV
- [x] Add `rustfmt.toml`, clippy config, `#![forbid(unsafe_code)]` policy for core crates
- [x] Scaffold crates: `tpt-tachyon-core`, `tpt-tachyon-link`, `tpt-tachyon-transaction`, `tpt-tachyon-sim`
- [x] Scaffold tools: packages `tpt-tachyon-ctl`, `tpt-tachyon-bench`, `tpt-tachyon-trace`; binaries `tachyonctl`, `tachyon-bench`, `tachyon-trace`
- [x] Scaffold later crates as empty placeholders: `tpt-tachyon-profile-accel`, `tpt-tachyon-profile-storage`
- [x] Mark core crates `no_std` + `alloc` feature flags; add a `no_std` CI build

### Docs scaffolding
- [x] Convert `spec.txt` → `SPEC.md`; keep a versioned changelog
- [x] Write `README.md` (tagline, positioning §32, status, build instructions)
- [x] Write `ROADMAP.md` from §29
- [x] Create empty `docs/` pages: architecture, latency-budget, reliability-modes, lane-bonding, host-integration

### CI
- [x] CI matrix: Windows + Linux, stable Rust
- [x] CI jobs: build, test, fmt, clippy, cargo-deny, `no_std` build, doc build, SPDX check
- [x] Add TLC (TLA+) model-check job once models exist

---

## Phase 0 — Specification and simulator

### Spec decisions to lock (§33)
- [x] Decide and document: v0 = fixed-size binary cells, credit-based flow control, virtual channels, simulated lane bonding
- [x] Define the byte-exact cell header layout (§12.1), endianness, alignment and reserved fields
- [x] Reserve header flag bits and session fields for security (auth tag, key epoch, nonce/replay counter)
- [x] Define cell sizes 64/128/256/512 B and per-session negotiation rules
- [x] Define payload-CRC optional rules per reliability mode
- [x] Define version numbering and compatibility rules
- [x] Write the "Fast Path Contract" (§22.3) as a concrete session-setup structure
- [x] Define the ordering model (§17) precisely, including FENCE domains and posted-write rules
- [x] Define reset behaviour and error transitions
- [x] Define the latency-budget accounting model (§15.4, §26)

### `tpt-tachyon-core`
- [x] `version.rs`: protocol version type and compatibility check
- [x] `opcode.rs`: v0 opcodes (PING, TRAIN, CREDIT, READ_REQ, READ_CPL, WRITE_POSTED, WRITE_NONPOSTED, WRITE_CPL, DMA_DESC, STREAM, FENCE, DOORBELL, INTERRUPT, RESET, ERROR)
- [x] `opcode.rs`: reserve "later" opcodes (ATOMIC_CAS/ADD, PREFETCH, CACHE_HINT, MEM_PAGE_REQ) as invalid in v0
- [x] `opcode.rs`: opcode validity table per cell type and profile
- [x] `error.rs`: error enum and wire error codes
- [x] `cell.rs`: header struct, zero-copy encode/decode, header CRC
- [x] `cell.rs`: support all four cell sizes, with payload_len bounds checks
- [x] `cell.rs`: reject ambiguous or malformed headers (reserved bits, bad lengths, bad version)
- [x] Session contract types (version, opcodes, cell sizes, max payload, reliability per VC, lane count/rate, retry limit, reorder window, encryption mode, clock mode, profile)
- [x] Security mode enum (plain / auth / encrypted / isolated); only plain and auth implemented in v0
- [x] Unit tests and golden byte vectors for every opcode and cell size
- [x] proptest: encode/decode round-trip; decoder never panics on arbitrary bytes
- [x] Fuzz target for the cell decoder

### `tpt-tachyon-link`
- [x] `crc.rs`: header CRC32 and payload CRC (choose polynomials, document, test vectors)
- [x] `credit.rs`: per-VC credit accounting and CREDIT cell handling
- [x] `scheduler.rs`: superframe model (sync, control, downlink, uplink, retry, train, telemetry)
- [x] `scheduler.rs`: slot assignment, guard bands, no-contention deterministic mode
- [x] Virtual channel table (VC 0–5 defaults from §18) with isolation
- [x] `lane.rs`: lane striping of cells across the active lane set
- [x] `lane.rs`: bounded reorder window and per-lane skew/jitter/error/reorder-distance tracking
- [x] `lane.rs`: adaptive active-lane mask and degradation/recovery rules
- [x] `lane.rs`: control-cell duplication across lanes (R4)
- [x] `retry.rs`: bounded retry window and deadline expiry → ERROR
- [x] `retry.rs`: duplicate suppression (retried cell never delivered twice)
- [x] `ordering.rs`: per-VC in-order delivery, FENCE across selected channels
- [x] Reliability modes, implemented in this order: R1 → R3 → R0 → R2 → R4 (§30 risk 3)
- [x] Optional FEC hook (cost modelled only; no real codec in v0)
- [x] Clock model: master clock (`MasterClock`), SYNC body and opcode (D-15), drift estimation. SYNC cells over a live transport are in Phase 1.
- [x] Link training state machine (TRAIN, PING, link up/down, RESET)
- [x] Authenticated control plane (auth mode) using a placeholder keyed MAC; real crypto deferred to Phase 2
- [ ] Unit tests and proptests per module

### `tpt-tachyon-transaction`
- [x] `read.rs`: READ_REQ / READ_CPL tracking by transaction_id
- [x] `write.rs`: posted and non-posted writes, WRITE_CPL
- [x] `dma.rs`: DMA_DESC handling and chunking into cells
- [x] `fence.rs`: FENCE semantics
- [x] `stream.rs`: STREAM payloads
- [x] DOORBELL and INTERRUPT handling
- [x] Transaction timeouts and error completion
- [x] Tests: ordering rules, posted-write vs read behaviour, fence behaviour

### `tpt-tachyon-sim`
- [x] Deterministic simulation core with seeded RNG and virtual time (reproducible runs)
- [x] `phy.rs`: PHY abstraction trait and `sim` PHY profile
- [x] `channel.rs`: bandwidth, base latency, jitter, BER, cell loss
- [x] `channel.rs`: lane skew, beam interruption, clock drift, serialization delay
- [x] Queue depth, credit starvation, retry cost, FEC cost models
- [x] YAML config loader (e.g. `desk-dock-60ghz`); choose a maintained MIT/dual-licensed YAML crate and audit its licence
- [x] `configs/four-lane-dock.yaml` (from §23.1)
- [x] `workload.rs`: AI tensor transfer
- [x] `workload.rs`: NVMe-like random read
- [x] `workload.rs`: GPU command queue
- [x] `workload.rs`: video stream
- [x] `workload.rs`: memory page prefetch
- [x] `workload.rs`: link obstruction, lane failure, retry storm, thermal throttling
- [x] `metrics.rs`: median/P99 latency, throughput, retries, ordering violations, credit stalls
- [x] `metrics.rs`: per-component latency breakdown (queue, slot, serialization, propagation, PHY, MAC, retry, reorder)
- [x] Trace output format (draft; finalised in Phase 1)
- [x] `tpt-tachyon-sim run <config>` CLI entry point
- [x] Latency dashboard (static report or simple viewer from sim output)

### Formal specification (`formal/`)
- [x] `formal/cell_schema/`: machine-readable cell schema (single source for docs, code and tests)
- [x] `formal/state_machine/`: TLA+ spec for link state, retry, credits, reorder window
- [x] `formal/state_machine/`: TLA+ spec for ordering, FENCE, reset, error transitions
- [x] `formal/invariants/`: no data cell sent without credits
- [x] `formal/invariants/`: reliable ordered channel delivers in order or reports failure
- [x] `formal/invariants/`: retried cell is never delivered twice
- [x] `formal/invariants/`: fenced transaction cannot pass earlier incomplete transactions
- [x] `formal/invariants/`: control cells remain valid during data-lane degradation
- [x] `formal/invariants/`: VC isolation (bulk traffic cannot starve VC 0)
- [ ] Run TLC and record state-space bounds and results
- [x] Mirror each TLA+ invariant as a Rust property test
- [ ] Trace-conformance test: sim traces replayed against the TLA+ model (stretch)

### Phase 0 exit criteria (§29)
- [x] Simulate a 4-lane deterministic link
- [x] Inject loss and jitter
- [ ] Ordering and credit invariants proven in TLC and passing in property tests
- [ ] Compare R0/R1/R2/R3 modes with published results
- [x] Benchmark traces committed
- [x] Published latency budget for the simulator

---

## Phase 1 — Software prototype

### Runtime and transport
- [ ] `tachyond` userspace daemon (session setup, link controller, scheduler loop)
- [x] `eth-bridge` PHY over UDP (std sockets, Windows + Linux)
- [ ] Raw Ethernet transport (pcap / AF_PACKET) as a later sub-task; document licensing of any capture library
- [x] Session negotiation over the real transport (fast-path contract exchange)
- [ ] Time sync and slot timing on a non-real-time OS; document jitter limits honestly (SYNC opcode decided, D-15; sending it over eth-bridge is not done)
- [x] Lane mapping onto multiple UDP flows / sockets
- [x] Plain and auth security modes end-to-end
- [x] Graceful shutdown, reset and reconnect

### Profiles
- [x] `tachyon-stream` profile
- [x] `tachyon-dma` profile (submit descriptor, read/write remote buffer, signal completion)
- [x] Simulated device attachment (virtual device endpoint on the remote side)
- [x] Remote buffer read/write API in a userspace runtime library

### Tools
- [x] `tachyonctl`: train, link status, link lanes, profile attach (simulated device, loopback)
- [ ] `tachyonctl`: discover (needs a discovery transport; exit 3 today)
- [ ] `tachyonctl`: pair (needs the pairing flows in Phase 2; exit 3 today)
- [x] `tachyonctl`: trace (`--vc`, `--show-retries`)
- [x] `tachyon-bench`: latency (`--payload`, `--duration`)
- [x] `tachyon-bench`: throughput
- [x] `tachyon-bench`: dma (`--size`, `--reliability`)
- [x] `tachyon-trace`: capture, filter and inspect traces
- [x] Final trace file format spec: text v1 is final for Phase 1 (D-18); binary or compact deferred
- [ ] Link telemetry: latency, jitter, BER, loss, lane skew, retry rate, thermal state, beam quality
- [x] Reproducible benchmark harness with pinned configs and recorded results

### MVP demo (§31)
- [x] `tachyon-sim run configs/four-lane-dock.yaml` works
- [x] `tachyon-bench dma --size 256MB --reliability R2` prints the expected report
- [x] `tachyon-bench latency --payload 256B --duration 60s` works
- [x] `tachyonctl trace --show-retries` works
- [x] Report fields: workload, payload, lanes, cell size, reliability, median/P99 latency, throughput, retries, ordering violations, credit stalls

### Phase 1 exit criteria (§29)
- [ ] Stable virtual link over Ethernet/UDP
- [x] Reproducible benchmarks
- [x] Remote buffer read/write works
- [x] Simulated device attachment works
- [ ] Tag `v0.1.0`; publish crates only after the licence audit passes (decided D-20: not yet, waiting for the stable-link item above)

---

## Phase 2 — Hardware-adjacent prototype (milestones)

### Link layer for FPGA
- [ ] Choose HDL approach (Verilog/VHDL/Amaranth/SpinalHDL/Chisel) and check tool licences (decided D-17: Verilog-2001 subset, Verilator; tool licence review still open)
- [ ] FPGA-friendly link layer (no allocation, bounded state, fixed timing)
- [ ] Fixed cell parser in HDL with cell-format conformance tests against the Rust model
- [ ] Credit engine
- [ ] Retry engine with bounded window
- [ ] Deterministic scheduler
- [ ] Hardware timestamping and clock sync
- [ ] Cut-through forwarding (§7.4)
- [ ] Link layer runs in FPGA simulation, cross-checked against the Rust reference
- [ ] Bounded latency under load demonstrated
- [ ] Lane-failure recovery demonstrated
- [ ] No host network stack in the fast path

### Security (deferred from P0–1)
- [x] Choose AEAD (ChaCha20-Poly1305 and/or AES-GCM; verify crate licences)
- [ ] Session key establishment and key epochs
- [ ] Replay protection
- [ ] Inline encryption mode and isolated mode
- [ ] Pairing flows: QR, NFC, USB-C provisioning, physical button, manufacturer certificate, local admin approval
- [ ] Device identity and capability authorization
- [ ] Signed firmware metadata
- [ ] Security review / threat model document

---

## Phase 3 — Wireless PHY prototype (milestones)
- [ ] Select certified 60 GHz module(s) or an optical test link
- [ ] Directional antennas and mounting rig
- [ ] `60ghz` PHY adapter behind the PHY abstraction trait
- [ ] Beam training implementation
- [ ] Per-lane measurement (latency, jitter, BER, skew)
- [ ] Real latency metrics vs the simulator; calibrate sim models
- [ ] Compare against ordinary wireless networking for fixed transactions
- [ ] Stable operation at dock distance (1–50 cm)
- [ ] Document obstruction behaviour
- [ ] Regulatory check for New Zealand (bands, power/EIRP, indoor/outdoor, EMC, safety); record findings (§28)
- [ ] Decide whether experimental PHY work (sub-THz / optical) is justified

---

## Phase 4 — Accelerator dock profile
- [ ] `tpt-tachyon-profile-accel`: buffer allocation, command queue, kernel/model upload
- [ ] Doorbells, completion interrupts, wait-completion, fetch-result
- [ ] DMA buffer movement over real transport
- [ ] Runtime integration (explicit offload API first; PCIe bridge later)
- [ ] `tpt-tachyon-profile-storage`: block read/write, flush, trim, queues
- [ ] Offload a simple compute workload
- [ ] Transfer tensors or buffers end-to-end
- [ ] Demonstrate practical benefit over normal network RPC
- [ ] Evaluate PCIe endpoint / BAR / interrupt design (§19.2) and GPU feasibility (§30 risk 4)

---

## Phase 5 — Custom interconnect research
- [ ] Sub-THz (100–300 GHz) experiments
- [ ] Optical / infrared link experiments
- [ ] Sub-microsecond link tests
- [ ] Near-field / package-scale exploration
- [ ] CXL-like transaction exploration
- [ ] `tachyon-memext` experimental profile (page fetch/evict, prefetch, consistency fences); no DDR-latency claims
- [ ] Add later opcodes (atomics, PREFETCH, CACHE_HINT, MEM_PAGE_REQ) to the spec with formal models

---

## Cross-cutting workstreams

### Docs and public positioning
- [x] Public description and tagline in README (§32)
- [x] Explicit non-goals and "not faster than light" disclaimer on the front page
- [x] `docs/architecture.md`
- [x] `docs/latency-budget.md` (published budget; separate sim / prototype / ASIC targets)
- [x] `docs/reliability-modes.md`
- [x] `docs/lane-bonding.md`
- [x] `docs/host-integration.md`
- [x] Performance-target table (T0–T4) kept in sync with measured results
- [ ] API docs published (docs.rs or equivalent)
- [ ] Docs site (static generator; licence-check the toolchain)
- [ ] Release notes for every tagged version

### Hardware procurement and lab setup (phase-gated)
- [ ] Phase 2: FPGA dev board(s) with enough transceivers and PCIe support
- [ ] Phase 2: HDL toolchain licences reviewed
- [ ] Phase 3: certified 60 GHz modules and evaluation kits
- [ ] Phase 3: directional antennas, mounts, alignment fixtures
- [ ] Phase 3: measurement gear (spectrum analyser, scope or timestamping hardware)
- [ ] Phase 3: RF-safe lab space and safety procedure
- [ ] Phase 5: sub-THz / optical components and test equipment

### Risk watchlist (§30)
- [ ] PHY hardware difficulty: re-assess at each phase gate
- [x] Unrealistic latency claims: every published number tagged sim / prototype / ASIC
- [ ] Reliability-mode complexity: keep R1 + R3 stable before R2/R4
- [ ] PCIe/GPU integration: FPGA/accelerator profile first
- [ ] Regulatory limits: stay in approved bands; sub-THz is lab-only
