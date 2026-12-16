// SPDX-License-Identifier: MIT OR Apache-2.0
//! Workload generators (spec §23.2). Each workload produces messages and any
//! faults to inject. Generation is deterministic for a given seed.

use tpt_tachyon_core::session::ReliabilityMode;

use crate::channel::Faults;
use crate::config::LinkConfig;
use crate::engine::Message;
use crate::rng::Rng;

/// Named workloads from spec §23.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workload {
    /// Large tensor transfers on VC 2.
    AiTensor,
    /// Small random 4 KiB reads with round trip on VC 5.
    NvmeRandomRead,
    /// Small command and doorbell traffic on VC 2.
    GpuCommandQueue,
    /// 30 fps frames on VC 3, drop tolerant.
    VideoStream,
    /// Bursts of 4 KiB pages on VC 2.
    MemoryPagePrefetch,
    /// Tensor traffic with two obstruction windows.
    LinkObstruction,
    /// Tensor traffic with one lane failing mid-run.
    LaneFailure,
    /// Tensor traffic with BER raised by 1000x.
    RetryStorm,
    /// Tensor traffic with the rate halved for the second half of the run.
    ThermalThrottling,
}

impl Workload {
    /// Every workload.
    pub const ALL: [Workload; 9] = [
        Workload::AiTensor,
        Workload::NvmeRandomRead,
        Workload::GpuCommandQueue,
        Workload::VideoStream,
        Workload::MemoryPagePrefetch,
        Workload::LinkObstruction,
        Workload::LaneFailure,
        Workload::RetryStorm,
        Workload::ThermalThrottling,
    ];

    /// CLI name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Workload::AiTensor => "ai-tensor",
            Workload::NvmeRandomRead => "nvme-random-read",
            Workload::GpuCommandQueue => "gpu-command-queue",
            Workload::VideoStream => "video-stream",
            Workload::MemoryPagePrefetch => "memory-page-prefetch",
            Workload::LinkObstruction => "link-obstruction",
            Workload::LaneFailure => "lane-failure",
            Workload::RetryStorm => "retry-storm",
            Workload::ThermalThrottling => "thermal-throttling",
        }
    }

    /// Parses a CLI name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == s)
    }
}

/// A generated scenario: messages plus faults.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Messages in issue order.
    pub messages: Vec<Message>,
    /// Faults to inject.
    pub faults: Faults,
}

const TENSOR_MSG: u64 = 256 * 1024;
const TENSOR_GAP_NS: u64 = 100_000;

fn periodic(
    start: u64,
    end: u64,
    gap: u64,
    bytes: u64,
    vc: u8,
    rel: ReliabilityMode,
    extra: u64,
    jitter: &mut Rng,
) -> Vec<Message> {
    let mut v = Vec::new();
    let mut t = start;
    while t < end {
        let j = jitter.below(gap / 8 + 1);
        v.push(Message {
            issue_ns: t + j,
            bytes,
            vc,
            rel,
            completion_extra_ns: extra,
        });
        t += gap;
    }
    v
}

/// Builds the plan for `workload` over `duration_ns`.
///
/// `rel` overrides the workload's natural reliability mode for every message.
#[must_use]
pub fn plan(
    workload: Workload,
    cfg: &LinkConfig,
    rel: Option<ReliabilityMode>,
    duration_ns: u64,
) -> Plan {
    let mut rng = Rng::new(cfg.seed ^ 0x5EED_0000_0000_0001);
    let pick = |default: ReliabilityMode| rel.unwrap_or(default);
    let tensor = |rng: &mut Rng| {
        periodic(
            0,
            duration_ns,
            TENSOR_GAP_NS,
            TENSOR_MSG,
            2,
            pick(ReliabilityMode::R2),
            0,
            rng,
        )
    };
    let mut faults = Faults::none();
    let messages = match workload {
        Workload::AiTensor => tensor(&mut rng),
        Workload::NvmeRandomRead => periodic(
            0,
            duration_ns,
            2_000,
            4096,
            5,
            pick(ReliabilityMode::R3),
            2 * cfg.base_latency_ns,
            &mut rng,
        ),
        Workload::GpuCommandQueue => periodic(
            0,
            duration_ns,
            1_000,
            64,
            2,
            pick(ReliabilityMode::R2),
            0,
            &mut rng,
        ),
        Workload::VideoStream => periodic(
            0,
            duration_ns,
            33_333_333,
            8 * 1024,
            3,
            pick(ReliabilityMode::R1),
            0,
            &mut rng,
        ),
        Workload::MemoryPagePrefetch => {
            let mut v = Vec::new();
            let mut t = 0;
            while t < duration_ns {
                for k in 0..32 {
                    v.push(Message {
                        issue_ns: t + k,
                        bytes: 4096,
                        vc: 2,
                        rel: pick(ReliabilityMode::R2),
                        completion_extra_ns: 0,
                    });
                }
                t += 500_000;
            }
            v
        }
        Workload::LinkObstruction => {
            let third = duration_ns / 3;
            faults.obstructions = vec![(third, third + 200_000), (2 * third, 2 * third + 200_000)];
            tensor(&mut rng)
        }
        Workload::LaneFailure => {
            let lane = cfg.lanes.saturating_sub(1);
            faults.lane_failures = vec![(lane, duration_ns / 2)];
            tensor(&mut rng)
        }
        Workload::RetryStorm => {
            faults.ber_multiplier = 1000.0;
            tensor(&mut rng)
        }
        Workload::ThermalThrottling => {
            faults.throttle = Some((duration_ns / 2, 0.5));
            tensor(&mut rng)
        }
    };
    Plan { messages, faults }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_roundtrip() {
        for w in Workload::ALL {
            assert_eq!(Workload::parse(w.name()), Some(w));
        }
    }

    #[test]
    fn plans_are_deterministic_and_in_order() {
        let cfg = LinkConfig::default();
        let a = plan(Workload::NvmeRandomRead, &cfg, None, 1_000_000);
        let b = plan(Workload::NvmeRandomRead, &cfg, None, 1_000_000);
        assert_eq!(a.messages.len(), b.messages.len());
        assert!(a
            .messages
            .windows(2)
            .all(|w| w[0].issue_ns <= w[1].issue_ns));
    }
}
