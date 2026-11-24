#![allow(dead_code, unused_imports)]

//! Reuse the framework-free Jira presentation mapping.
#[path = "../../gpui/src/presentation.rs"]
mod implementation;
pub(crate) use implementation::*;
