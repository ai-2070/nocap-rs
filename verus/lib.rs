#![feature(allocator_api, allocator_ext)]
#![allow(dead_code)]
use vstd::prelude::*;
pub mod cap_part;
mod protocol {
    pub const HEADER_SIZE: usize = 68;
    pub const TAG_SIZE: usize = 16;
    pub struct EventFrame;
    impl EventFrame { pub const LEN_SIZE: usize = 4; }
}
#[cfg(verus_only)]
mod models;
#[cfg(verus_only)]
mod lemmas;
mod counter;
