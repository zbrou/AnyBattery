//! A tiny software renderer: smooth shapes drawn by us, letters drawn by GDI.
//!
//! It exists to keep the program small. Direct2D would load the graphics driver
//! into the process and cost ten times more memory than everything else together.

mod canvas;
mod text;

pub use canvas::{Canvas, Color, Rect};
pub use text::{Align, Font, TextPainter};
