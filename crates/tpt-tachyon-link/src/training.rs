// SPDX-License-Identifier: MIT OR Apache-2.0
//! Link training and link-state machine (spec §9.2, decision D-10).
//!
//! Transitions are total: every (state, event) pair either has a defined next
//! state or is rejected. RESET is accepted in every state and always returns
//! the link to `Down`.

/// Link states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// No link.
    Down,
    /// Looking for a peer (PING exchange).
    Discover,
    /// Beam and lane training in progress (TRAIN).
    Training,
    /// Trained; all configured lanes or a degraded set carry traffic.
    Up,
    /// Trained but with at least one lane removed from the active set.
    Degraded,
}

/// Events that drive the state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEvent {
    /// Operator or runtime requested link bring-up.
    Start,
    /// A PING from the peer was answered.
    PeerFound,
    /// Training finished with a usable lane set.
    TrainComplete,
    /// A lane was removed from the active set.
    LaneLoss,
    /// A previously removed lane was reinstated.
    LanesRecovered,
    /// No active lanes remain.
    AllLanesLost,
    /// A discovery or training timer expired.
    Timeout,
    /// RESET cell received or reset requested.
    Reset,
}

/// Rejected transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTransition {
    /// State the event arrived in.
    pub state: LinkState,
    /// Event that was rejected.
    pub event: LinkEvent,
}

/// Computes the next state for `event` in `state`.
///
/// # Errors
/// Returns [`InvalidTransition`] for events that are not defined in `state`.
pub fn step(state: LinkState, event: LinkEvent) -> Result<LinkState, InvalidTransition> {
    use LinkEvent as E;
    use LinkState as S;
    let next = match (state, event) {
        (_, E::Reset) => S::Down,
        (S::Down, E::Start) => S::Discover,
        (S::Discover, E::PeerFound) => S::Training,
        (S::Discover, E::Timeout) | (S::Training, E::Timeout) => S::Down,
        (S::Training, E::TrainComplete) => S::Up,
        (S::Up, E::LaneLoss) | (S::Degraded, E::LaneLoss) => S::Degraded,
        (S::Degraded, E::LanesRecovered) => S::Up,
        (S::Up, E::AllLanesLost) | (S::Degraded, E::AllLanesLost) => S::Down,
        _ => return Err(InvalidTransition { state, event }),
    };
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(events: &[LinkEvent]) -> Result<LinkState, InvalidTransition> {
        let mut s = LinkState::Down;
        for e in events {
            s = step(s, *e)?;
        }
        Ok(s)
    }

    #[test]
    fn bring_up_path() {
        assert_eq!(
            run(&[
                LinkEvent::Start,
                LinkEvent::PeerFound,
                LinkEvent::TrainComplete
            ]),
            Ok(LinkState::Up)
        );
    }

    #[test]
    fn degrade_and_recover() {
        assert_eq!(
            run(&[
                LinkEvent::Start,
                LinkEvent::PeerFound,
                LinkEvent::TrainComplete,
                LinkEvent::LaneLoss,
                LinkEvent::LanesRecovered,
            ]),
            Ok(LinkState::Up)
        );
    }

    #[test]
    fn reset_from_anywhere_returns_down() {
        for s in [
            LinkState::Discover,
            LinkState::Training,
            LinkState::Up,
            LinkState::Degraded,
        ] {
            assert_eq!(step(s, LinkEvent::Reset), Ok(LinkState::Down));
        }
    }

    #[test]
    fn undefined_transitions_are_rejected() {
        assert!(run(&[LinkEvent::TrainComplete]).is_err());
        assert!(run(&[LinkEvent::Start, LinkEvent::LaneLoss]).is_err());
    }
}
