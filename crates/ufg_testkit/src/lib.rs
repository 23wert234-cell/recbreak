//! ufg_testkit — headless App builder, input player, state hash, counting
//! allocator (SPEC.md 1.1, 15.1). The only crate allowed `unsafe` (1.10), so
//! this crate has no `#![forbid(unsafe_code)]`.
pub mod alloc_count;
pub mod headless;
pub mod input;
pub mod state_hash;
