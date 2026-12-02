//! Pure Rust domain logic for Codiac Tasks.
//! No UI dependencies; all time-dependent logic accepts an injected clock.

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
