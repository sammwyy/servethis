use crate::cli::LoggingMode;
use crate::config::Config;
use std::net::SocketAddr;

fn timestamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const BRIGHT_RED: &str = "\x1b[91m";
const BRIGHT_GREEN: &str = "\x1b[92m";
const BRIGHT_YELLOW: &str = "\x1b[93m";
const BRIGHT_BLUE: &str = "\x1b[94m";
const BRIGHT_MAGENTA: &str = "\x1b[95m";
const BRIGHT_CYAN: &str = "\x1b[96m";
const BRIGHT_WHITE: &str = "\x1b[97m";

fn status_color(status: u16) -> &'static str {
    match status {
        200..=299 => BRIGHT_GREEN,
        300..=399 => BRIGHT_CYAN,
        400..=499 => BRIGHT_YELLOW,
        _ => BRIGHT_RED,
    }
}

fn meta(ip: &str, ua: &str) -> String {
    format!("{DIM}({RESET}{BOLD}{BRIGHT_CYAN}{ip}{RESET}{DIM} @ {ua}){RESET}")
}

/// Log a single HTTP request. Called by the logging middleware after the
/// response is produced so the status code is available.
pub fn log_request(
    mode: LoggingMode,
    status: u16,
    http_path: &str,
    query_path: &str,
    ip: &str,
    ua: &str,
) {
    let m = meta(ip, ua);
    match mode {
        LoggingMode::None => {}
        LoggingMode::Http => {
            let sc = status_color(status);
            let ts = timestamp();
            println!("{DIM}{ts}{RESET} {sc}{BOLD}[{status}]{RESET} {http_path} {m}");
        }
        LoggingMode::Smart => {
            if let Some((label, color, path)) = smart_classify(http_path, query_path) {
                let ts = timestamp();
                println!("{DIM}{ts}{RESET} {color}{BOLD}[{label}]{RESET} {path} {m}");
            }
        }
    }
}

/// Maps an HTTP path + query path to a (label, color, display_path) tuple for
/// smart mode. Returns None for noisy internal routes that should be skipped.
fn smart_classify(http_path: &str, query_path: &str) -> Option<(&'static str, &'static str, String)> {
    let vpath = || {
        if query_path.is_empty() {
            "/".to_string()
        } else if query_path.starts_with('/') {
            query_path.to_string()
        } else {
            format!("/{query_path}")
        }
    };

    match http_path {
        "/api/list" => Some(("List", BRIGHT_BLUE, vpath())),
        "/api/file" => Some(("Download", BRIGHT_CYAN, vpath())),
        "/api/upload" => Some(("Upload", BRIGHT_MAGENTA, vpath())),
        "/api/search" => Some(("Search", BRIGHT_YELLOW, vpath())),
        // Thumbnail and meta requests are too noisy to surface in smart mode.
        "/api/thumb" | "/api/meta" => None,
        // Static assets are infrastructure noise.
        p if p.starts_with("/static/") => None,
        "/" => Some(("Page", DIM, "/".to_string())),
        _ => Some(("HTTP", BRIGHT_WHITE, http_path.to_string())),
    }
}

/// Log a failed authentication attempt. Always shows IP and UA; optionally
/// includes the attempted password when log_wrong_password is enabled.
pub fn log_auth_fail(mode: LoggingMode, show_password: bool, password: &str, ip: &str, ua: &str) {
    if mode == LoggingMode::None {
        return;
    }
    let ts = timestamp();
    let m = meta(ip, ua);
    if show_password {
        println!("{DIM}{ts}{RESET} {BRIGHT_RED}{BOLD}Auth failed:{RESET} Using password \"{password}\" {m}");
    } else {
        println!("{DIM}{ts}{RESET} {BRIGHT_RED}{BOLD}Auth failed{RESET} {m}");
    }
}

/// Print a colorized startup banner with the resolved configuration.
pub fn print_banner(config: &Config, addr: &SocketAddr) {
    let version = env!("CARGO_PKG_VERSION");
    let sep = format!("{DIM}  ──────────────────────────────────{RESET}");

    println!();
    println!("  {BOLD}{CYAN}servethis{RESET} {DIM}v{version}{RESET}");
    println!("{sep}");

    println!(
        "  {DIM}root    {RESET} {}",
        config.root.display()
    );
    println!(
        "  {DIM}address {RESET} {BOLD}{BRIGHT_CYAN}http://{addr}{RESET}"
    );

    let upload = if config.allow_upload {
        format!("{BRIGHT_GREEN}{BOLD}enabled{RESET}")
    } else {
        format!("{DIM}disabled{RESET}")
    };
    println!("  {DIM}upload  {RESET} {upload}");

    let index = if config.allow_index {
        format!("{BRIGHT_GREEN}{BOLD}enabled{RESET}")
    } else {
        format!("{DIM}disabled{RESET}")
    };
    println!("  {DIM}index   {RESET} {index}");

    let auth = if config.password.is_some() {
        format!("{BRIGHT_YELLOW}{BOLD}password protected{RESET}")
    } else {
        format!("{DIM}open{RESET}")
    };
    println!("  {DIM}auth    {RESET} {auth}");

    let logging = match config.logging {
        LoggingMode::None => format!("{DIM}none{RESET}"),
        LoggingMode::Http => format!("{BOLD}http{RESET}"),
        LoggingMode::Smart => format!("{BRIGHT_GREEN}{BOLD}smart{RESET}"),
    };
    println!("  {DIM}logging {RESET} {logging}");

    println!("{sep}");
    println!("  {DIM}press Ctrl+C to stop{RESET}");
    println!();
}
