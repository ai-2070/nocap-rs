# Laws about Net's capability-part receiver

[`net/receiver_laws.rs`](../net/receiver_laws.rs) states them; `scripts/net-laws.sh`
runs them against the commit of Net in [`pins.toml`](../pins.toml). They are **tested, not
proved**: each holds on the values tried. [Some of what they say is also proved](net-proofs.md).

| Law | Says |
|---|---|
| `receive_`, `tick_`, `forgetting_keeps_the_invariant`, `a_new_receiver_...` | The derived fields agree with the state they are derived from, and no budget of the profile is exceeded |
| `an_older_era_is_fenced` | Until everything held of a stream has lapsed, a part of an older era is not taken in and changes no entry |
| `a_version_never_goes_back` | Within a standing era, no entry returns at a version older than the one held, removed or refused |
| `only_whole_entries_are_held` | A held entry is one the origin announced, whole and of a single version |
| `taking_a_part_in_twice_changes_nothing` | A part that was taken in is a duplicate when it comes again |
| `a_tick_removes_what_has_expired` | A tick removes the expired entries and no others, with the exception below |
| `unfinished_entries_are_bounded` | What is buffered of unfinished entries is bounded by the profile |
| `wants_name_what_is_missing` | The `Want`s name exactly the missing parts, within the bounds of the wire format |
| `what_decodes_encodes_back` | Damage to a part never makes the decoder panic, and what it accepts encodes back to the same bytes |
| `no_trace_panics` | No sequence of parts, waits, ticks and forgets makes the receiver panic |

## What they assume

- The caller verified every part, and an origin gives a version of an entry one body.
- One small profile, up to three origins and two peers, seven entries, up to 40 steps.

## Whether they would notice

`scripts/net-laws.sh mutants` breaks the receiver in eight ways, one at a time, and names
the law that has to be refuted. Four of the eight were missed at first. The values were too
short and too contradictory to reach the budgets, and were changed until all were caught.

## Found

**An expired entry can outlive a tick after the wall clock steps back.** `tick` sweeps once
per unix second and remembers which one. If the clock steps back, a part arrives that
expires by that second, and the clock returns to it, the next tick does not sweep, and the
entry stays until the second after. The comment on `tick` says a clock step either way is
covered. It lasts at most until the next second in which `tick` runs. A test without nocap
shows the same. Fixed in Net by
[#1792](https://github.com/ai-2070/net/pull/1792); the pinned commit is older.
