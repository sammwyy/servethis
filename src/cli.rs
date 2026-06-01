use clap::Parser;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LoggingMode {
    None,
    Http,
    Smart,
}

/// Command line arguments accepted by servethis.
/// Every flag is optional. When a flag is omitted the value from the
/// user configuration file (default.toml) is used instead.
#[derive(Parser, Debug)]
#[command(
    name = "servethis",
    version,
    about = "Serve a directory over HTTP with a clean web UI.",
    long_about = None
)]
pub struct Cli {
    /// Directory to serve. Defaults to the current working directory.
    #[arg(value_name = "PATH")]
    pub path: Option<PathBuf>,

    /// Port to listen on.
    #[arg(long, value_name = "PORT")]
    pub port: Option<u16>,

    /// Host (interface) to bind to.
    #[arg(long, value_name = "HOST")]
    pub host: Option<String>,

    /// Require this password to access the server.
    #[arg(long, value_name = "PASSWORD")]
    pub password: Option<String>,

    /// Allow clients to upload files into the served directory.
    #[arg(long)]
    pub allow_upload: bool,

    /// Allow directory listing (the file browser index).
    #[arg(long)]
    pub allow_index: bool,

    /// Logging mode: none | http | smart.
    #[arg(long, value_name = "MODE")]
    pub logging: Option<LoggingMode>,

    /// Include the attempted password in auth-failure log lines.
    #[arg(long)]
    pub log_wrong_password: bool,
}
