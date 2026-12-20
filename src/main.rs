#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clap::{Parser, Subcommand};
use dpp::api::{local_router, peer_router};
use dpp::crypto;
use dpp::{AppError, AppResult, Node, NodeConfig};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(name = "dpp", version, about = "Distributed Personal Platform — MVP1 node")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a local node: web UI/API on localhost and peer API for other nodes
    Serve {
        /// Data directory (SQLite database, blobs, backups)
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
        /// Local web UI/API port (bound to 127.0.0.1 only)
        #[arg(long, default_value_t = 3900)]
        port: u16,
        /// Peer API port (bound to 0.0.0.0)
        #[arg(long, default_value_t = 4000)]
        peer_port: u16,
        /// Device name shown to other devices
        #[arg(long)]
        name: Option<String>,
        /// URL other nodes should use to reach this node (default: auto-detected LAN IP)
        #[arg(long)]
        advertise_url: Option<String>,
        /// Demo mode: show built-in sample data in the interface
        #[arg(long)]
        demo: bool,
    },
    /// Run the node and open its interface in a dedicated app window (desktop client)
    Ui {
        /// Data directory (SQLite database, blobs, backups)
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
        /// Local web UI/API port (bound to 127.0.0.1 only)
        #[arg(long, default_value_t = 3900)]
        port: u16,
        /// Peer API port (bound to 0.0.0.0)
        #[arg(long, default_value_t = 4000)]
        peer_port: u16,
        /// Device name shown to other devices
        #[arg(long)]
        name: Option<String>,
        /// URL other nodes should use to reach this node (default: auto-detected LAN IP)
        #[arg(long)]
        advertise_url: Option<String>,
        /// Only print the UI address instead of opening the window
        #[arg(long)]
        no_window: bool,
        /// Demo mode: show built-in sample data in the interface
        #[arg(long)]
        demo: bool,
    },
    /// Maintainer: generate a release signing key (private seed stays outside the repository)
    ReleaseKeygen {
        #[arg(long)]
        out: PathBuf,
    },
    /// Maintainer: write release-manifest.json and its signature for the given files
    ReleaseSign {
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        version: String,
        #[arg(long)]
        out_dir: PathBuf,
        files: Vec<PathBuf>,
    },
    /// Maintainer: write release-status.json (latest and revoked versions) and its signature
    ReleaseStatus {
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        latest: String,
        /// Revoked versions, comma-separated
        #[arg(long, default_value = "")]
        revoked: String,
        #[arg(long, default_value_t = 60)]
        valid_days: i64,
        #[arg(long, default_value = "")]
        message: String,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Print identity and network summary for a data directory
    Info {
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
    },
}

fn detect_lan_ip() -> String {
    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("192.168.0.1:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                if !addr.ip().is_loopback() {
                    return addr.ip().to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn default_device_name(data_dir: &std::path::Path) -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "device".to_string());
    let suffix = data_dir
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "node".to_string());
    format!("{host}-{suffix}")
}

fn find_app_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "windows") {
        let bases = [
            std::env::var("ProgramFiles(x86)").ok(),
            std::env::var("ProgramFiles").ok(),
            std::env::var("LOCALAPPDATA").ok(),
        ];
        for base in bases.into_iter().flatten() {
            for rel in [
                "Microsoft\\Edge\\Application\\msedge.exe",
                "Google\\Chrome\\Application\\chrome.exe",
            ] {
                candidates.push(PathBuf::from(&base).join(rel));
            }
        }
    } else if cfg!(target_os = "macos") {
        for path in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            candidates.push(PathBuf::from(path));
        }
    } else if let Ok(path_env) = std::env::var("PATH") {
        for name in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            for dir in path_env.split(':') {
                candidates.push(PathBuf::from(dir).join(name));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn launch_app_window(url: &str, profile_dir: &std::path::Path) -> bool {
    let _ = std::fs::create_dir_all(profile_dir);
    if let Some(browser) = find_app_browser() {
        let child = std::process::Command::new(browser)
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--window-size=1280,860")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return true;
        }
    }
    let opener = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(url).spawn().is_ok()
}

async fn run_serve(
    data_dir: PathBuf,
    port: u16,
    peer_port: u16,
    name: Option<String>,
    advertise_url: Option<String>,
    open_window: bool,
) -> AppResult<()> {
    let local_listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| AppError::internal(format!("cannot bind local port {port}: {e}")))?;
    let peer_listener = TcpListener::bind(("0.0.0.0", peer_port))
        .await
        .map_err(|e| AppError::internal(format!("cannot bind peer port {peer_port}: {e}")))?;
    let local_addr = local_listener.local_addr()?;
    let peer_addr = peer_listener.local_addr()?;
    let actual_peer_port = peer_addr.port();
    let device_name = name.unwrap_or_else(|| default_device_name(&data_dir));
    let node = Node::open(NodeConfig {
        data_dir: data_dir.clone(),
        node_name: device_name,
        local_port: local_addr.port(),
        peer_port: actual_peer_port,
        advertise_url: advertise_url
            .or_else(|| Some(format!("http://{}:{}", detect_lan_ip(), actual_peer_port))),
    })?;
    dpp::applog::log_startup(&node);
    let identity = node.identity();
    println!("DPP node '{}' ({})", identity.name, identity.device_id);
    println!(
        "  Web UI / local API: http://127.0.0.1:{}/?t={}",
        local_addr.port(),
        node.local_token
    );
    println!("  Peer API (network): http://0.0.0.0:{} (advertised as {})", peer_addr.port(), node.advertise_url);
    println!("  Data directory: {}", data_dir.display());
    dpp::discovery::spawn(Arc::clone(&node));
    let local_url = format!("http://127.0.0.1:{}/?t={}", local_addr.port(), node.local_token);
    let local_node = Arc::clone(&node);
    let peer_node = Arc::clone(&node);
    let local_task = tokio::spawn(async move {
        axum::serve(
            local_listener,
            local_router(local_node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
    });
    let peer_task = tokio::spawn(async move {
        // При включённом TLS (POST /api/security/tls {"enabled": true}) peer-порт
        // поднимает TLS-рукопожатие на каждое входящее соединение.
        if dpp::tls::is_enabled(&peer_node) {
            if let Ok(config) = dpp::tls::server_config(&peer_node) {
                let listener = dpp::tls::TlsListener::new(peer_listener, config);
                return axum::serve(listener, peer_router(peer_node).into_make_service()).await;
            }
        }
        axum::serve(
            peer_listener,
            peer_router(peer_node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
    });
    if open_window {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let profile = data_dir.join("ui-profile");
        if launch_app_window(&local_url, &profile) {
            println!("  Desktop window opened (app mode)");
        } else {
            println!("  No Chromium/Edge browser found; open the link above manually");
        }
    }
    let backup_node = Arc::clone(&node);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tick.tick().await;
            dpp::contacts::maintenance(&backup_node).await;
            dpp::status::refresh_if_due(&backup_node).await;
            match dpp::extras::maybe_scheduled_backup(&backup_node) {
                Ok(true) => dpp::applog::temp(&backup_node, "backup", "Плановая резервная копия создана", ""),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("scheduled backup failed: {}", e.message);
                    dpp::applog::important(&backup_node, "error", "backup", "Плановая резервная копия не удалась", &e.message);
                    let _ = dpp::notifications::emit(&backup_node, "backups", "Резервная копия не создана", &e.message, None);
                }
            }
        }
    });
    // Обезличенная статистика: при первом запуске в месяце (если задан адрес
    // сервера админки и отправка не отключена).
    let analytics_node = Arc::clone(&node);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(6 * 3600));
        loop {
            tick.tick().await;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if dpp::analytics::should_send(&analytics_node, now) {
                let _ = dpp::analytics::send_monthly(&analytics_node, false).await;
            }
        }
    });
    let (local_res, peer_res) = tokio::join!(local_task, peer_task);
    local_res.map_err(|e| AppError::internal(e.to_string()))?
        .map_err(|e| AppError::internal(e.to_string()))?;
    peer_res.map_err(|e| AppError::internal(e.to_string()))?
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(())
}

fn run_info(data_dir: &std::path::Path) -> AppResult<()> {
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "device".to_string());
    let node = Node::open(NodeConfig {
        data_dir: data_dir.to_path_buf(),
        node_name: format!("{host}-info"),
        local_port: 0,
        peer_port: 0,
        advertise_url: Some("http://127.0.0.1:0".to_string()),
    })?;
    let identity = node.identity();
    let conn = node.db.lock().expect("db lock");
    let events: i64 = conn.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))?;
    let network: Option<(String, String, String)> = conn
        .query_row("SELECT network_id, name, owner_device_id FROM networks LIMIT 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .ok();
    println!("Device: {} ({})", identity.name, identity.device_id);
    match network {
        Some((id, name, owner)) => println!("Network: {name} ({id}), owner {owner}"),
        None => println!("Network: not created yet"),
    }
    println!("Events: {events}");
    Ok(())
}

#[tokio::main]
async fn main() {
    let _ = crypto::now_unix();
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::Serve { data_dir, port, peer_port, name, advertise_url, demo } => {
            if demo {
                std::env::set_var("DPP_DEMO", "1");
            }
            run_serve(data_dir, port, peer_port, name, advertise_url, false).await
        }
        Commands::Ui { data_dir, port, peer_port, name, advertise_url, no_window, demo } => {
            if demo {
                std::env::set_var("DPP_DEMO", "1");
            }
            run_serve(data_dir, port, peer_port, name, advertise_url, !no_window).await
        }
        Commands::Info { data_dir } => run_info(&data_dir),
        Commands::ReleaseKeygen { out } => dpp::release::keygen(&out).map(|pk| {
            println!("public key (put into OFFICIAL_PUBLIC_KEYS): {pk}");
            println!("private key written to {}: keep it OUT of the repository and back it up", out.display());
        }),
        Commands::ReleaseStatus { key, latest, revoked, valid_days, message, out_dir } => {
            let list: Vec<String> = revoked.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
            dpp::status::sign_status(&latest, &list, valid_days, &message, &key, &out_dir)
                .map(|_| println!("release status written to {}", out_dir.display()))
        }
        Commands::ReleaseSign { key, version, out_dir, files } => {
            dpp::release::sign_release(&version, &files, &key, &out_dir)
                .map(|_| println!("manifest and signature written to {}", out_dir.display()))
        }
    };
    if let Err(e) = result {
        eprintln!("error: {}", e.message);
        std::process::exit(1);
    }
}
