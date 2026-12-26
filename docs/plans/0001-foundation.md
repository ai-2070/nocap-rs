# Plan: nocap-rs foundation — laws in Rust, proofs in Lean

## Goal

- `cargo nocap check` gives one verdict per law about real Rust code: proved, open, invalid-proof, refuted or unsupported.
- First target: Net's `net-mesh-wire`, module `cap_part` (receiver, emitter, part codec).
- Exit 0 only when every law is proved; each verdict lists what it rests on.

## Constraints

- No kernel and no front end of our own: Charon and Aeneas translate, Lean checks.
- A law is a Rust `fn(..) -> bool`. Its Lean statement is generated, never written by hand.
- A proof is a Lean file. No `sorry`, no `native_decide`, no new axioms.
- Verified code is safe and pure: no `unsafe`, interior mutability, statics, I/O or async.
- `crates/nocap` is `no_std` with no dependencies; a checked crate depends on nothing else.
- Every tool version is pinned in one file, and that file is the calculus id.

## Layout

- `crates/nocap`, `crates/nocap-macros`: `#[law]` and helpers.
- `crates/cargo-nocap`: `check`, `test`, `doctor`.
- `lean/Nocap`: models of std, and the audit for `sorry` and axioms.
- In Net: `wire/src/cap_part/laws.rs`, and `wire/formal/` for generated Lean, models and proofs.

## Milestones

0. Spike, before anything is built. Run Charon and Aeneas on `cap_part` in a container. Record what is rejected and how long the external template is. If the receiver must be rewritten to be read, stop and revisit the engine.
1. Workspace, `#[law]`, and `cargo nocap test`: laws run on generated values, with verdicts `tested` and `refuted`.
2. First Net laws, on a Net branch: `inv()` for the receiver; `inv` kept by `receive` and `tick`; fencing with its lapse condition; memory bounded by the profile; whole entries only.
3. `cargo nocap check`: Charon, Aeneas, generated `Laws.lean`, `lake build`, audit, report.
4. Models of the std APIs the receiver reaches, each named in the verdicts that use it.
5. First proofs: `inv` holds for a new receiver and survives `receive`; then fencing.
6. CI on Linux: pins, a drift check on the generated Lean, `--against` a saved report.

## Done means

- From a clean checkout, CI reports `inv` preservation and fencing as `proved` about the real `receive`.
- Breaking the fencing branch in a scratch copy turns that law `refuted` or `invalid-proof`.
- Two runs on the same input give the same report.

## Out of scope for now

- `NetSession`, the ring buffer, crypto, and anything that needs a hand-written model of Net.
- Kani for the codecs, comparing the generated Lean with the compiled Rust, claim hashes, a kernel of our own.

## Open questions

- Laws need private state, so they belong in Net's wire crate behind a `cfg`. Until a Net branch is agreed, they are kept here as an overlay on a pinned Net commit, and Net is not touched.
- Charon and Aeneas have no Windows binaries. The driver uses Docker: the only WSL distribution on the first development machine is Docker's own.

## Outcome so far

- **0, done: the answer is no.** Aeneas does not translate the receiver without a rewrite, so
  the plan's stop applies to milestones 3 to 6. See
  [the spike](../spikes/0001-aeneas-on-cap-part.md). [A second spike](../spikes/0002-verus-and-creusot.md)
  tried Verus and Creusot and recommends Verus. The choice is not made.
- **1, done.** There is a third verdict, `untested`, for a law whose condition no case met.
- **2, done**, as an overlay in `net/`, not on a branch of Net. See
  [the laws](../net-laws.md).
- **3 to 6, not started.** They are written for Lean and need rewriting for another engine.
  The second spike proved one theorem with Verus, by a script. `cargo nocap check` does not
  exist.

Where the build differs: there is no `doctor` command and no `lean/`, since both depend on
the engine. The spike ran in GitHub Actions and in a container; there is no driver for it.
