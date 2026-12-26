# nocap-rs

Say what must always be true of a Rust function, as a Rust function:

```rust
use nocap::law;

#[law]
fn max_is_an_upper_bound(a: u64, b: u64) -> bool {
    a.max(b) >= a
}
```

`cargo nocap test` runs every law on generated values and gives each a verdict:

- `tested`: it returned `true` on every case tried. Evidence, not a proof.
- `refuted`: it returned `false` or panicked. The report gives small values that show it.
- `untested`: no case met its condition, or the run did not finish.

Exit status is 0 only if every law is tested and there is at least one.

**`cargo nocap` does not prove anything yet.** Outside it, a script has
[Verus](https://github.com/verus-lang/verus) prove a first theorem about a state machine in
[Net](https://github.com/ai-2070/net): applying a record never rolls an entry back to an
older version. [The spike](docs/spikes/0002-verus-and-creusot.md) says what that rests on
and what is still open. Verus is the engine the [plan](docs/plans/0001-foundation.md) builds on; Aeneas and Lean, the first choice, could not read
[the same code](docs/spikes/0001-aeneas-on-cap-part.md).

## Use

    [dev-dependencies]
    nocap = { git = "https://github.com/ai-2070/nocap-rs", features = ["std"] }

    cargo install --git https://github.com/ai-2070/nocap-rs cargo-nocap
    cargo nocap test

Put laws in a module under `#[cfg(test)]`. A parameter's type has to implement
`nocap::Value` and `Debug`. `#[law(when(condition))]` states a law only for values that
meet the condition. The values are the same on every run; `NOCAP_CASES` sets how many.
A law that never returns hangs the run.

## Net

[`docs/net-laws.md`](docs/net-laws.md) lists the laws about Net's capability-part receiver.
On Linux:

    bash scripts/net-laws.sh setup
    bash scripts/net-laws.sh test
    bash scripts/net-laws.sh mutants

The proof, on Linux or in Git Bash, with the Rust version `verus_rust` in `pins.toml`:

    bash scripts/verus.sh setup
    bash scripts/verus.sh prove
