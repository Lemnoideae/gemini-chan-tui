# Upstream differential oracle

`upstream/` holds the Node scripts that compare the Rust engine (`gc-engine`) with the installed gemini-chan plugin; `prng.mjs` is the seeded random source some of them share. They are plain ESM with no npm dependencies.

## Requirements

- Node.js
- The gemini-chan plugin at `~/.gemini/config/plugins/gemini-chan`, or at `GEMINI_CHAN_PLUGIN_DIR`. It is only read.

## Run

```sh
cargo test -p gc-engine --features oracle
```

Without the `oracle` feature the committed golden vectors in `crates/gc-engine/tests/vectors/` are checked and Node is not needed. Vectors whose generator depended on the removed JavaScript sources are static and can no longer be regenerated.

The trace scenarios replayed by the Rust tests are in `crates/gc-engine/tests/scenarios/`.
