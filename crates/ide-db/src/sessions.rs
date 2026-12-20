//! Server active-session monitoring and cancellation (`pg_stat_activity`,
//! `information_schema.PROCESSLIST`, `sys.dm_exec_sessions`, `v$session`, `system.processes`).

use crate::DbManager;
use crate::source::DbDriver;
use crate::sql;
use ide_core::{CancellationToken, IdeError, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DbActiveSession {
    pub id: String,
    pub user: Option<String>,
    pub database: Option<String>,
    pub state: Option<String>,
    pub duration_ms: Option<f64>,
    pub query: Option<String>,
    pub client: Option<String>,
}

pub(crate) fn list_sessions_sql(driver: DbDriver) -> IdeResult<&'static str> {
    match driver {
        DbDriver::Postgres => Ok("SELECT pid::text, usename, datname, state, \
             CASE WHEN query_start IS NOT NULL \
                  THEN GREATEST(0, EXTRACT(EPOCH FROM (clock_timestamp() - query_start)) * 1000)::bigint::text \
                  ELSE NULL END, \
             query, COALESCE(client_addr::text, '') \
             FROM pg_stat_activity \
             WHERE pid <> pg_backend_pid() \
             ORDER BY query_start ASC NULLS LAST \
             LIMIT 200"),
        DbDriver::Mysql => Ok("SELECT CAST(ID AS CHAR), USER, DB, COALESCE(STATE, COMMAND), \
             CAST(TIME * 1000 AS CHAR), INFO, HOST \
             FROM information_schema.PROCESSLIST \
             WHERE ID <> CONNECTION_ID() \
             ORDER BY TIME DESC \
             LIMIT 200"),
        DbDriver::SqlServer => {
            Ok("SELECT TOP 200 CAST(s.session_id AS VARCHAR(20)), s.login_name, DB_NAME(s.database_id), \
             COALESCE(r.status, s.status), \
             CAST(COALESCE(r.total_elapsed_time, 0) AS VARCHAR(30)), \
             t.text, s.host_name \
             FROM sys.dm_exec_sessions s \
             LEFT JOIN sys.dm_exec_requests r ON r.session_id = s.session_id \
             OUTER APPLY sys.dm_exec_sql_text(r.sql_handle) t \
             WHERE s.is_user_process = 1 AND s.session_id <> @@SPID \
             ORDER BY r.total_elapsed_time DESC")
        }
        DbDriver::Oracle => {
            Ok("SELECT TO_CHAR(s.sid) || ',' || TO_CHAR(s.serial#), s.username, s.schemaname, s.status, \
             TO_CHAR(NVL(s.last_call_et, 0) * 1000), q.sql_text, s.machine \
             FROM v$session s \
             LEFT JOIN v$sql q ON s.sql_id = q.sql_id AND s.sql_child_number = q.child_number \
             WHERE s.type = 'USER' AND s.audsid <> USERENV('SESSIONID') AND ROWNUM <= 200")
        }
        DbDriver::Clickhouse => Ok("SELECT query_id, user, current_database, 'running', \
             toString(toInt64(elapsed * 1000)), query, toString(address) \
             FROM system.processes \
             LIMIT 200"),
        _ => Err(IdeError::invalid(format!("Active session monitor is not supported for {:?}", driver))),
    }
}

pub(crate) fn cancel_session_sql(driver: DbDriver, session_id: &str, terminate: bool) -> IdeResult<String> {
    let trimmed = session_id.trim();
    match driver {
        DbDriver::Postgres => {
            let pid: i64 = trimmed.parse().map_err(|_| IdeError::invalid("Invalid PostgreSQL backend PID"))?;
            Ok(if terminate {
                format!("SELECT pg_terminate_backend({pid})")
            } else {
                format!("SELECT pg_cancel_backend({pid})")
            })
        }
        DbDriver::Mysql => {
            let id: u64 = trimmed.parse().map_err(|_| IdeError::invalid("Invalid MySQL process ID"))?;
            Ok(if terminate { format!("KILL {id}") } else { format!("KILL QUERY {id}") })
        }
        DbDriver::SqlServer => {
            let spid: u32 = trimmed.parse().map_err(|_| IdeError::invalid("Invalid SQL Server session ID"))?;
            Ok(format!("KILL {spid}"))
        }
        DbDriver::Oracle => {
            let (sid_str, serial_str) = trimmed
                .split_once(',')
                .ok_or_else(|| IdeError::invalid("Invalid Oracle session identifier (expected sid,serial)"))?;
            let sid: u64 = sid_str.trim().parse().map_err(|_| IdeError::invalid("Invalid Oracle SID"))?;
            let serial: u64 = serial_str.trim().parse().map_err(|_| IdeError::invalid("Invalid Oracle SERIAL#"))?;
            Ok(format!("ALTER SYSTEM KILL SESSION '{sid},{serial}' IMMEDIATE"))
        }
        DbDriver::Clickhouse => {
            if trimmed.is_empty() {
                return Err(IdeError::invalid("Invalid ClickHouse query ID"));
            }
            let lit = sql::quote_literal(DbDriver::Clickhouse, trimmed);
            Ok(format!("KILL QUERY WHERE query_id = {lit} ASYNC"))
        }
        _ => Err(IdeError::invalid(format!("Session cancellation is not supported for {:?}", driver))),
    }
}

fn parse_session_row(row: &[Option<String>]) -> Option<DbActiveSession> {
    let id = row.first()?.as_ref()?.trim().to_owned();
    if id.is_empty() {
        return None;
    }
    let clean = |idx: usize| {
        row.get(idx).and_then(|v| v.as_deref()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
    };
    let duration_ms = row.get(4).and_then(|v| v.as_deref()).and_then(|s| s.trim().parse::<f64>().ok());
    Some(DbActiveSession {
        id,
        user: clean(1),
        database: clean(2),
        state: clean(3),
        duration_ms,
        query: clean(5),
        client: clean(6),
    })
}

impl DbManager {
    /// Lists active sessions / running queries on the database server.
    pub async fn active_sessions(&self, id: &str, cancel: &CancellationToken) -> IdeResult<Vec<DbActiveSession>> {
        let pool = self.pool(id).await?;
        let query = list_sessions_sql(pool.driver())?;
        let result = pool.execute(query, 200, cancel).await?;
        Ok(result.rows.iter().filter_map(|row| parse_session_row(row)).collect())
    }

    /// Cancels a running query (or terminates the backend session when `terminate` is true).
    pub async fn cancel_server_session(
        &self,
        id: &str,
        session_id: &str,
        terminate: bool,
        cancel: &CancellationToken,
    ) -> IdeResult<()> {
        let pool = self.pool(id).await?;
        let stmt = cancel_session_sql(pool.driver(), session_id, terminate)?;
        pool.execute(&stmt, 1, cancel).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_safe_cancel_and_terminate_statements() {
        assert_eq!(cancel_session_sql(DbDriver::Postgres, "4210", false).unwrap(), "SELECT pg_cancel_backend(4210)");
        assert_eq!(cancel_session_sql(DbDriver::Postgres, "4210", true).unwrap(), "SELECT pg_terminate_backend(4210)");
        assert_eq!(cancel_session_sql(DbDriver::Mysql, "99", false).unwrap(), "KILL QUERY 99");
        assert_eq!(cancel_session_sql(DbDriver::Mysql, "99", true).unwrap(), "KILL 99");
        assert_eq!(cancel_session_sql(DbDriver::SqlServer, "55", true).unwrap(), "KILL 55");
        assert_eq!(
            cancel_session_sql(DbDriver::Oracle, "12, 345", true).unwrap(),
            "ALTER SYSTEM KILL SESSION '12,345' IMMEDIATE"
        );
        assert_eq!(
            cancel_session_sql(DbDriver::Clickhouse, "q-1'a", false).unwrap(),
            "KILL QUERY WHERE query_id = 'q-1''a' ASYNC"
        );
    }

    #[test]
    fn rejects_invalid_or_injected_session_ids() {
        assert!(cancel_session_sql(DbDriver::Postgres, "1; DROP TABLE users", false).is_err());
        assert!(cancel_session_sql(DbDriver::Mysql, "1 OR 1=1", true).is_err());
        assert!(cancel_session_sql(DbDriver::SqlServer, "-5", true).is_err());
        assert!(cancel_session_sql(DbDriver::Oracle, "12", true).is_err());
        assert!(cancel_session_sql(DbDriver::Sqlite, "1", false).is_err());
    }

    #[test]
    fn parses_session_rows() {
        let row = vec![
            Some("1234".into()),
            Some("postgres".into()),
            Some("app".into()),
            Some("active".into()),
            Some("1540".into()),
            Some("SELECT * FROM orders".into()),
            Some("127.0.0.1".into()),
        ];
        assert_eq!(
            parse_session_row(&row),
            Some(DbActiveSession {
                id: "1234".into(),
                user: Some("postgres".into()),
                database: Some("app".into()),
                state: Some("active".into()),
                duration_ms: Some(1540.0),
                query: Some("SELECT * FROM orders".into()),
                client: Some("127.0.0.1".into()),
            })
        );
    }
}
