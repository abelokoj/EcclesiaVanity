//! Native Shell tactile UI modules styled after the `gallery-rs` reference design system.

pub mod controls;
pub mod icons;
mod parts;
pub mod search_anim;
pub mod theme;
pub(crate) mod workbench;

pub(crate) use workbench::{settings_window_view, workbench};
