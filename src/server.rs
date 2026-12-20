//! Запуск узла: локальный и peer-порты, обнаружение, фоновые задачи.
//! Используется консольной командой (`dpp serve`/`dpp ui`) и Android-обвязкой.

use crate::api::{local_router, peer_router};
use crate::error::AppError;
use crate::{AppResult, Node, NodeConfig};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct ServeOptions {
    pub data_dir: PathBuf,
    pub port: u16,
    pub peer_port: u16,
    pub name: Option<String>,
    pub advertise_url: Option<String>,
    pub open_window: bool,
}

pub struct RunningNode {
    pub node: Arc<Node>,
    pub local_url: String,
    pub token: String,
    pub local_port: u16,
    tasks: Vec<JoinHandle<()>>,
}

impl RunningNode {
    pub async fn wait(mut self) -> AppResult<()> {
        for task in self.tasks.drain(..) {
            let _ = task.await;
        }
        Ok(())
    }

    pub fn abort(self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

pub fn detect_lan_ip() -> String {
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

pub fn default_device_name(data_dir: &Path) -> String {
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

fn launch_app_window(url: &str, profile_dir: &Path) -> bool {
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

/// Поднять узел: занять порты, открыть базу, запустить обнаружение,
/// HTTP-серверы и фоновые задачи. Возвращает управление после старта.
pub async fn start(opts: ServeOptions) -> AppResult<RunningNode> {
    let ServeOptions { data_dir, port, peer_port, name, advertise_url, open_window } = opts;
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
    crate::applog::log_startup(&node);
    crate::desktop::write_session(&data_dir, local_addr.port(), &node.local_token);
    let identity = node.identity();
    println!("DPP node '{}' ({})", identity.name, identity.device_id);
    let local_url = format!("http://127.0.0.1:{}/?t={}", local_addr.port(), node.local_token);
    println!("  Web UI / local API: {local_url}");
    println!(
        "  Peer API (network): http://0.0.0.0:{} (advertised as {})",
        peer_addr.port(),
        node.advertise_url
    );
    println!("  Data directory: {}", data_dir.display());
    crate::discovery::spawn(Arc::clone(&node));
    let mut tasks = Vec::new();
    let local_node = Arc::clone(&node);
    tasks.push(tokio::spawn(async move {
        let _ = axum::serve(
            local_listener,
            local_router(local_node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await;
    }));
    let peer_node = Arc::clone(&node);
    tasks.push(tokio::spawn(async move {
        // При включённом TLS (POST /api/security/tls {"enabled": true}) peer-порт
        // поднимает TLS-рукопожатие на каждое входящее соединение.
        if crate::tls::is_enabled(&peer_node) {
            if let Ok(config) = crate::tls::server_config(&peer_node) {
                let listener = crate::tls::TlsListener::new(peer_listener, config);
                let _ = axum::serve(listener, peer_router(peer_node).into_make_service()).await;
                return;
            }
        }
        let _ = axum::serve(
            peer_listener,
            peer_router(peer_node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await;
    }));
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
            crate::contacts::maintenance(&backup_node).await;
            crate::status::refresh_if_due(&backup_node).await;
            match crate::extras::maybe_scheduled_backup(&backup_node) {
                Ok(true) => crate::applog::temp(&backup_node, "backup", "Плановая резервная копия создана", ""),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("scheduled backup failed: {}", e.message);
                    crate::applog::important(&backup_node, "error", "backup", "Плановая резервная копия не удалась", &e.message);
                    let _ = crate::notifications::emit(&backup_node, "backups", "Резервная копия не создана", &e.message, None);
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
            if crate::analytics::should_send(&analytics_node, now) {
                let _ = crate::analytics::send_monthly(&analytics_node, false).await;
            }
        }
    });
    Ok(RunningNode {
        local_port: local_addr.port(),
        token: node.local_token.clone(),
        local_url,
        node,
        tasks,
    })
}

pub async fn run_serve(
    data_dir: PathBuf,
    port: u16,
    peer_port: u16,
    name: Option<String>,
    advertise_url: Option<String>,
    open_window: bool,
) -> AppResult<()> {
    // Ярлык при уже работающем узле просто открывает его окно (закрытие окна не останавливает узел).
    if open_window && crate::desktop::reuse_running(&data_dir).await {
        return Ok(());
    }
    let running = start(ServeOptions {
        data_dir,
        port,
        peer_port,
        name,
        advertise_url,
        open_window,
    })
    .await?;
    running.wait().await
}
