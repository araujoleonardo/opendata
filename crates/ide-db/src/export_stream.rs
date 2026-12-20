//! Streaming table export in batches to a local file (CSV, TSV, JSON, SQL INSERT).
//!
//! Writes to `<path>.part` and atomically renames to `<path>` only when every batch
//! succeeds. Cancellation or any I/O / database error removes the partial file so no
//! truncated export is left behind.

use crate::source::DbDriver;
use crate::sql::{self, SortKey};
use crate::{DbManager, ResultColumn};
use ide_core::{CancellationToken, IdeError, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

const MIN_BATCH: u64 = 100;
const MAX_BATCH: u64 = 10_000;
const DEFAULT_BATCH: u64 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DbExportFormat {
    Csv,
    Tsv,
    Json,
    SqlInsert,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DbExportStreamOptions {
    pub format: DbExportFormat,
    #[serde(default = "default_true")]
    pub header: bool,
    /// Optional batch size (clamped to 100..=10_000, defaults to 1_000).
    #[serde(default)]
    pub batch_size: Option<u32>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DbExportProgress {
    pub rows_written: f64,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DbExportResult {
    pub rows_written: f64,
    pub bytes_written: f64,
    pub path: String,
}

fn part_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

fn write_csv_field(w: &mut impl Write, value: &str, sep: u8) -> std::io::Result<usize> {
    let needs_quote = value.bytes().any(|b| b == sep || b == b'"' || b == b'\n' || b == b'\r');
    if !needs_quote {
        w.write_all(value.as_bytes())?;
        return Ok(value.len());
    }
    let mut n = 2;
    w.write_all(b"\"")?;
    for chunk in value.split('"') {
        if n > 2 {
            w.write_all(b"\"\"")?;
            n += 2;
        }
        w.write_all(chunk.as_bytes())?;
        n += chunk.len();
    }
    w.write_all(b"\"")?;
    Ok(n)
}

fn write_delimited_row(w: &mut impl Write, cells: &[Option<String>], sep: u8) -> std::io::Result<usize> {
    let mut n = 0;
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            w.write_all(&[sep])?;
            n += 1;
        }
        if let Some(v) = cell {
            n += write_csv_field(w, v, sep)?;
        }
    }
    w.write_all(b"\n")?;
    Ok(n + 1)
}

fn write_delimited_header(w: &mut impl Write, cols: &[ResultColumn], sep: u8) -> std::io::Result<usize> {
    let mut n = 0;
    for (i, col) in cols.iter().enumerate() {
        if i > 0 {
            w.write_all(&[sep])?;
            n += 1;
        }
        n += write_csv_field(w, &col.name, sep)?;
    }
    w.write_all(b"\n")?;
    Ok(n + 1)
}

fn write_json_row(
    w: &mut impl Write,
    cols: &[ResultColumn],
    cells: &[Option<String>],
    first: bool,
) -> std::io::Result<usize> {
    let mut map = serde_json::Map::with_capacity(cols.len());
    for (col, cell) in cols.iter().zip(cells.iter()) {
        let val = match cell {
            None => serde_json::Value::Null,
            Some(s) => serde_json::Value::String(s.clone()),
        };
        map.insert(col.name.clone(), val);
    }
    let line = serde_json::to_string(&serde_json::Value::Object(map)).map_err(std::io::Error::other)?;
    let mut n = 0;
    if !first {
        w.write_all(b",\n")?;
        n += 2;
    }
    w.write_all(b"  ")?;
    w.write_all(line.as_bytes())?;
    Ok(n + 2 + line.len())
}

fn write_sql_insert_row(
    w: &mut impl Write,
    driver: DbDriver,
    target: &str,
    col_list: &str,
    cells: &[Option<String>],
) -> std::io::Result<usize> {
    let mut stmt = format!("INSERT INTO {target} ({col_list}) VALUES (");
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            stmt.push_str(", ");
        }
        match cell {
            None => stmt.push_str("NULL"),
            Some(v) => stmt.push_str(&sql::quote_literal(driver, v)),
        }
    }
    stmt.push_str(");\n");
    w.write_all(stmt.as_bytes())?;
    Ok(stmt.len())
}

impl DbManager {
    /// Streams all rows of `schema.table` (with optional `filter` and `sort`) in batches
    /// into `path`, reporting progress via `on_progress` and honouring `cancel`.
    #[allow(clippy::too_many_arguments)]
    pub async fn export_table_stream(
        &self,
        id: &str,
        schema: &str,
        table: &str,
        filter: Option<&str>,
        sort: &[SortKey],
        path: &Path,
        options: DbExportStreamOptions,
        cancel: &CancellationToken,
        on_progress: impl Fn(DbExportProgress) + Send + Sync,
    ) -> IdeResult<DbExportResult> {
        if cancel.is_cancelled() {
            return Err(IdeError::cancelled());
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let driver = self.pool(id).await?.driver();
        let batch_size = options.batch_size.map_or(DEFAULT_BATCH, |n| u64::from(n).clamp(MIN_BATCH, MAX_BATCH));
        let partial = part_path(path);
        let file = File::create(&partial)?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);

        let result: IdeResult<(u64, u64)> = async {
            let mut offset: u64 = 0;
            let mut rows_written: u64 = 0;
            let mut bytes_written: u64 = 0;
            let mut header_written = false;
            let target = sql::qualified(driver, schema, table);
            let mut col_list = String::new();

            if options.format == DbExportFormat::Json {
                writer.write_all(b"[\n")?;
                bytes_written += 2;
            }

            loop {
                if cancel.is_cancelled() {
                    return Err(IdeError::cancelled());
                }
                let page = self.table_page(id, schema, table, filter, sort, offset, batch_size, cancel).await?;
                let cols = &page.result.columns;
                if !header_written {
                    header_written = true;
                    match options.format {
                        DbExportFormat::Csv if options.header => {
                            bytes_written += write_delimited_header(&mut writer, cols, b',')? as u64;
                        }
                        DbExportFormat::Tsv if options.header => {
                            bytes_written += write_delimited_header(&mut writer, cols, b'\t')? as u64;
                        }
                        DbExportFormat::SqlInsert => {
                            col_list =
                                cols.iter().map(|c| sql::quote_ident(driver, &c.name)).collect::<Vec<_>>().join(", ");
                        }
                        _ => {}
                    }
                }

                let batch_len = page.result.rows.len() as u64;
                for row in &page.result.rows {
                    if cancel.is_cancelled() {
                        return Err(IdeError::cancelled());
                    }
                    let n = match options.format {
                        DbExportFormat::Csv => write_delimited_row(&mut writer, row, b',')?,
                        DbExportFormat::Tsv => write_delimited_row(&mut writer, row, b'\t')?,
                        DbExportFormat::Json => write_json_row(&mut writer, cols, row, rows_written == 0)?,
                        DbExportFormat::SqlInsert => {
                            write_sql_insert_row(&mut writer, driver, &target, &col_list, row)?
                        }
                    };
                    rows_written += 1;
                    bytes_written += n as u64;
                }

                on_progress(DbExportProgress { rows_written: rows_written as f64, done: !page.result.has_more });

                if !page.result.has_more || batch_len == 0 {
                    break;
                }
                offset += batch_len;
            }

            if options.format == DbExportFormat::Json {
                if rows_written > 0 {
                    writer.write_all(b"\n")?;
                    bytes_written += 1;
                }
                writer.write_all(b"]\n")?;
                bytes_written += 2;
            }

            writer.flush()?;
            Ok((rows_written, bytes_written))
        }
        .await;

        drop(writer);
        match result {
            Ok((rows_written, bytes_written)) => {
                std::fs::rename(&partial, path)?;
                Ok(DbExportResult {
                    rows_written: rows_written as f64,
                    bytes_written: bytes_written as f64,
                    path: path.to_string_lossy().into_owned(),
                })
            }
            Err(err) => {
                let _ = std::fs::remove_file(&partial);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::DataSource;
    use ide_core::error::ErrorKind;
    use ide_ssh::SshManager;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    async fn sqlite_manager(dir: &Path) -> (DbManager, String) {
        let db_file = dir.join("stream.db");
        std::fs::File::create(&db_file).unwrap();
        let mgr = DbManager::new(
            dir.to_path_buf(),
            dir.join("data"),
            dir.join("config"),
            Arc::new(SshManager::new(dir.join("config"))),
        );
        let src = DataSource {
            id: "s1".into(),
            name: "test".into(),
            driver: DbDriver::Sqlite,
            file: Some(db_file.into()),
            ..Default::default()
        };
        mgr.save_sources(vec![src]).await.unwrap();
        let cancel = CancellationToken::new();
        mgr.execute("s1", "CREATE TABLE items (id INTEGER PRIMARY KEY, label TEXT)", 10, &cancel).await.unwrap();
        let mut insert = String::from("INSERT INTO items (id, label) VALUES ");
        for i in 1..=250 {
            if i > 1 {
                insert.push(',');
            }
            let label = if i == 2 { "a, \"b\"".to_owned() } else { format!("row-{i}") };
            insert.push_str(&format!("({i}, {})", sql::quote_literal(DbDriver::Sqlite, &label)));
        }
        mgr.execute("s1", &insert, 10, &cancel).await.unwrap();
        (mgr, "s1".into())
    }

    #[tokio::test]
    async fn streams_multiple_batches_to_csv_json_and_sql() {
        let tmp = tempfile::tempdir().unwrap();
        let (mgr, id) = sqlite_manager(tmp.path()).await;
        let cancel = CancellationToken::new();
        let batches = Arc::new(AtomicUsize::new(0));
        let batches_cb = batches.clone();

        let csv_path = tmp.path().join("items.csv");
        let res = mgr
            .export_table_stream(
                &id,
                "main",
                "items",
                None,
                &[],
                &csv_path,
                DbExportStreamOptions { format: DbExportFormat::Csv, header: true, batch_size: Some(100) },
                &cancel,
                move |_| {
                    batches_cb.fetch_add(1, Ordering::Relaxed);
                },
            )
            .await
            .unwrap();
        assert_eq!(res.rows_written, 250.0);
        assert!(batches.load(Ordering::Relaxed) >= 3);
        assert!(!part_path(&csv_path).exists());
        let csv = std::fs::read_to_string(&csv_path).unwrap();
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(lines.len(), 251);
        assert_eq!(lines[0], "id,label");
        assert_eq!(lines[2], "2,\"a, \"\"b\"\"\"");

        let json_path = tmp.path().join("items.json");
        mgr.export_table_stream(
            &id,
            "main",
            "items",
            Some("id <= 3"),
            &[],
            &json_path,
            DbExportStreamOptions { format: DbExportFormat::Json, header: true, batch_size: Some(100) },
            &cancel,
            |_| {},
        )
        .await
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 3);
        assert_eq!(parsed[1]["label"], "a, \"b\"");

        let sql_path = tmp.path().join("items.sql");
        mgr.export_table_stream(
            &id,
            "main",
            "items",
            Some("id = 1"),
            &[],
            &sql_path,
            DbExportStreamOptions { format: DbExportFormat::SqlInsert, header: true, batch_size: Some(100) },
            &cancel,
            |_| {},
        )
        .await
        .unwrap();
        let sql_text = std::fs::read_to_string(&sql_path).unwrap();
        assert!(sql_text.contains("INSERT INTO \"main\".\"items\" (\"id\", \"label\") VALUES ('1', 'row-1');"));
    }

    #[tokio::test]
    async fn cancelled_export_removes_partial_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (mgr, id) = sqlite_manager(tmp.path()).await;
        let cancel = CancellationToken::new();
        cancel.cancel();
        let out = tmp.path().join("cancelled.csv");
        let err = mgr
            .export_table_stream(
                &id,
                "main",
                "items",
                None,
                &[],
                &out,
                DbExportStreamOptions { format: DbExportFormat::Csv, header: true, batch_size: Some(100) },
                &cancel,
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Cancelled);
        assert!(!out.exists());
        assert!(!part_path(&out).exists());
    }
}
