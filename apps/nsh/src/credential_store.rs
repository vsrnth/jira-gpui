#![allow(dead_code, unused_imports)]

//! Reuse the framework-free credential_store implementation from the existing app.
#[path = "../../gpui/src/credential_store.rs"]
mod implementation;
pub(crate) use implementation::*;
