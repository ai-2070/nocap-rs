//! A **law** is a pure Rust function that returns `true` for every input:
//!
//! ```
//! use nocap::law;
//!
//! #[law]
//! fn max_is_an_upper_bound(a: u64, b: u64) -> bool {
//!     a.max(b) >= a
//! }
//! # fn main() {}
//! ```
//!
//! The attribute leaves the function as it is and, under `cfg(test)`, adds a
//! test that runs it on generated values. `cargo nocap test` runs them all and
//! gives each law a verdict. The verdict `tested` is evidence, not a proof.
//!
//! What cannot be run on generated values is refused:
//!
//! ```compile_fail
//! #[nocap::law]
//! fn generic<T>(a: T) -> bool { true }
//! ```
//! ```compile_fail
//! #[nocap::law]
//! fn not_a_bool(a: u8) -> u8 { a }
//! ```
//! ```compile_fail
//! #[nocap::law]
//! fn a_pattern((a, b): (u8, u8)) -> bool { a == a && b == b }
//! ```
//!
//! Without the feature `std` this crate is only the attribute, and `no_std`.

#![cfg_attr(not(feature = "std"), no_std)]

pub use nocap_macros::law;

#[cfg(feature = "std")]
mod report;
#[cfg(feature = "std")]
pub mod run;
#[cfg(feature = "std")]
mod source;

#[cfg(feature = "std")]
pub use report::{Report, Verdict};
#[cfg(feature = "std")]
pub use source::{Source, Value};
