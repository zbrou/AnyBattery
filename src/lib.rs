//! Battery level of wireless peripherals, next to the clock.

#![cfg(windows)]

pub mod brand;
pub mod config;
pub mod drivers;
pub mod gfx;
pub mod hid;
pub mod i18n;
pub mod model;
pub mod report;
pub mod scan;
pub mod shell;
pub mod system;
pub mod trend;
pub mod ui;
pub mod win;
