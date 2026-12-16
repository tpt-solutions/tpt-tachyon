# tpt-tachyon-profile-storage

**Placeholder** for the storage device profile (spec §20.4). Phase 4.

This crate is intentionally empty. It reserves the name and the place in the
workspace. The profile's allowed opcodes already exist in
`tpt-tachyon-core` as `Profile::Storage`.

Part of [tpt-tachyon](../../README.md).

## Planned scope (spec §20.4)

- Block read and write.
- Flush and trim.
- Submission and completion queues.

Its building blocks already exist in
[`tpt-tachyon-transaction`](../tpt-tachyon-transaction/README.md): read and
write tracking, DMA chunking, and doorbells.

## Status

Not started. Planned for Phase 4, after the accelerator profile.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
