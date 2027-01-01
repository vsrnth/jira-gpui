//! Expose a fixture root only. Never mount Jira Desk's live entry point.
use nsh_core::prelude::*;

pub type FixtureWindow = nsh_testing::WindowedRoot<jira_nsh::fixtures::WideRoot>;

// The NSH development host expects a module even for a Rust-only root.
#[native_module("jira-fixtures/native")]
fn native(_: &mut Registry) {}
