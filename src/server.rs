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

/// Срок штатной остановки серверов после запроса остановки: дольше открытые соединения (поток медиа, long-poll,
/// недописанный запрос) обрываются.
pub const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(5);
/// Сколько остановка ждёт помощника «Мой ПК» (его идущую операцию не ждём дольше 3 с, см. `HelperSlot::stop`).
const HELPER_STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(4);

impl RunningNode {
    /// Ждёт конца работы узла. Первые две задачи — локальный и peer-серверы: по запросу остановки
    /// (`POST /api/app/shutdown`, «Выйти», меню значка, закрытие окна) они перестают принимать соединения и получают
    /// [`SHUTDOWN_GRACE`] на текущие запросы, затем оставшиеся соединения обрываются. Дальше — остановка помощника
    /// «Мой ПК» (не дольше нескольких секунд), снятие фоновых задач, удаление своего файла сеанса и значка в трее
    /// (только теперь, после фактической остановки). Упорядочивание файлов, если оно шло, обрывается вместе с
    /// процессом: штатной отмены у него нет, а применение устойчиво к обрыву (разбор при следующем запуске,
    /// `organizer::startup_recover`). Блокирующие задачи (упорядочивание, ожидание окна UAC) процесс не держат:
    /// `main` завершает рантайм со сроком и выходит.
    pub async fn wait(mut self) -> AppResult<()> {
        let mut servers: Vec<_> = self.tasks.drain(..2.min(self.tasks.len())).collect();
        let aborts: Vec<_> = servers.iter().map(|t| t.abort_handle()).collect();
        let stop = wait_shutdown(self.node.subscribe_shutdown());
        let all_done = async {
            for task in servers.iter_mut() {
                let _ = task.await;
            }
        };
        tokio::pin!(all_done);
        tokio::select! {
            _ = &mut all_done => {}
            _ = async { stop.await; tokio::time::sleep(SHUTDOWN_GRACE).await } => {
                for a in &aborts {
                    a.abort();
                }
                let _ = tokio::time::timeout(std::time::Duration::from_secs(1), &mut all_done).await;
            }
        }
        if self.node.shutdown_requested() {
            // Идущий сеанс управления экраном: отпустить клавиши и снять плашку.
            crate::remote::shutdown(&self.node);
            crate::screen_share::shutdown(&self.node);
            let node = Arc::clone(&self.node);
            let helper = tokio::task::spawn_blocking(move || {
                let _ = node.syshelp_helper.stop();
            });
            let _ = tokio::time::timeout(HELPER_STOP_WAIT, helper).await;
            for task in &self.tasks {
                task.abort();
            }
            crate::desktop::remove_session(&self.node.data_dir);
            let _ = tokio::task::spawn_blocking(|| {
                crate::tray::hide_and_wait(std::time::Duration::from_secs(2))
            })
            .await;
        } else {
            for task in self.tasks.drain(..) {
                let _ = task.await;
            }
        }
        Ok(())
    }

    pub fn abort(self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Занятый peer-порт: слушатель, слушает ли он IPv6 (dual-stack), и причина отката на IPv4, если был.
pub struct PeerListener {
    pub listener: TcpListener,
    pub dual_stack: bool,
    pub fallback_reason: Option<String>,
}

/// Dual-stack сокет `[::]:port` (IPv6 и IPv4 вместе). На Linux/macOS/Android — с SO_REUSEADDR, как у
/// `tokio::net::TcpListener::bind` (перезапуск узла не ждёт TIME_WAIT). На Windows — SO_EXCLUSIVEADDRUSE:
/// без него Windows молча даёт привязать dual-stack `[::]:port` рядом с чужим сокетом на `[::]`/`[::1]`/`127.0.0.1`
/// того же порта (даже если тот сам эксклюзивный), и часть входящих уходит чужому процессу, а узел считает себя
/// dual-stack. С флагом такая привязка честно падает (WSAEADDRINUSE) и узел откатывается на `0.0.0.0`; другой процесс
/// тоже не сможет встать на этот порт поверх узла. Повторная привязка после перезапуска с соединениями в TIME_WAIT
/// не мешает (проверено на Windows 11).
fn bind_dual_stack(peer_port: u16) -> std::io::Result<TcpListener> {
    let socket = socket2::Socket::new(
        socket2::Domain::IPV6,
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )?;
    socket.set_only_v6(false)?;
    #[cfg(not(windows))]
    socket.set_reuse_address(true)?;
    #[cfg(windows)]
    socket.set_exclusive_address(true)?;
    let addr = std::net::SocketAddr::from(([0u16; 8], peer_port));
    socket.bind(&addr.into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    TcpListener::from_std(std_listener)
}

/// Поднимает peer-порт: сначала dual-stack `[::]` (IPv6 и IPv4 вместе), при недоступности IPv6 —
/// обычный `0.0.0.0`; причина отката возвращается для журнала.
pub async fn bind_peer_listener(peer_port: u16) -> AppResult<PeerListener> {
    let reason = match bind_dual_stack(peer_port) {
        Ok(listener) => {
            return Ok(PeerListener {
                listener,
                dual_stack: true,
                fallback_reason: None,
            })
        }
        Err(e) => e.to_string(),
    };
    let listener = TcpListener::bind(("0.0.0.0", peer_port))
        .await
        .map_err(|e| AppError::internal(format!("cannot bind peer port {peer_port}: {e}")))?;
    Ok(PeerListener {
        listener,
        dual_stack: false,
        fallback_reason: Some(reason),
    })
}

/// Записывает в узел результат привязки peer-порта: флаг dual-stack и одну строку журнала об откате на IPv4.
pub fn record_peer_bind(node: &Node, dual_stack: bool, fallback_reason: Option<&str>) {
    node.peer_dual_stack
        .store(dual_stack, std::sync::atomic::Ordering::Relaxed);
    node.peer_listening
        .store(true, std::sync::atomic::Ordering::Relaxed);
    *node.peer_bind_fallback.lock().expect("peer bind lock") = fallback_reason.map(str::to_string);
    if let Some(reason) = fallback_reason {
        let line = format!(
            "порт {}: IPv6 [::] недоступен ({reason}), только IPv4 0.0.0.0",
            node.peer_port
        );
        eprintln!("peer listener: {line}");
        crate::applog::temp(node, "network", "Peer-порт слушает только IPv4", &line);
    }
}

/// Peer-порт узла: TLS и простой HTTP на одном сокете. Без сертификата (ошибка диска) — только HTTP.
/// Без сигнала остановки: снятие задачи закрывает и соединения.
pub async fn serve_peer(node: std::sync::Arc<Node>, listener: TcpListener) {
    match peer_tls_listener(&node, listener).await {
        Ok(listener) => {
            use axum::serve::ListenerExt;
            let _ = axum::serve(
                listener.tap_io(|_io| {}),
                peer_router(node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        }
        Err(listener) => {
            let _ = axum::serve(
                listener,
                peer_router(node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        }
    }
}

/// То же с корректной остановкой (работающий узел).
async fn serve_peer_until(
    node: std::sync::Arc<Node>,
    listener: TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) {
    match peer_tls_listener(&node, listener).await {
        Ok(listener) => serve_tls_until(listener, peer_router(node), shutdown).await,
        Err(listener) => {
            let _ = axum::serve(
                listener,
                peer_router(node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown)
            .await;
        }
    }
}

async fn peer_tls_listener(
    node: &std::sync::Arc<Node>,
    listener: TcpListener,
) -> Result<crate::tls::TlsListener, TcpListener> {
    match crate::tls::server_config(node) {
        Ok(config) => Ok(crate::tls::TlsListener::new(
            listener,
            config,
            node.tls_conns.clone(),
        )),
        Err(e) => {
            crate::applog::important(
                node,
                "error",
                "security",
                "Шифрование peer-порта не поднялось",
                &e.message,
            );
            Err(listener)
        }
    }
}

/// Peer API поверх TLS. Адрес клиента передаётся в запрос (`ConnectInfo<SocketAddr>`) так же, как без TLS:
/// иначе все клиенты выглядели бы как 127.0.0.1 (освобождение loopback, общий лимит, мимо чёрного списка).
/// `TlsListener` — свой тип, а axum умеет отдавать адрес для своих обёрток, поэтому слушатель оборачивается
/// пустым `tap_io` (`TapIo<L, F>` реализует `Connected` для `L::Addr = SocketAddr`).
pub async fn serve_tls(listener: crate::tls::TlsListener, router: axum::Router) {
    serve_tls_until(listener, router, std::future::pending::<()>()).await;
}

/// То же, что `serve_tls`, но сервер завершается, когда `shutdown` разрешится (корректная остановка узла).
pub async fn serve_tls_until(
    listener: crate::tls::TlsListener,
    router: axum::Router,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) {
    use axum::serve::ListenerExt;
    let listener = listener.tap_io(|_io| {});
    let _ = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await;
}

/// Ждёт запрос остановки узла (`Node::request_shutdown`).
pub async fn wait_shutdown(mut rx: tokio::sync::watch::Receiver<bool>) {
    let _ = rx.wait_for(|v| *v).await;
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

/// Объявленный адрес при запуске и признак «определён узлом сам». Адрес, заданный владельцем (`--advertise-url`),
/// берётся как есть и при смене сети не меняется; без него — `http://<адрес в сети>:<peer_port>`, который
/// `reach::refresh_advertise_to` пересчитывает при смене сети.
pub fn initial_advertise(
    advertise_url: Option<String>,
    peer_port: u16,
    lan_ip: &str,
) -> (String, bool) {
    match advertise_url.filter(|u| !u.trim().is_empty()) {
        Some(manual) => (manual, false),
        None => (format!("http://{lan_ip}:{peer_port}"), true),
    }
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

/// Поднять узел: занять порты, открыть базу, запустить обнаружение,
/// HTTP-серверы и фоновые задачи. Возвращает управление после старта.
pub async fn start(opts: ServeOptions) -> AppResult<RunningNode> {
    let ServeOptions {
        data_dir,
        port,
        peer_port,
        name,
        advertise_url,
        open_window,
    } = opts;
    let local_listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| AppError::internal(format!("cannot bind local port {port}: {e}")))?;
    let PeerListener {
        listener: peer_listener,
        dual_stack: peer_dual_stack,
        fallback_reason,
    } = bind_peer_listener(peer_port).await?;
    let local_addr = local_listener.local_addr()?;
    let peer_addr = peer_listener.local_addr()?;
    let actual_peer_port = peer_addr.port();
    let device_name = name.unwrap_or_else(|| default_device_name(&data_dir));
    let (advertise_url, advertise_auto) =
        initial_advertise(advertise_url, actual_peer_port, &detect_lan_ip());
    let node = Node::open(NodeConfig {
        data_dir: data_dir.clone(),
        node_name: device_name,
        local_port: local_addr.port(),
        peer_port: actual_peer_port,
        advertise_url: Some(advertise_url),
    })?;
    node.advertise_auto
        .store(advertise_auto, std::sync::atomic::Ordering::Relaxed);
    crate::applog::log_startup(&node);
    crate::explorer::startup(&node);
    record_peer_bind(&node, peer_dual_stack, fallback_reason.as_deref());
    crate::desktop::write_session(&data_dir, local_addr.port(), &node.local_token);
    crate::autostart::refresh_on_start(&node);
    let identity = node.identity();
    println!("DPP node '{}' ({})", identity.name, identity.device_id);
    let local_url = format!(
        "http://127.0.0.1:{}/?t={}",
        local_addr.port(),
        node.local_token
    );
    println!("  Web UI / local API: {local_url}");
    println!(
        "  Peer API (network): http://{}:{} (advertised as {})",
        if peer_dual_stack { "[::]" } else { "0.0.0.0" },
        peer_addr.port(),
        node.advertise_url()
    );
    println!("  Data directory: {}", data_dir.display());
    crate::discovery::spawn(Arc::clone(&node));
    let mut tasks = Vec::new();
    let local_node = Arc::clone(&node);
    let local_stop = wait_shutdown(node.subscribe_shutdown());
    tasks.push(tokio::spawn(async move {
        let _ = axum::serve(
            local_listener,
            local_router(local_node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(local_stop)
        .await;
    }));
    let peer_node = Arc::clone(&node);
    let peer_stop = wait_shutdown(node.subscribe_shutdown());
    tasks.push(tokio::spawn(async move {
        serve_peer_until(peer_node, peer_listener, peer_stop).await;
    }));
    // Управление экраном через интернет: только если его разрешили на этом устройстве.
    let internet_node = Arc::clone(&node);
    tasks.push(tokio::spawn(async move {
        crate::remote::internet::apply(&internet_node).await;
    }));
    // Торрент-движок, которым пользуются другие устройства, поднимается вместе с программой.
    tokio::spawn(crate::engine_addon::boot(Arc::clone(&node)));
    // Входящие через Tor: отдельный порт на 127.0.0.1, только если Tor включён и задан каталог скрытого сервиса.
    crate::tor::apply_listener(&node).await;
    // Смена сети (другой Wi-Fi, кабель, VPN): автоматически определённый адрес пересчитывается раз в 30 с без
    // перезапуска. Задача в `tasks`: `RunningNode::abort` снимает её вместе с серверами.
    tasks.push(crate::reach::spawn_advertise_refresh(
        &node,
        std::time::Duration::from_secs(crate::reach::ADVERTISE_REFRESH_SECS),
        crate::reach::current_lan_ip,
    ));
    if open_window {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let profile = data_dir.join("ui-profile");
        let watch_node = Arc::clone(&node);
        // Закрытие окна по умолчанию останавливает узел; в фоне он остаётся, только если пользователь включил
        // `keep_running_on_close` или нажал «Свернуть в трей» (тогда показывается значок в трее).
        crate::desktop::show_tray_icon(&node);
        if crate::desktop::open_and_watch(&local_url, &profile, move |was_open| {
            if was_open {
                crate::desktop::window_closed_local(&watch_node);
            }
        }) {
            println!("  Desktop window opened (app mode)");
        } else {
            println!("  No Chromium/Edge browser found; open the link above manually");
            // Окна нет совсем: узел виден хотя бы значком.
            crate::desktop::keep_visible_in_background(&node, local_url.clone(), false);
        }
    } else {
        // Запуск без окна (автозапуск, `--no-window`): фоновый процесс не бывает невидимым — значок в трее
        // (`tray_session = true`, крестик окна потом вернёт узел в трей); значок не появился — окно приложения.
        crate::desktop::keep_visible_in_background(&node, local_url.clone(), true);
    }
    let backup_node = Arc::clone(&node);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tick.tick().await;
            if let Err(e) = crate::chat::purge_trash(&backup_node, chrono::Utc::now()) {
                eprintln!("chat trash purge failed: {}", e.message);
            }
            crate::passport::maintenance(&backup_node);
            crate::contacts::maintenance(&backup_node).await;
            crate::reach::maintenance(&backup_node).await;
            let _ = crate::knocks::prune_attempts(&backup_node, crate::crypto::now_unix());
            crate::tunnel::maintenance(&backup_node).await;
            crate::remote::internet::apply(&backup_node).await;
            crate::status::refresh_if_due(&backup_node).await;
            match crate::extras::maybe_scheduled_backup(&backup_node) {
                Ok(true) => crate::applog::temp(
                    &backup_node,
                    "backup",
                    "Плановая резервная копия создана",
                    "",
                ),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("scheduled backup failed: {}", e.message);
                    crate::applog::important(
                        &backup_node,
                        "error",
                        "backup",
                        "Плановая резервная копия не удалась",
                        &e.message,
                    );
                    let _ = crate::notifications::emit(
                        &backup_node,
                        "backups",
                        "Резервная копия не создана",
                        &e.message,
                        None,
                    );
                }
            }
        }
    });
    // Голосовые из чата скачиваются сами (отдельно, чтобы долгая загрузка не задерживала синхронизацию).
    let voice_node = Arc::clone(&node);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            tick.tick().await;
            crate::attachments::auto_fetch(&voice_node).await;
        }
    });
    // Фоновая синхронизация со всеми активными устройствами семьи: раз в `sync_interval_secs` (по умолчанию 300 секунд,
    // 0 выключает). Первый проход через ~20 секунд после запуска. Параллельно проход не идёт (см. `BgSyncGuard`).
    let sync_node = Arc::clone(&node);
    tokio::spawn(async move {
        let now = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        };
        let first_interval = crate::sync::sync_interval_secs(&sync_node) as i64;
        let mut last_run = now() - first_interval + 20;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            tick.tick().await;
            let interval = crate::sync::sync_interval_secs(&sync_node);
            if crate::sync::background_due(interval, last_run, now()) {
                crate::sync::background_sync_once(&sync_node).await;
                last_run = now();
            }
        }
    });
    // Своё изменение (сообщение, чат, прочтение, правка, удаление) уходит семье сразу, не дожидаясь интервала.
    let push_node = Arc::clone(&node);
    tokio::spawn(async move { crate::sync::push_loop(&push_node).await });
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
    open_section: Option<String>,
) -> AppResult<()> {
    // Ярлык при уже работающем узле просто открывает его окно; выключает узел кнопка «Выключить полностью»
    // (или закрытие окна, если не включена работа в фоне и не выбрано «Свернуть в трей»).
    if open_window {
        if let Some(section) = open_section.as_deref() {
            crate::desktop::notify_running_section(&data_dir, section).await;
        }
        if crate::desktop::reuse_running(&data_dir).await
            || crate::desktop::reuse_other_running(&data_dir).await
        {
            return Ok(());
        }
    }
    let window_dir = open_window.then(|| data_dir.clone());
    let running = start(ServeOptions {
        data_dir,
        port,
        peer_port,
        name,
        advertise_url,
        open_window,
    })
    .await?;
    if let Some(dir) = window_dir.as_deref() {
        crate::desktop::remember_running_ui(dir);
    }
    // «Открыть раздел» для уже запущенного окна: страница сама спросит его при следующем опросе.
    if let Some(section) = open_section.as_deref() {
        let _ = running.node.set_setting("ui_open_section", section);
    }
    // Гарантированный выход: если после запроса остановки что-то зависнет, сторож завершит процесс сам.
    crate::desktop::spawn_exit_watchdog(&running.node);
    running.wait().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn accept_from(
        listener: &TcpListener,
        connect_to: std::net::SocketAddr,
    ) -> std::net::SocketAddr {
        let (client, accepted) = tokio::join!(
            tokio::net::TcpStream::connect(connect_to),
            listener.accept()
        );
        let client = client.expect("connect");
        let (_stream, peer) = accepted.expect("accept");
        assert_eq!(
            peer.ip().to_canonical(),
            client.local_addr().expect("local").ip().to_canonical()
        );
        peer
    }

    fn ipv6_loopback_available() -> bool {
        std::net::TcpListener::bind("[::1]:0").is_ok()
    }

    #[tokio::test]
    async fn dual_stack_listener_accepts_ipv6_and_ipv4_loopback() {
        let bound = bind_peer_listener(0).await.expect("bind");
        let port = bound.listener.local_addr().expect("addr").port();
        // IPv4 работает при любом исходе привязки.
        let v4 = accept_from(&bound.listener, ([127, 0, 0, 1], port).into()).await;
        assert_eq!(
            v4.ip().to_canonical(),
            std::net::IpAddr::from([127, 0, 0, 1])
        );
        if !ipv6_loopback_available() {
            eprintln!("SKIP: IPv6 loopback недоступен в этой среде; проверен только IPv4 (dual_stack = {})", bound.dual_stack);
            return;
        }
        assert!(
            bound.dual_stack,
            "IPv6 есть, а слушатель не dual-stack: {:?}",
            bound.fallback_reason
        );
        assert!(bound.fallback_reason.is_none());
        assert!(bound.listener.local_addr().expect("addr").is_ipv6());
        // IPv4-клиент приходит через dual-stack сокет как `::ffff:127.0.0.1`.
        assert!(v4.is_ipv6(), "{v4}");
        let v6 = accept_from(
            &bound.listener,
            (std::net::Ipv6Addr::LOCALHOST, port).into(),
        )
        .await;
        assert_eq!(v6.ip(), std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST));
    }

    /// Занимает IPv6-часть порта обычным чужим сокетом: `addr` в режиме v6only (IPv4 `0.0.0.0` того же порта
    /// остаётся свободным), без SO_REUSEADDR и без эксклюзивности, слушает. Возвращает сокет и порт.
    fn occupy_ipv6_only(addr: std::net::Ipv6Addr) -> (socket2::Socket, u16) {
        let socket = socket2::Socket::new(
            socket2::Domain::IPV6,
            socket2::Type::STREAM,
            Some(socket2::Protocol::TCP),
        )
        .expect("IPv6 socket");
        socket.set_only_v6(true).expect("v6only");
        socket
            .bind(&std::net::SocketAddr::from((addr, 0)).into())
            .expect("bind v6only");
        socket.listen(16).expect("listen");
        let port = socket
            .local_addr()
            .expect("addr")
            .as_socket()
            .expect("inet")
            .port();
        (socket, port)
    }

    /// Настоящий отказ dual-stack: IPv6-часть peer-порта занята другим сокетом на `[::]`, поэтому привязка `[::]`
    /// падает, узел откатывается на `0.0.0.0` того же порта, принимает по 127.0.0.1, флаг dual-stack = false,
    /// а причина попадает в журнал.
    #[tokio::test]
    async fn peer_listener_falls_back_to_ipv4_when_ipv6_port_is_taken() {
        if !ipv6_loopback_available() {
            eprintln!("SKIP: IPv6 в этой среде нет; откат проверяет dual_stack_listener_accepts_ipv6_and_ipv4_loopback");
            return;
        }
        let (occupier, port) = occupy_ipv6_only(std::net::Ipv6Addr::UNSPECIFIED);
        // Сначала сама предпосылка: dual-stack `[::]:port` действительно не занимается.
        let direct = bind_dual_stack(port);
        assert!(
            direct.is_err(),
            "dual-stack привязка рядом с занятым [::]:{port} должна падать"
        );
        drop(direct);
        let bound = bind_peer_listener(port).await.expect("откат на 0.0.0.0");
        assert!(!bound.dual_stack);
        let reason = bound.fallback_reason.clone().expect("причина отката");
        assert!(!reason.is_empty());
        let addr = bound.listener.local_addr().expect("addr");
        assert!(addr.is_ipv4() && addr.ip().is_unspecified(), "{addr}");
        assert_eq!(addr.port(), port, "откат на тот же порт");
        let v4 = accept_from(&bound.listener, ([127, 0, 0, 1], port).into()).await;
        assert!(v4.is_ipv4(), "{v4}");
        // Узел получает флаг false и одну строку журнала с той же причиной.
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        node.peer_dual_stack
            .store(true, std::sync::atomic::Ordering::Relaxed);
        record_peer_bind(&node, bound.dual_stack, bound.fallback_reason.as_deref());
        assert!(!node
            .peer_dual_stack
            .load(std::sync::atomic::Ordering::Relaxed));
        let log = crate::applog::list(&node, 50, false, None, Some("network")).unwrap();
        let entries = log["entries"].as_array().cloned().unwrap_or_default();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0]["details"]
                .as_str()
                .unwrap_or_default()
                .contains(&reason),
            "{entries:?}"
        );
        drop(occupier);
    }

    /// Windows: чужой сокет на `[::1]` того же порта. Без SO_EXCLUSIVEADDRUSE dual-stack привязка проходила бы
    /// молча, а подключения к `[::1]` уходили бы чужому процессу. С флагом — честный откат на IPv4.
    /// (На macOS/BSD привязка «общего» адреса рядом с конкретным при SO_REUSEADDR разрешена, поэтому только Windows.)
    #[cfg(windows)]
    #[tokio::test]
    async fn peer_listener_does_not_share_port_with_foreign_ipv6_loopback_socket() {
        if !ipv6_loopback_available() {
            eprintln!("SKIP: IPv6 loopback недоступен");
            return;
        }
        let (occupier, port) = occupy_ipv6_only(std::net::Ipv6Addr::LOCALHOST);
        let bound = bind_peer_listener(port).await.expect("откат на 0.0.0.0");
        assert!(!bound.dual_stack, "dual-stack рядом с чужим [::1]:{port}");
        assert!(bound.fallback_reason.is_some());
        let addr = bound.listener.local_addr().expect("addr");
        assert!(addr.is_ipv4() && addr.port() == port, "{addr}");
        let v4 = accept_from(&bound.listener, ([127, 0, 0, 1], port).into()).await;
        assert!(v4.is_ipv4(), "{v4}");
        drop(occupier);
    }

    /// Windows: эксклюзивный dual-stack слушатель заново занимает свой порт сразу после закрытия, даже когда
    /// соединения остались в TIME_WAIT (перезапуск узла не теряет IPv6).
    #[cfg(windows)]
    #[tokio::test]
    async fn exclusive_dual_stack_rebinds_after_connections_in_time_wait() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let first = bind_dual_stack(0).expect("bind");
        let port = first.local_addr().expect("addr").port();
        let (client, accepted) = tokio::join!(
            tokio::net::TcpStream::connect(("127.0.0.1", port)),
            first.accept()
        );
        let mut client = client.expect("connect");
        let (mut server_side, _) = accepted.expect("accept");
        // Сервер закрывает первым: TIME_WAIT остаётся на стороне peer-порта.
        server_side.shutdown().await.expect("shutdown");
        drop(server_side);
        let mut buf = [0u8; 1];
        let _ = client.read(&mut buf).await;
        drop(client);
        drop(first);
        let again = bind_dual_stack(port);
        assert!(
            again.is_ok(),
            "повторная привязка {port}: {:?}",
            again.err()
        );
    }

    fn open_node(dir: &Path) -> Arc<Node> {
        Node::open(NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "srv".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some("http://192.168.1.5:4000".into()),
        })
        .expect("node")
    }

    #[test]
    fn peer_bind_result_sets_flag_and_logs_fallback_once() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        record_peer_bind(&node, true, None);
        assert!(node
            .peer_dual_stack
            .load(std::sync::atomic::Ordering::Relaxed));
        let count = || {
            let v = crate::applog::list(&node, 50, false, None, Some("network")).unwrap();
            v["entries"].as_array().map(|a| a.len()).unwrap_or(0)
        };
        assert_eq!(count(), 0, "без отката журнал молчит");
        record_peer_bind(&node, false, Some("address in use"));
        assert!(!node
            .peer_dual_stack
            .load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(count(), 1);
    }

    #[tokio::test]
    async fn tls_peer_requests_carry_real_client_address() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let config = crate::tls::server_config(&node).expect("tls config");
        let tcp = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = tcp.local_addr().expect("addr").port();
        // Маршрут отдаёт ConnectInfo: без него экстрактор отвечает 500.
        let router = axum::Router::new().route(
            "/ip",
            axum::routing::get(
                |axum::extract::ConnectInfo(a): axum::extract::ConnectInfo<
                    std::net::SocketAddr,
                >| async move { a.to_string() },
            ),
        );
        let server = tokio::spawn(serve_tls(
            crate::tls::TlsListener::new(tcp, config, node.tls_conns.clone()),
            router,
        ));
        // Молчащий клиент (без ClientHello) не мешает следующему рукопожатию.
        let _silent = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("silent");
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connect");
        let client_addr = stream.local_addr().expect("local");
        let connector =
            tokio_rustls::TlsConnector::from(crate::tls::client_config().expect("client"));
        let name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
        let mut tls = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            connector.connect(name, stream),
        )
        .await
        .expect("рукопожатие не ждёт молчащего клиента")
        .expect("handshake");
        tls.write_all(b"GET /ip HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .expect("write");
        let mut resp = Vec::new();
        let _ = tls.read_to_end(&mut resp).await;
        let resp = String::from_utf8_lossy(&resp);
        assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
        assert!(
            resp.ends_with(&client_addr.to_string()),
            "адрес клиента {client_addr} в ответе: {resp}"
        );
        server.abort();
    }
}
