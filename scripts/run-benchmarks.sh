#!/usr/bin/env sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Regenerates benchmarks/results/. Every output is simulation output (Source: sim).
# Pinned inputs: configs/four-lane-dock.yaml (seed 1) and the commands below.
set -eu
cfg=configs/four-lane-dock.yaml
out=benchmarks/results
mkdir -p "$out"
run() { cargo run -q --release "$@"; }

run -p tpt-tachyon-sim -- run "$cfg" --duration 10ms > "$out/dock-4lane-workloads.txt"
run -p tpt-tachyon-bench -- latency --payload 256B --duration 60s --reliability R2 > "$out/latency-256B-R2.txt"
run -p tpt-tachyon-bench -- dma --size 256MB --reliability R2 > "$out/dma-256MB-R2.txt"
for r in R0 R1 R2 R3 R4; do
    run -p tpt-tachyon-bench -- dma --size 16MB --reliability "$r" > "$out/dma-16MB-$r.txt"
done
for r in R0 R1 R2 R3; do
    run -p tpt-tachyon-sim -- run "$cfg" --workload retry-storm --reliability "$r" --duration 5ms > "$out/retry-storm-$r.txt"
done
run -p tpt-tachyon-trace -- capture --workload retry-storm --duration 200us --out "$out/retry-storm-R2-200us.trace"
run -p tpt-tachyon-sim -- report "$cfg" --out "$out/dock-4lane-dashboard.html" --duration 10ms
echo "benchmarks written to $out"
