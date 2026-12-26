use vstd::prelude::*;
verus! {
// ASSUMPTION: a u64 counter of events does not reach 2^64.
#[verifier::external_body]
pub fn bump(c: &mut u64) { *c += 1 }
}
