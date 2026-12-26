# Plan: nocap-rs foundation — laws in Rust, proofs with Verus

Milestones 0 to 2 were planned for Aeneas and Lean. [The first spike](../spikes/0001-aeneas-on-cap-part.md)
ruled that out, [the second](../spikes/0002-verus-and-creusot.md) recommended Verus, and Verus
is the engine since 2026-12-26. The rest of the plan is rewritten for it.

## Goal

- Generation fencing proved about Net's real `CapPartReceiver::receive`, for any sequence of
  parts, not only tested.
- `cargo nocap check` gives one verdict per theorem and lists what each rests on.
- First target: Net's `net-mesh-wire`, module `cap_part`.

## Constraints

- No kernel and no front end of our own: Verus reads the Rust, its solver checks.
- A law is a Rust `fn(..) -> bool` and is tested. A theorem is a Verus contract on Net's own
  function. Each theorem names the law it covers, and both are kept: the law still runs where
  the proof makes an assumption.
- Net's code is edited only where Verus cannot read it. The edited receiver passes Net's tests
  and all the laws.
- Everything assumed is written in `verus/models.rs` or marked `external_body`, and is listed
  in the write-up. No `assume` and no `admit` in a proof.
- Every run includes a canary, a proof of `false` that has to fail. Every theorem has mutants:
  broken versions of the code for which its proof has to fail.
- Every tool version is pinned in `pins.toml`.

## Layout

- `crates/nocap`, `crates/nocap-macros`: `#[law]` and helpers.
- `crates/cargo-nocap`: `test` and `check`.
- `net/`: the laws. `verus/`: the patches with the contracts, and the models of libraries.
- `scripts/`: what runs them against the pinned commit of Net.

## Milestones

0. Spike, before anything is built. Run Charon and Aeneas on `cap_part` in a container. Record what is rejected and how long the external template is. If the receiver must be rewritten to be read, stop and revisit the engine.
1. Workspace, `#[law]`, and `cargo nocap test`: laws run on generated values, with verdicts `tested` and `refuted`.
2. First Net laws, on a Net branch: `inv()` for the receiver; `inv` kept by `receive` and `tick`; fencing with its lapse condition; memory bounded by the profile; whole entries only.
3. Fencing for one call. Contracts for everything `receive` runs, and on `receive` itself: it
   does not panic, it keeps the invariant, a part of an older era changes no entry until the
   stream has lapsed, and no entry goes back to a version older than one held, removed or
   refused.
4. Fencing for any sequence. `new` establishes the invariant and every method that changes the
   receiver keeps it, so the theorems hold for every receiver there can be. From that, the era
   of a stream never goes back while the stream is held and has not lapsed.
5. `cargo nocap check`: runs Verus with the canary, reports `proved`, `not proved` or `not read`
   per theorem, and prints the assumptions. It replaces the `prove` part of `scripts/verus.sh`.
6. Into Net: the contracts on a branch of Net behind a `cfg`, and a CI job there. Needs an
   agreement with Net first.

## Done means

- From a clean checkout, CI proves the theorems of milestones 3 and 4 about the pinned Net.
- Breaking the fencing branch makes the proof fail.
- The write-up lists every assumption, and a reader can find each one in the code.

## Out of scope for now

- `NetSession`, the ring buffer, crypto, and anything that needs a hand-written model of Net.
- Termination of the loops in `receive`, delivery, and timing.
- Kani for the codecs, claim hashes, a kernel of our own.

## Open questions

- Laws and contracts need private state, so they belong in Net's wire crate behind a `cfg`.
  Until a Net branch is agreed, they are kept here as an overlay on a pinned Net commit, and
  Net is not touched.

## Outcome so far

- **0, done.** Aeneas does not translate the receiver without a rewrite. Verus reads it after
  small edits.
- **1, done.** There is a third verdict, `untested`, for a law whose condition no case met.
- **2, done**, as an overlay in `net/`, not on a branch of Net. See
  [the laws](../net-laws.md).
- **3 and 4, done.** See [what is proved](../net-proofs.md) and what it rests on.
- **5, done.** A theorem is a function whose doc comment starts with `THEOREM`. The verdict is
  `proved` only if nothing in the whole run fails, because Verus does not say which proofs a
  theorem uses. The canary has a run of its own.
- **6, in review:** [ai-2070/net#1794](https://github.com/ai-2070/net/pull/1794). The contracts are
  attributes behind `verus_only` in Net's source, and the invariant and lemmas a package beside it.
  Once it is merged, `verus/` and the proof part of `scripts/verus.sh` can go.
