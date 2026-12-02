#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use tracing_subscriber::EnvFilter;

slint::include_modules!();

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    tracing::info!(
        "Starting Codiac Tasks v{} (schema v{})",
        codiac_core::version(),
        codiac_storage::schema_version()
    );

    let app = AppWindow::new()?;
    app.run()?;
    Ok(())
}
