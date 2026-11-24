#![allow(dead_code, unused_imports)]

//! Reuse the framework-free privacy-safe diagnostics sink implementation.
#[path = "../../gpui/src/diagnostics.rs"]
mod implementation;
pub(crate) use implementation::*;
