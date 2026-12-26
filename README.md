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

`cargo nocap check` has [Verus](https://github.com/verus-lang/verus) prove theorems, for every
input. A theorem is a function with a contract whose doc comment starts with `THEOREM`:

```rust
/// THEOREM. Half of a number is not more than the number.
pub fn half(a: u8) -> (r: u8)
    ensures r <= a,
{
    a / 2
}
```

- `proved`: Verus proved it and everything else in the crate.
- `not proved`: its proof fails, or it passes but something it may rest on does not.
- `not read`: Verus did not check it, for example because its body is only assumed.

It then lists everything the proofs take for granted, with its place in the source. A proof is
worth no more than that list.

The first use is a state machine in [Net](https://github.com/ai-2070/net): whatever parts arrive
in whatever order, a stream does not go back to an older era while anything it holds is still
valid. [What is proved](docs/net-proofs.md) says so exactly, and what it rests on. The
[plan](docs/plans/0001-foundation.md) says what is next.

## Use

    [dev-dependencies]
    nocap = { git = "https://github.com/ai-2070/nocap-rs", features = ["std"] }

    cargo install --git https://github.com/ai-2070/nocap-rs cargo-nocap
    cargo nocap test

Put laws in a module under `#[cfg(test)]`. A parameter's type has to implement
`nocap::Value` and `Debug`. `#[law(when(condition))]` states a law only for values that
meet the condition. The values are the same on every run; `NOCAP_CASES` sets how many.
A law that never returns hangs the run.

For `check`, unpack the [Verus release](https://github.com/verus-lang/verus/releases) named in
[`pins.toml`](pins.toml) and set `NOCAP_VERUS_DIR` to its directory. The crate needs the matching
`vstd` as a dependency, `verify = true` under `[package.metadata.verus]`, and a canary: a proof of
`false` that has to fail, or the assumptions contradict each other. It goes where the assumptions
are in use:

    #[cfg(nocap_canary)]
    proof fn canary() ensures false {}

The search for theorems and assumptions reads every file of the package, and those it takes from
outside with `#[path]` or `include!`. It does not look at `#[cfg]`, so it can list too much. It does not look into dependencies. `assume` and `admit`
anywhere mean that nothing is proved.

A canary finds a contradiction only among what it uses. Name every axiom in it, and `reveal` every
opaque definition the axioms are about, those of `vstd` included.

## Net

[`docs/net-laws.md`](docs/net-laws.md) lists the laws about Net's capability-part receiver.
On Linux:

    bash scripts/net-laws.sh setup
    bash scripts/net-laws.sh test
    bash scripts/net-laws.sh mutants

The proof, on Linux or in Git Bash, with the Rust version `verus_rust` in `pins.toml`:

    bash scripts/verus.sh setup
    bash scripts/verus.sh prove
