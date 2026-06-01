use crate::cli::{Cli, LoggingMode};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The file form of the configuration as stored in default.toml.
/// All fields are optional so a partially written file still loads.
#[derive(Debug, Deserialize, Serialize, Default)]
struct FileConfig {
    port: Option<u16>,
    host: Option<String>,
    password: Option<String>,
    allow_upload: Option<bool>,
    allow_index: Option<bool>,
    logging: Option<LoggingMode>,
    log_wrong_password: Option<bool>,
}

/// The fully resolved configuration used by the running server.
/// This is produced by merging built-in defaults, the values found in
/// default.toml and finally the command line arguments.
#[derive(Debug, Clone)]
pub struct Config {
    pub root: PathBuf,
    pub port: u16,
    pub host: String,
    pub password: Option<String>,
    pub allow_upload: bool,
    pub allow_index: bool,
    pub logging: LoggingMode,
    pub log_wrong_password: bool,
}

/// Built-in fallback values used when neither the file nor the CLI
/// provide a value. The served path is intentionally not part of this:
/// the path must always come from the CLI or the current directory.
fn builtin_defaults() -> FileConfig {
    FileConfig {
        port: Some(8080),
        host: Some("127.0.0.1".to_string()),
        password: None,
        allow_upload: Some(false),
        allow_index: Some(true),
        logging: Some(LoggingMode::Smart),
        log_wrong_password: Some(false),
    }
}

/// Return the directory that holds the servethis configuration.
/// On Windows this resolves under %APPDATA%, on Linux and macOS it
/// resolves under the user configuration directory.
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("servethis"))
}

/// Return the cache directory used to store generated thumbnails.
pub fn cache_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("cache"))
}

/// Load default.toml from the configuration directory, creating both the
/// directory and the file with sensible defaults if they do not exist.
fn load_file_config() -> FileConfig {
    let Some(dir) = config_dir() else {
        return builtin_defaults();
    };

    let path = dir.join("default.toml");

    // Create the directory and a starter file the first time servethis runs.
    if !path.exists() {
        if std::fs::create_dir_all(&dir).is_ok() {
            let defaults = builtin_defaults();
            if let Ok(text) = toml::to_string_pretty(&defaults) {
                let _ = std::fs::write(&path, text);
            }
        }
        return builtin_defaults();
    }

    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str::<FileConfig>(&text).unwrap_or_else(|_| builtin_defaults()),
        Err(_) => builtin_defaults(),
    }
}

impl Config {
    /// Build the effective configuration from the CLI and the config file.
    /// CLI values win over file values, which win over built-in defaults.
    pub fn resolve(cli: Cli) -> std::io::Result<Self> {
        let file = load_file_config();
        let defaults = builtin_defaults();

        // Resolve the served root. The path must always be available; if it
        // is not given on the CLI we fall back to the current directory.
        let root = match cli.path {
            Some(p) => p,
            None => std::env::current_dir()?,
        };
        let root = std::fs::canonicalize(&root)?;

        let port = cli.port.or(file.port).or(defaults.port).unwrap_or(8080);

        let host = cli
            .host
            .or(file.host)
            .or(defaults.host)
            .unwrap_or_else(|| "127.0.0.1".to_string());

        // An empty password string in the file is treated as no password.
        let password = cli.password.or(file.password).filter(|p| !p.is_empty());

        // A boolean CLI flag can only turn a feature on. When the flag is
        // absent we defer to the file value and then the built-in default.
        let allow_upload = if cli.allow_upload {
            true
        } else {
            file.allow_upload.or(defaults.allow_upload).unwrap_or(false)
        };

        let allow_index = if cli.allow_index {
            true
        } else {
            file.allow_index.or(defaults.allow_index).unwrap_or(true)
        };

        let logging = cli
            .logging
            .or(file.logging)
            .or(defaults.logging)
            .unwrap_or(LoggingMode::Smart);

        let log_wrong_password = if cli.log_wrong_password {
            true
        } else {
            file.log_wrong_password
                .or(defaults.log_wrong_password)
                .unwrap_or(false)
        };

        Ok(Config {
            root,
            port,
            host,
            password,
            allow_upload,
            allow_index,
            logging,
            log_wrong_password,
        })
    }
}
