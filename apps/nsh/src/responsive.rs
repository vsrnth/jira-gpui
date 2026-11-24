#![allow(dead_code, unused_imports)]

//! Reuse the framework-free layout policy.
#[path = "../../gpui/src/responsive.rs"]
mod implementation;
pub(crate) use implementation::*;
