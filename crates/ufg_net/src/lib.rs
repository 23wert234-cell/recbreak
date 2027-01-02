//! ufg_net — protocol registration, client and server network plugins, lag history (SPEC.md 1.1).
#![forbid(unsafe_code)]

pub mod channels;
pub mod connection;
pub mod lag;
pub mod messages;
pub mod prediction;
pub mod protocol;
