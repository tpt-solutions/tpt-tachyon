\* SPDX-License-Identifier: MIT OR Apache-2.0
\* Link state machine (spec §9.2, decision D-10): training, degradation,
\* recovery and reset. Mirrors tpt-tachyon-link training.rs.
\*
\* Status: written against training.rs. NOT YET CHECKED WITH TLC.
---- MODULE LinkState ----
VARIABLES state

States == {"Down", "Discover", "Training", "Up", "Degraded"}

Init == state = "Down"

Start == /\ state = "Down" /\ state' = "Discover"
PeerFound == /\ state = "Discover" /\ state' = "Training"
TrainComplete == /\ state = "Training" /\ state' = "Up"
Timeout == /\ state \in {"Discover", "Training"} /\ state' = "Down"
LaneLoss == /\ state \in {"Up", "Degraded"} /\ state' = "Degraded"
LanesRecovered == /\ state = "Degraded" /\ state' = "Up"
AllLanesLost == /\ state \in {"Up", "Degraded"} /\ state' = "Down"
Reset == state' = "Down"

Next == Start \/ PeerFound \/ TrainComplete \/ Timeout \/ LaneLoss
        \/ LanesRecovered \/ AllLanesLost \/ Reset

Spec == Init /\ [][Next]_state

\* ---- Invariants -----------------------------------------------------------

TypeOK == state \in States

\* Data may only be sent while the link is Up or Degraded (Degraded still has
\* at least one lane; AllLanesLost moves to Down).
\* Checked as a transition property in TLC: [][state' = "Degraded" => state \in {"Up", "Degraded"}]_state
DegradedOnlyFromUp == [][state' = "Degraded" => state \in {"Up", "Degraded"}]_state

====
