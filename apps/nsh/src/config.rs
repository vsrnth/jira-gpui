#![allow(dead_code, unused_imports)]

//! Reuse the framework-free config implementation from the existing app.
#[path = "../../gpui/src/config.rs"]
mod implementation;
pub(crate) use implementation::*;
