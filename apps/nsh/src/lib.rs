#![cfg(any(target_os = "macos", target_os = "linux"))]

mod app;
mod config;
mod credential_store;
pub mod desktop;
#[cfg(any(target_os = "linux", test))]
mod desktop_integration;
mod diagnostics;
mod issues;
mod layout;
mod live_workspace;
mod local_data;
mod presentation;
mod sample_data;
mod secondary;
mod update;
mod workspace;

pub use app::App;

#[cfg(all(test, feature = "ui-automation"))]
#[path = "../tests/support/mod.rs"]
mod ui_test;

#[cfg(feature = "ui-automation")]
pub mod fixtures {
    use nsh_core::prelude::*;

    #[component]
    pub fn OnboardingRoot() -> impl IntoElement {
        crate::app::app_with_fixture(Some("onboarding".into()), None)
    }
    #[component]
    pub fn WorkspaceRoot() -> impl IntoElement {
        crate::app::app_with_fixture(Some("workspace".into()), None)
    }
    #[component]
    pub fn CompactRoot() -> impl IntoElement {
        crate::app::app_with_fixture(Some("workspace-compact".into()), None)
    }
    #[component]
    pub fn WideRoot() -> impl IntoElement {
        crate::app::app_with_fixture(
            Some("workspace-wide".into()),
            Some(crate::sample_data::FixtureData::Wide),
        )
    }
    #[component]
    pub fn StressRoot() -> impl IntoElement {
        crate::app::app_with_fixture(
            Some("workspace".into()),
            Some(crate::sample_data::FixtureData::Worst),
        )
    }
}
