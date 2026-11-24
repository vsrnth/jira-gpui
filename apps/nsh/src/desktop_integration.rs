#![allow(dead_code, unused_imports)]

//! Reuse AppImage registration for the existing Jira Desk desktop identity.
#[path = "../../gpui/src/desktop_integration.rs"]
mod implementation;
pub(crate) use implementation::*;
