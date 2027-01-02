//! Runtime logging integration test.
//!
//! This file contains a single test on purpose: `tracing` installs a global
//! subscriber once per process, so all checks share one initialization.

use std::fs;

use wepics_server::config::log::{Format, Level, LogConfig, OnError, Rotation};
use wepics_server::logging;

#[test]
fn events_follow_module_routes_and_levels() {
    let dir = tempfile::tempdir().unwrap();
    let app_path = dir.path().join("app.log");
    let access_path = dir.path().join("access.log");

    let mut cfg = LogConfig::defaults();
    cfg.level = Level::Info;
    cfg.on_error = OnError::Warn;
    cfg.default = vec!["app_file".to_string()];

    for (name, module) in cfg.modules.iter_mut() {
        module.sinks = if name == "access" {
            vec!["access_file".to_string()]
        } else {
            vec!["app_file".to_string()]
        };
    }

    for (name, path) in [("app_file", &app_path), ("access_file", &access_path)] {
        let sink = cfg.sinks.get_mut(name).unwrap();
        sink.path = Some(path.clone());
        sink.level = Level::Info;
        sink.format = Format::Text;
        sink.rotate = Rotation::Never;
    }

    let guards = logging::init(&cfg).expect("logging initializes");

    tracing::info!(target: "wepics_server::indexer", "visible-indexer");
    tracing::debug!(target: "wepics_server::indexer", "hidden-debug");
    tracing::info!(target: "wepics_server::http", "visible-http");
    tracing::info!(target: "wepics_server::access", "visible-access");

    drop(guards);

    let app = fs::read_to_string(&app_path).unwrap();
    assert!(app.contains("indexer: visible-indexer"), "app log: {app}");
    assert!(app.contains("http: visible-http"), "app log: {app}");
    assert!(!app.contains("hidden-debug"), "app log: {app}");
    assert!(!app.contains("visible-access"), "app log: {app}");
    assert!(!app.contains("wepics_server::"), "app log: {app}");

    let access = fs::read_to_string(&access_path).unwrap();
    assert!(access.contains("visible-access"), "access log: {access}");
    assert!(!access.contains("visible-indexer"), "access log: {access}");
}
