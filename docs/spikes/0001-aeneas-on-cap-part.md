# Spike: can Aeneas read Net's `cap_part`?

Milestone 0 of [the foundation plan](../plans/0001-foundation.md), run on 2026-12-24
with the versions in [`pins.toml`](../../pins.toml).

**Answer: the receiver, no.** Charon reads all of it. Aeneas does not translate
`CapPartReceiver::receive` without a rewrite of the code, which is the condition the plan
set for stopping and choosing the engine again. Some smaller functions do translate.

## What happened

`EntryKey::derive` has to be opaque in every run: the generic types under BLAKE2 cannot be
ordered by Aeneas, and everything that hashes a key fails with it. This costs nothing. A
proof should hold for any hash function.

| Module | Net as it is |
|---|---|
| `header` | Translated, 11 functions without a body, among them `decode_prefix` and `encode_into` |
| `record` | Translated, 6 functions without a body, `pack_records` among them |
| `receiver` | Aeneas stops with an internal error, no output |
| `emit` | Aeneas stops with an internal error, no output |

Two spellings account for the stop in the receiver: a method passed as a function value
(`is_some_and(Bitmap::is_full)`) and `Iterator::copied`. Both have an equivalent
(`|b| b.is_full()`, `map(|x| *x)`). A copy of Net with those edits passes Net's 47
`cap_part` unit tests, and gives:

| Method | Functions without a body | External models |
|---|---|---|
| `missing` | 0 | 16 |
| `refuse_record` | 0 | 23 |
| `touch` | 0 | 24 |
| `update_completeness` | 1 | 36 |
| `evict_stream` | 1 | 43 |
| `drop_partial` | 1 | 47 |
| `expire_partials` | 2 | 48 |
| `supersede_partials` | 2 | 51 |
| `start_era` | 2 | 61 |
| `tick` | 3 | 62 |
| `apply_record` | 3 | 62 |
| `apply_slice` | 6 | 83 |
| `receive` | 10 | 121 |

The counts include what a method calls. A function without a body is a `sorry` in the
generated Lean: nothing can be proved about it.

## What stands in the way

- Changing `self` inside a `for` or `while` loop: `start_era`, `supersede_partials`,
  `expire_partials`, `update_completeness`, `evict_stream`.
- Branches that join while borrows are live: `receive_inner`, `apply_record`, `apply_slice`.
- Leaving an outer loop from an inner one: `pack_records`, `renew_held`. Documented by Aeneas.
- The signer callback: every emitter method that takes a `Signer<'_>`.

These are ordinary Rust, and the first two are most of the receiver.

Of the 121 external models of `receive`, 48 are `Debug`, `Hash`, comparison and `Clone`
instances. Most of the rest are `HashMap`, `BTreeMap`, `VecDeque` and iterator adapters.

## What this does not say

- Nothing was proved, and no generated Lean was compiled.
- Only this release was tried. The errors were not reported upstream, and how much of the
  receiver would have to change was not measured.

## Repeating it

On Linux, from the repository root (`spike.yml` does the same in CI):

    bash scripts/spike.sh setup
    bash scripts/spike.sh run receiver crate::cap_part::receiver
    bash scripts/spike.sh probe
