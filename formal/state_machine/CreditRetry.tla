\* SPDX-License-Identifier: MIT OR Apache-2.0
\* Single virtual channel, reliable ordered mode (R3): credits, bounded retry,
\* a reorder buffer, in-order delivery, and explicit failure.
\*
\* Status: written against the Rust model (tpt-tachyon-link credit.rs, lane.rs
\* ReorderBuffer, retry.rs). NOT YET CHECKED WITH TLC in this repository.
---- MODULE CreditRetry ----
EXTENDS Naturals, FiniteSets

CONSTANTS
    N,          \* cells in the stream (model value, e.g. 3)
    C,          \* credit limit for the channel (e.g. 2)
    MaxRetries  \* retransmissions allowed per cell (e.g. 1)

VARIABLES
    credits,    \* credits available to the sender
    nextSeq,    \* next sequence number to send (1..N+1)
    inflight,   \* sent, not yet arrived, not failed
    attempts,   \* [seq -> transmissions so far]
    buffered,   \* arrived at the receiver, not yet delivered upward
    k,          \* in-order delivery frontier: cells 1..k delivered upward
    failed      \* cells reported as failed (retry budget exhausted)

vars == <<credits, nextSeq, inflight, attempts, buffered, k, failed>>

Seqs == 1..N

Init ==
    /\ credits = C
    /\ nextSeq = 1
    /\ inflight = {}
    /\ attempts = [s \in Seqs |-> 0]
    /\ buffered = {}
    /\ k = 0
    /\ failed = {}

\* The sender transmits only with a credit available.
Send ==
    /\ nextSeq <= N
    /\ credits > 0
    /\ credits' = credits - 1
    /\ inflight' = inflight \cup {nextSeq}
    /\ attempts' = [attempts EXCEPT ![nextSeq] = 1]
    /\ nextSeq' = nextSeq + 1
    /\ UNCHANGED <<buffered, k, failed>>

\* The transmission of s arrives intact and is held in the reorder buffer.
Receive(s) ==
    /\ s \in inflight
    /\ inflight' = inflight \ {s}
    /\ buffered' = buffered \cup {s}
    /\ UNCHANGED <<credits, nextSeq, attempts, k, failed>>

\* The transmission of s is lost or corrupt: retransmit while budget remains,
\* otherwise fail the cell explicitly and return its credit.
Lose(s) ==
    /\ s \in inflight
    /\ IF attempts[s] <= MaxRetries
          THEN /\ attempts' = [attempts EXCEPT ![s] = attempts[s] + 1]
               /\ UNCHANGED <<credits, inflight, failed>>
          ELSE /\ inflight' = inflight \ {s}
               /\ failed' = failed \cup {s}
               /\ credits' = credits + 1
               /\ UNCHANGED attempts
    /\ UNCHANGED <<nextSeq, buffered, k>>

\* The transaction layer takes the next in-order cell; its credit returns.
Deliver ==
    /\ (k + 1) \in buffered
    /\ k' = k + 1
    /\ buffered' = buffered \ {k + 1}
    /\ credits' = credits + 1
    /\ UNCHANGED <<nextSeq, inflight, attempts, failed>>

\* An explicitly failed cell lets the frontier advance (the error is reported).
SkipFailed ==
    /\ (k + 1) \in failed
    /\ k' = k + 1
    /\ UNCHANGED <<credits, nextSeq, inflight, attempts, buffered, failed>>

Next ==
    \/ Send
    \/ \E s \in Seqs : Receive(s)
    \/ \E s \in Seqs : Lose(s)
    \/ Deliver
    \/ SkipFailed

Spec == Init /\ [][Next]_vars

\* ---- Invariants -----------------------------------------------------------

TypeOK ==
    /\ credits \in 0..C
    /\ nextSeq \in 1..(N + 1)
    /\ inflight \subseteq Seqs
    /\ buffered \subseteq Seqs
    /\ failed \subseteq Seqs
    /\ k \in 0..N

\* No data cell without credit: every credit is either available or held by a
\* cell that is still in flight or buffered. Credits never leak or duplicate.
CreditConservation ==
    credits + Cardinality(inflight) + Cardinality(buffered) = C

\* Delivery is a strictly increasing frontier. A cell at or below the frontier
\* is no longer tracked anywhere, so it cannot be delivered again.
NoDuplicateDelivery ==
    /\ \A s \in buffered : s > k
    /\ \A s \in inflight : s > k

\* Reliable ordered: every cell at or below the frontier was delivered or
\* explicitly failed. Nothing is delivered out of order.
FrontierResolved ==
    \A s \in 1..k : (s \notin buffered /\ s \notin inflight)

\* At the end of the stream, every cell is delivered, failed, or still buffered
\* behind an unresolved gap that SkipFailed or Deliver will clear.
AllResolvedAtEnd ==
    (nextSeq > N /\ inflight = {}) =>
        \A s \in Seqs : (s <= k \/ s \in failed \/ s \in buffered)

====
