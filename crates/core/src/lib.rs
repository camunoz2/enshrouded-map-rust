//! Storage and data model for Embervale Notes.
//!
//! Coordinates are the wiki's / game's world coordinates: `x` grows east,
//! `y` grows north, both in `0..=WORLD_SIZE`.

pub mod db;
pub mod error;
pub mod models;
pub mod seed;

pub use db::Db;
pub use error::{Error, Result};

/// Width and height of the Embervale world in world units.
pub const WORLD_SIZE: f64 = 10240.0;
