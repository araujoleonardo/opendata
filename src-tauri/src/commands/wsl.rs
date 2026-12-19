use ide_command::desktop_command;
use ide_core::{IdeError, IdeResult};
use std::time::Duration;

/// Installed WSL distros, for the "Connect to WSL" picker. `wsl.exe` can stall while the WSL
/// service starts, so the wait is bounded.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn wsl_distros() -> IdeResult<Vec<String>> {
    let list = tokio::task::spawn_blocking(ide_core::wsl::list_distros);
    match tokio::time::timeout(Duration::from_secs(8), list).await {
        Ok(joined) => joined.map_err(|e| IdeError::internal(e.to_string())),
        Err(_) => Err(IdeError::internal("wsl.exe did not answer in time")),
    }
}

ide_command::desktop_domain!(wsl_distros);
