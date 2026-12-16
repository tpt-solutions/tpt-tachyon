# tpt-tachyon-profile-accel

**Placeholder** for the accelerator device profile (spec §20.3). Phase 4.

This crate is intentionally empty. It reserves the name and the place in the
workspace. The profile's allowed opcodes already exist in
`tpt-tachyon-core` as `Profile::Accel`.

Part of [tpt-tachyon](../../README.md).

## Planned scope (spec §20.3)

- Allocate a remote buffer.
- Upload a kernel or model.
- Submit a command queue.
- Ring a doorbell.
- Wait for completion, then fetch the result.

Its building blocks already exist in
[`tpt-tachyon-transaction`](../tpt-tachyon-transaction/README.md): DMA descriptors,
doorbells and interrupts.

## Status

Not started. Depends on the Phase 2 hardware-adjacent prototype and the Phase 1
transport work.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
