//! CSV and access tabbed format integration test (one init per process).

use std::fs;

use wepics_server::config::log::{
    Ansi, Format, Level, LogConfig, OnError, Rotation, SinkConfig, SinkKind,
};
use wepics_server::logging;

#[test]
fn csv_headers_and_tabbed_access_rows() {
    let dir = tempfile::tempdir().unwrap();
    let csv_path = dir.path().join("app.csv");
    let tab_path = dir.path().join("access.tab");
    let access_csv_path = dir.path().join("access.csv");

    let mut cfg = LogConfig::defaults();
    cfg.level = Level::Info;
    cfg.on_error = OnError::Warn;
    cfg.default = vec!["csv_file".to_string()];

    cfg.sinks.insert(
        "csv_file".to_string(),
        SinkConfig {
            kind: SinkKind::File,
            level: Level::Info,
            format: Format::Csv,
            rotate: Rotation::Never,
            ansi: Ansi::Never,
            path: Some(csv_path.clone()),
        },
    );
    cfg.sinks.insert(
        "tab_file".to_string(),
        SinkConfig {
            kind: SinkKind::File,
            level: Level::Info,
            format: Format::Tabbed,
            rotate: Rotation::Never,
            ansi: Ansi::Never,
            path: Some(tab_path.clone()),
        },
    );
    cfg.sinks.insert(
        "access_csv".to_string(),
        SinkConfig {
            kind: SinkKind::File,
            level: Level::Info,
            format: Format::Csv,
            rotate: Rotation::Never,
            ansi: Ansi::Never,
            path: Some(access_csv_path.clone()),
        },
    );

    for (name, module) in cfg.modules.iter_mut() {
        module.level = Level::Info;
        module.sinks = if name == "access" {
            vec!["tab_file".to_string(), "access_csv".to_string()]
        } else {
            vec!["csv_file".to_string()]
        };
    }

    let guards = logging::init(&cfg).expect("logging initializes");

    tracing::info!(target: "wepics_server::indexer", answer = 42, "csv-event");
    tracing::info!(
        target: "wepics_server::access",
        ip = "1.2.3.4",
        host = "example.com",
        method = "GET",
        path = "/api",
        query = "a=1&sign=***",
        status = 200,
        bytes_in = 0_u64,
        bytes_out = 2048_u64,
        duration_ms = 32_u64,
        user_agent = "UA",
        referer = "-",
        origin = "-",
        "request"
    );

    drop(guards);

    let csv = fs::read_to_string(&csv_path).unwrap();
    let header = csv.lines().next().unwrap();
    assert_eq!(header, "timestamp,level,module,target,message,fields");
    assert!(csv.contains("csv-event"), "csv: {csv}");
    assert!(csv.contains("indexer"), "csv: {csv}");
    assert!(csv.contains(r#"{""answer"":42}"#), "csv: {csv}");
    assert!(csv.contains("server started"), "csv: {csv}");

    let tab = fs::read_to_string(&tab_path).unwrap();
    let row = tab
        .lines()
        .find(|line| line.contains("1.2.3.4"))
        .expect("access row");
    assert!(
        row.contains(
            "\t1.2.3.4 \t200 GET \t↓0 \t↑2.00K \t32ms \texample.com/api?a=1&sign=*** \t\"UA\" \t- \t-"
        ),
        "row: {row}"
    );
    assert!(tab.contains("server started"), "tab: {tab}");

    let access_csv = fs::read_to_string(&access_csv_path).unwrap();
    assert_eq!(
        access_csv.lines().next().unwrap(),
        "timestamp,ip,host,status,method,bytes_in,bytes_out,duration_ms,uri,user_agent,referer,origin"
    );
    assert!(
        access_csv
            .contains("1.2.3.4,example.com,200,GET,0,2048,32,example.com/api?a=1&sign=***,UA,-,-"),
        "access csv: {access_csv}"
    );
    assert!(
        access_csv.contains("server started"),
        "access csv: {access_csv}"
    );
}
