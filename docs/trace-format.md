<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Trace format (draft v1)

Finalised in Phase 1. The format is text for now so it can be read with standard tools.

```
# TACHYON-TRACE v1 source=sim
<t_ns> <lane> <vc> <seq> <attempt> <EVENT>
```

Events: `TX`, `RX`, `LOST`, `CORRUPT`, `RETRY`, `FAIL`, `DELIVER`.

Produced by `tachyon-trace capture`, `tpt-tachyon-sim run --trace FILE`, and
`tachyonctl trace --out FILE`. Parsed by `tpt_tachyon_sim::trace::parse`. Every
trace is marked `source=sim`. Hardware traces will need a different source tag.
