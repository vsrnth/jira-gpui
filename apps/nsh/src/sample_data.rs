#![allow(dead_code, unused_imports)]

//! Reuse the deterministic local preview fixtures.
#[path = "../../gpui/src/sample_data.rs"]
mod implementation;
pub(crate) use implementation::*;
