# JS oracle trace

Requires Node, the project's dependencies, and the installed gemini-chan plugin. The permission-model test was verified on Node v26.10.0; it requires a Node version supporting `--permission` and the `--allow-fs-*` flags. Pin the **same plugin revision and actions/quotes/assets** when comparing traces; this harness does not vendor them. Set `GEMINI_CHAN_PLUGIN_DIR` if it is not at `~/.gemini/config/plugins/gemini-chan`. The plugin is read-only. Run from any directory:

```sh
node tests/oracle/trace.mjs --scenario tests/oracle/scenarios/interactions.json --seed 1
node tests/oracle/trace.mjs --scenario tests/oracle/scenarios/quota.json --seed 42 --out /tmp/quota.ndjson
node --test tests/oracle.test.mjs
```

Seed is a decimal unsigned 32-bit integer. Output has one JSON object per `tick` and a final newline. `--out` writes exactly those bytes. An invalid scenario or CLI argument fails the process.

## Scenario

A JSON object has `transitionMode` (`loop-end`, the default, or `immediate`) and an `events` array. Each event has `at`, an ascending integer epoch millisecond, and `type`. Same-time events execute in array order. The virtual clock starts at the first event, before engine creation, and advances to each event. All routines use UTC.

| Type | `value` | Effect |
| --- | --- | --- |
| `tick` | omitted | Call `engine.tick(at)` and emit a row. |
| `action` | engine action name, e.g. `pet`, `poke`, `feed` | Call `handleAction(value, at)`; no implicit tick. |
| `hook` | session fields | Atomically replace isolated `state.json`; session `conv` and `updatedAt: at` are defaults. |
| `quota` | plugin quota object with `available` and `windows` | Atomically replace `quota-snapshot.json`; `quotaUpdatedAt` is `at`. |
| `telemetry` | telemetry fields | Atomically replace `cli-telemetry.json`; `updatedAt: at` is the default. |

See the six scenarios for examples. Atomic replacement guarantees the engine sees each file change even when sizes or mtimes coincide. Avoid embedding absolute host paths in event values. The engine's presence and background-task detectors are fixed to true and false respectively; quota polling is disabled. Trace code rejects attempted child-process launches. The test additionally runs traces under Node's permission model with no child-process permission and writes permitted only under a dedicated temp directory.

The harness makes an isolated HOME, XDG directories, Antigravity data directory, runtime and cache; sets `Math.random`, `Date.now`, timezone and plugin path **before** importing the engine; and removes the temp tree after flushing deferred configuration writes. It synthesizes 50 empty frames at 10 fps for every plugin action. This gives all clips a known five-second loop, independent of the host's extracted cache; it tests scheduling, not real asset durations, decoding or rendering. The engine uses a deferred persistence timeout for interactions; the synchronous event loop does not yield during a trace, and `flushPersist` cancels it before cleanup. The quota poller is disabled, and the TUI's `fs.watch`/render timer is not used. No user overlay is started.

`runTrace(scenario, seed)` is also exported. Call it only once in a fresh process, without concurrent application work: it temporarily changes process-wide globals, environment and built-in child-process functions; upstream modules cache paths at import. Its `finally` restores globals and cleans up. Call it before importing engine/plugin modules. Run separate processes for multiple traces. `new Date()` without arguments is not virtualized; current engine routine calls pass an explicit timestamp. Lock contention in upstream runtime code could wait on the frozen `Date.now`; the isolated tree has no external writers. Real plugin/version changes, OS/Node/locale differences and future plugin code that reads host state remain outside the exact-match contract. Use pinned environments and add explicit injected clock/IO in P3; distribution tests are appropriate for intentionally unseeded external randomness.

## PRNG contract

Mulberry32: seed is an unsigned 32-bit state. Each call adds `0x6d2b79f5` modulo 2^32, then with unsigned shifts and wrapping 32-bit multiplication computes:

```
t = state
t = (t ^ (t >>> 15)) * (t | 1)
t = t ^ (t + ((t ^ (t >>> 7)) * (t | 61)))
word = t ^ (t >>> 14)
```

All intermediate arithmetic wraps to 32 bits. `Math.random()` returns unsigned `word / 4294967296`. Rust should use `wrapping_add` and `wrapping_mul` on `u32`. First eight unsigned words:

| Seed | Words |
| --- | --- |
| 0 | 1144304738, 1416247, 958946056, 627933444, 2007157716, 2340967985, 2642484575, 2787370982 |
| 1 | 2693262067, 11749833, 2265367787, 4213581821, 4159151403, 1207330352, 2632122864, 3095568220 |
| 0xDEADBEEF | 4043151706, 1147597007, 3315858022, 1538288752, 2042435954, 3600176436, 484360372, 1362401224 |

## P3 full trace mode

`--full` extends the legacy trace without changing its output. It adds all snapshot fields except the translation function, normalizes both frame path arrays, and preserves full bubble/context/quota objects. The full stream includes an initialization row with the number of random draws, one row for each tick, and return-value rows for `action` and `call`; every row records `randomCalls` consumed by that operation. It also synthesizes skin-cache frames for the bundled pajamas skin. Legacy mode retains its original fixtures and tick-only rows.

A `call` event uses `method` and an `args` array that omits the virtual `now` argument; the harness supplies the event timestamp. For `showNotice`, arguments are `[text, style, durationMs]`. `getFirstFramePaths` results are normalized. Supported method names are the engine's setters, `selectPose`, grab methods, `showNotice`, `popBubble`, `getFirstFramePaths`, `flushPersist`, and `dispose`; unknown methods fail rather than being silently skipped. Put `dispose` last.

```sh
GEMINI_CHAN_PLUGIN_DIR=/path/to/pinned-plugin node tests/oracle/trace.mjs --scenario tests/oracle/scenarios/p3-controls.json --seed 42 --full
GEMINI_CHAN_PLUGIN_DIR=/path/to/pinned-plugin node tests/oracle/p3/gen-trace.mjs --check
```

The generator requires plugin version 1.2.0 and runs each scenario in a fresh process for seeds 1, 42, and 0xDEADBEEF. It writes `crates/gc-engine/tests/vectors/trace.json`; `--output PATH` selects another output. Its `--check` regenerates and compares bytes. The committed traces are JS reference outputs, not evidence of Rust engine parity: the Rust engine and differential runner arrive in later work packages. All paths used by these scenarios are synthetic and the plugin is read-only.

## Legacy normalization contract

`at`, `pose`, `frameIndex`, `frameCount`, relative `frame` (`cache/` or `plugin/`), `pendingPose`, `bubble` (`id`, `text`, `style`), context displayed usage/limit/percent/text/cache hit, quota display pools/selected/low/tier/source/reset/stale, transition `mode`, active `skin`, and `working` are compared. Nulls are explicit. Unexpected frame paths fail instead of leaking absolute paths.

Excluded snapshot fields: `availableSkins` and `action` are plugin metadata, not state; `antigravityRunning`, `visibilityOverride`, `characterVisible`, `backgroundTasksActive` are environment/visibility inputs fixed by this harness; `activeWorkCategory`, `tool`, `modelName` and `poseLabel` are other display metadata not yet in this contract; `pendingFramePaths` and `framePaths` duplicate pose/frame identity and contain absolute paths; `poseLayout` is renderer geometry; bubble timestamps are scheduling internals and can be inferred from subsequent ticks; context `conversationId`, `modelName` and `available` are host identity/metadata (presence is represented by null); quota `updatedAt` and `selection` are input/selection metadata and `poolLabel` is localized plugin metadata (IDs are retained); `toy` and `showHelp` are unrelated to the covered scenarios; `config` is excluded except mode and active skin; `t` is a function. Extend this explicit contract and add scenario assertions before comparing any of those behaviors in P3.
