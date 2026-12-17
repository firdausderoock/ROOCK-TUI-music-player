# ROOCK progress log

Status values: pending · in_progress · blocked · verified. Evidence = commands actually run.

| Task | Owner | Status | Evidence / notes |
|---|---|---|---|
| T01 | lead | verified | rustup 1.100.1 installed (user-authorized); deps resolved in Cargo.lock; contracts in src/types.rs, src/audio/buffer.rs; docs/ARCHITECTURE.md; fixtures via scripts/gen_fixtures.sh; `cargo build`/`cargo test` pass (config + tap tests) |
| T02 | audio | in_progress | worktree ../roock-wt/audio |
| T03 | dsp | in_progress | worktree ../roock-wt/dsp |
| T04 | tui | in_progress | worktree ../roock-wt/tui |
| T05 | library | in_progress | worktree ../roock-wt/library (+T09 metadata) |
| T06 | lead | in_progress | app loop written (src/app.rs); awaiting merges |
| T07–T16 | — | pending | |

## Blockers / gaps
- WavPack/WMA/DSD: no pure-Rust decoder in stack → unsupported (optional formats).
- Opus relies on symphonia-opus 0.1.3 (young crate); verified only by fixture tests.
- License: pending owner decision (no LICENSE file).
