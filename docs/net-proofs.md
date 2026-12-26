# What is proved about Net's capability-part receiver

> **Do not rely on the copy of the proof in this repository.** Two of its axioms,
> `entry_keys_order` and `stream_ids_order` in `verus/models.rs`, contradict Verus's library:
> `false` follows from them once `obeys_cmp_partial_ord` and `obeys_cmp_ord` are revealed, and the
> canary did not reveal them. The proof in Net does without them, and the same theorems hold there:
> [ai-2070/net#1794](https://github.com/ai-2070/net/pull/1794).

[Verus](https://github.com/verus-lang/verus) proves the statements below about the code of
`CapPartReceiver` at the commit of Net in [`pins.toml`](../pins.toml), after the edits in
[`annotate.patch`](../verus/annotate.patch). They hold for every input and every receiver, not
only for the values the [laws](net-laws.md) try.

    bash scripts/verus.sh setup
    bash scripts/verus.sh prove      # the proof: `cargo nocap check` on the edited receiver
    bash scripts/verus.sh mutants    # 21 broken versions; the proof has to fail for each
    bash scripts/verus.sh same       # Net's tests and the laws on the edited receiver

The proof is moving into Net, on its current code and without a patch:
[ai-2070/net#1794](https://github.com/ai-2070/net/pull/1794). What follows is about the pinned
commit, which is older than the fix below.

## The theorems

**Any sequence of calls** (`any_calls` in [`fencing.rs`](../verus/fencing.rs)). Take a receiver,
a stream, and any parts, ticks and forgets in any order, with any losses and repeats. As long as
the stream stays held, and no part of an older era arrives after everything known of the stream
has expired:

- the era of the stream does not go back;
- the stream holds no entry of an older era that it did not hold, at that version, at the start.

**One part** (the contract of `receive`):

- **Fencing.** While anything held of a stream has not expired, a part of an older era is not
  accepted and changes no entry, tombstone or refusal of the stream.
- **No going back.** Otherwise, an entry held afterwards was held before at the same version, or
  has the version of the part, and that is newer than the version of the entry, tombstone or
  refusal that was known.
- **Other streams** may be evicted to make room. If they are still held, nothing known of them
  has changed.
- It does not panic.

**The invariant.** It holds for a new receiver and after every method that changes one: the byte
count is right and within its budget, entries and tombstones are within theirs, the part bitmaps
count right, every unfinished entry belongs to a tracked revision of the standing era, and the
era sweep has run if it was due.

**Decoding.** A part that `Part::decode` accepts has its part number and slice index in range,
which `receive` requires.

## What the proofs do not say

- **A removed entry can come back within an era**, once its tombstone is gone: see below.
- After a stream is evicted, forgotten or idle for long enough, nothing is remembered of it, and
  an older era can start.
- That a part is what the origin signed. The caller checks signatures.
- That the loops in `receive_inner` and `apply_slice` end.
- Completeness, the `Want`s, the limits per peer, and everything about the emitter.
- That the edited receiver behaves as Net's. Net's 47 `cap_part` tests and the 13 laws pass on
  it, which is evidence, not proof.

## What they rest on

`prove` lists every one of these with its place in the source. It lists a little too much rather
than too little: `missing_ranges` and `revision_wants` are there, but outside the proof.

- Verus, its solver, and its contracts for the standard library.
- The contracts in [`models.rs`](../verus/models.rs), written by hand: `Bytes`, some of `Option`,
  `mem::take`, `div_ceil`, `split_first_chunk`, `HashMap::get_mut` and `retain`, `or_default`,
  parts of `VecDeque`, `BTreeSet::first`. A wrong one can make a false theorem pass.
- The derived `Hash` of the three key types is deterministic and agrees with `==`, and the
  derived `Ord` of the two that are sorted is a total order.
- The counters of events do not reach 2^64.
- The profile leaves room in a `usize`: `max_stream_bytes` is at most half of `usize::MAX`, and
  `max_parts_per_stream` at least 65,535 below it.
- `EntryRecord::decode_exact`, `EntryRecord::entry_key`, `Part::is_refresh`, `read_header` and
  `decode_records` return without a panic, and so does the default `KindInterest`. Nothing else is
  used about them, nor about the values of three constants. Every other function without a proof
  is kept out: Verus refuses a proof that uses one.

Nothing counts as proved if the source contains `admit` or `assume`, or if the canary, a proof
of `false`, passes. A failing canary rules out most contradictions among the assumptions, not all.

## Found while proving

**At the entry cap, a removed entry can come back.** When a stream is full and a tombstone
arrives for an entry it does not hold, the receiver drops its refusal of that entry and does not
remember the tombstone. If room appears and an older revision with that entry arrives late, the
entry is taken in. The stream then reports itself complete, and refreshes keep extending the
entry. A test without nocap shows it on Net's unmodified code: with a cap of one entry the
removed entry is held, with a cap of eight it is not. The comment in `apply_record` says the
tombstone is not remembered; the one on `refuse_record` says that an older record cannot come
back. Fixed in Net by
[#1792](https://github.com/ai-2070/net/pull/1792).
