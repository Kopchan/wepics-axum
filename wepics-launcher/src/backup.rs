//! Database backups taken before installers replace an existing installation.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::config::Layout;

/// Reads `[path] database` from a server configuration file.
pub fn database_path_from_server_config(path: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(path).ok()?;
    let parsed: toml::Table = toml::from_str(&text).ok()?;
    let path = parsed.get("path")?.as_table()?;
    let database = path.get("database")?.as_str()?.trim();
    if database.is_empty() || database.eq_ignore_ascii_case(":memory:") {
        return None;
    }
    Some(PathBuf::from(database))
}

/// Resolves the database path from the server config when configured, falling
/// back to the launcher layout.
pub fn resolve_database_path(layout: &Layout) -> PathBuf {
    if let Some(path) = database_path_from_server_config(&layout.server_config()) {
        if path.is_absolute() {
            return path;
        }
        return layout.install_dir.join(path);
    }
    layout.database_path.clone()
}

/// Creates a consistent SQLite snapshot in a `Backups` folder beside the
/// database (or in `output_dir`). Returns `Ok(None)` when the database does not
/// exist yet, for example on a fresh install.
pub fn backup_database_file(
    database: &Path,
    output_dir: Option<&Path>,
    label: Option<&str>,
) -> Result<Option<PathBuf>> {
    if !database.is_file() {
        return Ok(None);
    }
    let parent = database
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let directory = match output_dir {
        Some(dir) => dir.to_path_buf(),
        None => parent.join("Backups"),
    };
    fs::create_dir_all(&directory)
        .with_context(|| format!("cannot create backup folder {}", directory.display()))?;

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let label = label.and_then(sanitize_label);
    let base = match label {
        Some(label) => format!("wepics-{label}-{stamp}"),
        None => format!("wepics-{stamp}"),
    };
    let mut destination = directory.join(format!("{base}.db"));
    let mut suffix = 2_u32;
    while destination.exists() {
        destination = directory.join(format!("{base}-{suffix}.db"));
        suffix += 1;
    }

    let escaped = destination.to_string_lossy().replace('\'', "''");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("cannot create database backup runtime")?;
    let result = runtime.block_on(async {
        let options = SqliteConnectOptions::new()
            .filename(database)
            .create_if_missing(false)
            .busy_timeout(Duration::from_secs(30));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .with_context(|| format!("cannot open {}", database.display()))?;
        let result = sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM INTO '{escaped}'")))
            .execute(&pool)
            .await;
        pool.close().await;
        result
            .map(|_| ())
            .with_context(|| format!("cannot snapshot {}", database.display()))
    });
    if let Err(err) = result {
        let _ = fs::remove_file(&destination);
        return Err(err);
    }
    let size = fs::metadata(&destination)
        .with_context(|| format!("cannot inspect {}", destination.display()))?
        .len();
    if size == 0 {
        let _ = fs::remove_file(&destination);
        bail!("database backup {} is empty", destination.display());
    }
    Ok(Some(destination))
}

/// Backs up the database configured for an existing installation layout.
pub fn backup_layout_database(layout: &Layout, label: Option<&str>) -> Result<Option<PathBuf>> {
    let database = resolve_database_path(layout);
    backup_database_file(&database, None, label)
}

fn sanitize_label(label: &str) -> Option<String> {
    let cleaned: String = label
        .trim()
        .trim_start_matches('v')
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let cleaned = cleaned.trim_matches(['.', '_', '-']).to_string();
    (!cleaned.is_empty()).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_database(path: &Path) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let options = SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true);
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(options)
                .await
                .unwrap();
            sqlx::query("CREATE TABLE sample (value TEXT NOT NULL)")
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO sample (value) VALUES ('preserved')")
                .execute(&pool)
                .await
                .unwrap();
            pool.close().await;
        });
    }

    fn read_sample(path: &Path) -> String {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let options = SqliteConnectOptions::new()
                .filename(path)
                .read_only(true);
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(options)
                .await
                .unwrap();
            let value: String = sqlx::query_scalar("SELECT value FROM sample LIMIT 1")
                .fetch_one(&pool)
                .await
                .unwrap();
            pool.close().await;
            value
        })
    }

    #[test]
    fn backs_up_a_consistent_snapshot_beside_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("wepics.db");
        create_database(&database);

        let backup = backup_database_file(&database, None, Some("v0.3.0"))
            .unwrap()
            .expect("backup path");
        assert_eq!(backup.parent().unwrap(), database.parent().unwrap().join("Backups"));
        let name = backup.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("wepics-0.3.0-"));
        assert!(name.ends_with(".db"));
        assert_eq!(read_sample(&backup), "preserved");

        let second = backup_database_file(&database, None, Some("v0.3.0"))
            .unwrap()
            .expect("second backup path");
        assert_ne!(backup, second);
    }

    #[test]
    fn missing_database_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("wepics.db");
        assert!(backup_database_file(&missing, None, None).unwrap().is_none());
    }

    #[test]
    fn parses_database_path_from_server_config() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("server.toml");
        fs::write(
            &config,
            "[path]\ndatabase = 'C:\\Data\\wepics.db'\ndatabase_url = ''\n",
        )
        .unwrap();
        assert_eq!(
            database_path_from_server_config(&config),
            Some(PathBuf::from(r"C:\Data\wepics.db"))
        );
    }
}
