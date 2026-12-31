//! SPEC.md 3.6 — the channels. Every type is `Send + Sync + 'static`,
//! which is all lightyear's `Channel` trait requires.
#![forbid(unsafe_code)]

/// Ordered reliable, priority 10 (3.6): connection and match control.
pub struct Control;

/// Unordered reliable, priority 5 (3.6): events the client must not
/// lose.
pub struct Events;

/// Unordered unreliable, priority 1 (3.6): effects that may drop.
pub struct Fx;
