//! JSON sink integration test (one test per process, like `logging_runtime`).

use std::fs;

use wepics_server::config::log::{Format, Level, LogConfig, OnError, Rotation};
use wepics_server::logging;

#[test]
fn json_sink_writes_structured_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.json.log");

    let mut cfg = LogConfig::defaults();
    cfg.level = Level::Info;
    cfg.on_error = OnError::Warn;
    cfg.default = vec!["app_file".to_string()];

    for module in cfg.modules.values_mut() {
        module.sinks = vec!["app_file".to_string()];
    }

    let sink = cfg.sinks.get_mut("app_file").unwrap();
    sink.path = Some(path.clone());
    sink.level = Level::Info;
    sink.format = Format::Json;
    sink.rotate = Rotation::Never;

    let guards = logging::init(&cfg).expect("logging initializes");
    tracing::info!(target: "wepics_server::indexer", answer = 42, "json-event");
    drop(guards);

    let text = fs::read_to_string(&path).unwrap();
    let line = text
        .lines()
        .rfind(|line| line.starts_with('{'))
        .expect("one JSON event");
    let value: serde_json::Value = serde_json::from_str(line).unwrap();

    assert_eq!(value["fields"]["message"], "json-event");
    assert_eq!(value["fields"]["answer"], 42);
    assert_eq!(value["target"], "indexer");
    assert!(text.contains("server started"));
}
