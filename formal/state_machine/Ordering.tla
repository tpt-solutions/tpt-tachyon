\* SPDX-License-Identifier: MIT OR Apache-2.0
\* Ordering model (spec §17): per-VC order, fences across VC masks, and
\* posted traffic allowed to pass unless fenced.
\*
\* Status: written against tpt-tachyon-link ordering.rs. NOT YET CHECKED WITH TLC.
---- MODULE Ordering ----
EXTENDS Naturals, FiniteSets

\* Four transactions in issue order:
\*   1: normal on VC 0
\*   2: fence on VC 1 ordering VC 0 (mask {0})
\*   3: normal on VC 0 (must not pass fence 2)
\*   4: normal on VC 1 (independent)
Txns == 1..4
VCOf == <<0, 1, 0, 1>>
IsFence == <<FALSE, TRUE, FALSE, FALSE>>
MaskOf == <<{}, {0}, {}, {}>>

VARIABLES done  \* completed transactions

vars == <<done>>

\* Earlier-issued transactions that are still incomplete.
Earlier(i) == { j \in Txns : j < i /\ j \notin done }

CanComplete(i) ==
    /\ i \notin done
    /\ \A j \in Earlier(i) :
          \* an earlier incomplete fence covering my VC blocks me
          /\ ~(IsFence[j] /\ VCOf[i] \in MaskOf[j])
          \* a fence may not pass earlier work in the VCs it orders
          /\ ~(IsFence[i] /\ VCOf[j] \in MaskOf[i])

Complete(i) == /\ CanComplete(i)
               /\ done' = done \cup {i}

Init == done = {}

Next == \E i \in Txns : Complete(i)

Spec == Init /\ [][Next]_vars

\* ---- Invariants -----------------------------------------------------------

\* A transaction completes only after every earlier fence covering its VC.
NoPassingFence ==
    \A i \in done : \A j \in Txns :
        (j < i /\ IsFence[j] /\ VCOf[i] \in MaskOf[j]) => j \in done

\* A fence completes only after all earlier work in the VCs it orders.
FenceWaitsForEarlierWork ==
    \A i \in done : IsFence[i] =>
        \A j \in Txns : (j < i /\ VCOf[j] \in MaskOf[i]) => j \in done

====
