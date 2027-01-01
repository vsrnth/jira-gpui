//! Shared isolated NSH setup for local fixture tests.

use std::sync::Arc;

use nsh_core::element::JsError;
use nsh_engine::{Clock, EngineConfig};
use nsh_testing::{Headless, MemoryStorage, StubNetwork};
use time::macros::datetime;

pub fn start(config: EngineConfig) -> std::io::Result<Headless> {
    start_isolated(config).map(|(app, _, _)| app)
}

pub fn start_isolated(
    mut config: EngineConfig,
) -> std::io::Result<(Headless, Arc<StubNetwork>, Arc<MemoryStorage>)> {
    // Match the native screenshot clock so fixture ages and age sorting agree.
    config.clock = Clock::manual(datetime!(2026-08-17 12:00 UTC).into());
    let network = Arc::new(StubNetwork::default().with_clock(config.clock.clone()));
    let storage = MemoryStorage::new([]);
    config.network = Some(network.clone());
    config.storage = Some(storage.clone());
    config.websocket = None;
    config.refuse_connections = Some(Arc::new(|target| {
        JsError::Error(format!("UI test refused connection to {target}"))
    }));
    let mut app = Headless::start(config)?;
    if std::env::var_os("JIRA_NSH_TRACE").is_some_and(|value| value == "1") {
        app.observe(|step, batch| {
            let stdout = std::io::stdout();
            nsh_testing::print_batch(&mut stdout.lock(), step, batch);
        });
    }
    Ok((app, network, storage))
}
