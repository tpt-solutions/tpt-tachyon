# tpt-tachyon-core-fuzz

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for
[`tpt-tachyon-core`](../README.md). This is a separate package with its own
workspace, so it is not built by `cargo build --workspace`.

## Targets

| Target | Asserts |
|---|---|
| `cell_decode` | The decoder never panics on arbitrary bytes. Every accepted cell re-encodes to identical bytes. |

## Running

```sh
cargo install cargo-fuzz
cargo fuzz run cell_decode --manifest-path crates/tpt-tachyon-core/fuzz/Cargo.toml
```

libFuzzer needs a nightly toolchain and sanitizer support on the host. On
Windows the fuzz target type-checks, but it has not been run there.
`tests/properties.rs` in the core crate covers the same property with proptest on stable.

## Licence

MIT OR Apache-2.0.
