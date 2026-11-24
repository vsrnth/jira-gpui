#![allow(dead_code, unused_imports)]

//! Reuse the framework-free live_workspace implementation from the existing app.
#[path = "../../gpui/src/live_workspace.rs"]
mod implementation;
pub(crate) use implementation::*;
