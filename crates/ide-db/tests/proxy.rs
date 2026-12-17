//! ClickHouse and Snowflake reach their servers through System Settings › HTTP Proxy.
//! A test binary of its own: the proxy setting is process-wide.

use ide_core::proxy_settings::{ProxyMode, ProxySettings, set_proxy};
use ide_db::{DataSource, DbDriver, DbSnowflake, DbSnowflakeAuth, Pool};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// An HTTP proxy that refuses every request; yields each request line it was sent.
async fn refusing_proxy() -> (u16, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (lines, received) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let lines = lines.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && client.read_exact(&mut byte).await.is_ok() {
                    head.push(byte[0]);
                }
                let text = String::from_utf8_lossy(&head);
                let _ = lines.send(text.lines().next().unwrap_or_default().to_owned());
                let _ = client
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });
    (port, received)
}

#[tokio::test]
async fn clickhouse_and_snowflake_connect_through_the_manual_proxy() {
    let (port, mut requests) = refusing_proxy().await;
    set_proxy(ProxySettings { mode: ProxyMode::Manual, host: "127.0.0.1".into(), port, ..Default::default() });

    let clickhouse = DataSource {
        id: "clickhouse".into(),
        name: "clickhouse".into(),
        driver: DbDriver::Clickhouse,
        host: "clickhouse.invalid".into(),
        port: Some(8123),
        user: "default".into(),
        ..Default::default()
    };
    assert!(Pool::connect(&clickhouse, Some("secret"), None).await.is_err());
    let line = requests.recv().await.unwrap();
    assert!(line.contains("http://clickhouse.invalid:8123/"), "{line}");

    let snowflake = DataSource {
        id: "snowflake".into(),
        name: "snowflake".into(),
        driver: DbDriver::Snowflake,
        host: "myorg-account".into(),
        user: "jane".into(),
        snowflake: Some(DbSnowflake { auth: DbSnowflakeAuth::Password, ..Default::default() }),
        ..Default::default()
    };
    assert!(Pool::connect(&snowflake, Some("secret"), None).await.is_err());
    let line = requests.recv().await.unwrap();
    assert!(line.starts_with("CONNECT myorg-account.snowflakecomputing.com:443 "), "{line}");
}
