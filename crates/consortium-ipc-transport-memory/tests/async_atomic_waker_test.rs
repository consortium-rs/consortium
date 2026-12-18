#![allow(
    clippy::multiple_unsafe_ops_per_block,
    clippy::undocumented_unsafe_blocks
)]

#[path = "async_atomic_waker/transport.rs"]
mod transport;

#[path = "common/sessions.rs"]
mod sessions;
