#![allow(dead_code, unused_imports)]

//! Reuse the framework-free local_data implementation from the existing app.
#[path = "../../gpui/src/local_data.rs"]
mod implementation;
pub(crate) use implementation::*;
