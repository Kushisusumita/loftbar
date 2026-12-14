//! Loftbar's domain: what the panel is and how it behaves.
//!
//! Everything here is pure. State changes go through [`update::update`], which turns a
//! message into a new state and a list of effects for the outside world to carry out;
//! what a window shows comes from the [`view`] functions, which turn state into
//! [`scene::Scene`]s. Neither touches the file system, the clock or Windows.
#![forbid(unsafe_code)]

pub mod color;
pub mod config;
pub mod geom;
pub mod i18n;
pub mod icons;
pub mod menu;
pub mod model;
pub mod names;
pub mod release;
pub mod scene;
pub mod state;
pub mod svg;
pub mod target;
pub mod theme;
pub mod update;
pub mod view;
pub mod wall;

/// The version of the application, as releases are numbered.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
