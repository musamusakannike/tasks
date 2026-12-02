//! Pure Rust domain logic for Codiac Tasks.
//! No UI dependencies; all time-dependent logic accepts an injected clock.

pub mod achievements;
pub mod balance;
pub mod focus;
pub mod models;
pub mod parser;
pub mod quests;
pub mod recurrence;
pub mod streaks;
pub mod xp;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
