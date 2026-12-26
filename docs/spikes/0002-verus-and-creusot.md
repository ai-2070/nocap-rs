# Spike: can Verus or Creusot verify Net's capability-part receiver?

The question [the Aeneas spike](0001-aeneas-on-cap-part.md) left open, on the same commit of
Net, 2026-12-24 to 26. Versions are in [`pins.toml`](../../pins.toml). This is the state at the
end of the spike; [what is proved now](../net-proofs.md) goes further.

**Answer: Verus, yes.** It reads everything `CapPartReceiver::receive` runs, after small edits,
and it has proved a first theorem about `apply_record`. Creusot reads more of the code
unedited, but lacks contracts for most of what the receiver does with maps. No proof was tried
with it.

**Recommendation: Verus.** It is the one with a proof to show, and what `receive` still needs
looks like more of the same work. Creusot is not ruled out.

## Verus

### What it reads

| Receiver, 52 functions | Read |
|---|---|
| Net's bodies as they are | 20 |
| Plus contracts for library functions Verus has none for | 31 |
| Plus small edits and seven more contracts | 44 |
| Plus the remaining edits | 49 |

`entries`, `partial_bytes` and `wants` are not read, because of `flat_map`. They only read
state. The emitter is not read: its signer is a `dyn` with more than one trait, which also
stopped Aeneas.

The edits and the proof together are [`annotate.patch`](../../verus/annotate.patch) and
[`alone.patch`](../../verus/alone.patch), 178 lines added and 100 removed. 27 of the removed
lines are error message attributes, dropped only in the copy Verus reads. The edits to code
are mostly loops over collected keys in place of `values_mut` and `retain`, and
`contains_key` with `insert` in place of `or_insert_with`. The patched receiver passes Net's
47 `cap_part` tests and nocap's 13 laws. That is evidence that it behaves the same, not proof.

### What is proved

For every receiver that satisfies the invariant, every record and every version,
`apply_record` returns, does not panic, and:

- **No rollback.** An entry held before and after the call keeps its version, or has the
  version of the record, which is strictly newer.
- **The invariant holds again.** In every stream, `held_bytes` is the sum of the body lengths
  and within `max_stream_bytes`, and entries and tombstones together are within
  `max_entries_per_stream`.

The seven functions it is built on are proved with it: `insert_entry`, `remove_entry`,
`is_stale`, `supersede_partials`, `remove_partial`, `refuse_record`, and `drop_partial` for
the case `apply_record` uses. A run takes a few seconds. Five broken versions of the code
were tried, such as `>` for `>=` in `is_stale`, and the proof fails for each.

### What the proof rests on

- Verus and its solver, and Verus's own contracts for the standard library.
- The contracts in [`models.rs`](../../verus/models.rs), written by hand: `Bytes`, `Option`,
  `mem::take`, `HashMap::get_mut` and `retain`, `VecDeque`, `BTreeSet::first`. A wrong one
  can make a false theorem pass.
- The derived `Hash` of the three key types is deterministic and agrees with `==`.
- The event counters do not reach 2^64.
- `max_stream_bytes` is at most half of `usize::MAX`.
- Every function outside the eight is assumed to return without a panic and to change only
  what its signature lets it. None of them has a contract, so nothing else about them is used.

### What is not proved

- That a receiver always satisfies the invariant. `apply_record` keeps it; that `new`
  establishes it and the other methods keep it is only tested, by nocap's laws.
- `receive` as a whole. That needs `apply_slice`, `start_era`, `update_completeness` and
  `receive_inner`. Fencing over any sequence of parts follows only from that.
- That an entry which left and came back is not older. The theorem compares one call's before
  and after.
- That `missing_ranges`, `apply_slice`, `receive_inner` and `revision_wants` terminate.

### A trap

An early version assumed that the key types hash well without saying what `==` means for
them. The two contradict each other in Verus, and it then accepted every statement, false
ones included, with no error. So `models.rs` ends in a canary, a proof of `false` that has
to fail, and `verus.sh prove` rejects a run in which it passes. A failing canary does not show
that the assumptions are consistent, only that Verus did not find a contradiction. Any engine
nocap-rs builds on needs the same check.

## Creusot

Version 0.16.0, on `nightly-2026-10-26`, in GitHub Actions. It was asked only to translate:
no prover ran.

It first stops at the types. Every type that is compared needs its `DeepModel` trait, 31 in
this module, and `Bytes` cannot be given it from outside its crate. With opaque models added by
a script, a stand-in for `Bytes` and four private constants made public, and no function body
edited:

| Receiver, 52 functions | |
|---|---|
| Read, every call has a contract | 18 |
| Read, but some call has no contract | 22 |
| Not read | 12 |

- **Read is not provable.** Creusot gives a function without a contract a precondition that
  cannot be met. `HashMap` has contracts for iteration only, so `get`, `get_mut`, `insert`,
  `remove`, `entry` and `len` are missing. `BTreeMap` and `BTreeSet` have none. The 22
  include `apply_record`.
- **All 12 stop for the same reason:** an iterator without a contract, such as `HashMap::keys`.
  They include `receive_inner`, `apply_slice`, `start_era` and `tick`. Creusot stops at the
  first such error, so there may be more behind it.
- **The emitter** was not settled. Its signer gives a warning and not an error, but a missing
  iterator contract stops the module first.

Verus reads fewer bodies unedited, 20, but its library covers these maps and sets. The two
tables do not compare like for like: Verus rejects a call without a contract, and Creusot
reads it with a warning.

Creusot would become the better choice if contracts for the maps were written for it, or if
keeping Net's code unedited mattered more than getting to proofs soon. The scripts for this
half are not kept in the repository.

## Repeating it

On Linux or in Git Bash, from the repository root (`ci.yml` does the same):

    bash scripts/verus.sh setup
    bash scripts/verus.sh prove
    bash scripts/verus.sh mutants
    bash scripts/verus.sh read
    bash scripts/verus.sh same
