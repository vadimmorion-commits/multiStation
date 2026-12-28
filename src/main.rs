#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clap::{Parser, Subcommand};
use dpp::crypto;
use dpp::{AppResult, Node, NodeConfig};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "dpp",
    version,
    about = "Distributed Personal Platform — MVP1 node"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a local node: web UI/API on localhost and peer API for other nodes
    Serve {
        /// Data directory (SQLite database, blobs, backups). Default: `data` in the current folder; for the program
        /// installed into Program Files — `%LOCALAPPDATA%\MultiStation\data`
        #[arg(long)]
        data_dir: Option<PathBuf>,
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
        /// Data directory (SQLite database, blobs, backups). Default: `data` in the current folder; for the program
        /// installed into Program Files — `%LOCALAPPDATA%\MultiStation\data`
        #[arg(long)]
        data_dir: Option<PathBuf>,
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
        /// Open a section at start: photos, videos or chats (other values are ignored)
        #[arg(long)]
        open: Option<String>,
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
    /// Maintainer: add a second signature (another key) to a signed manifest or status file
    ReleaseCosign {
        #[arg(long)]
        key: PathBuf,
        /// File that was signed (release-manifest.json or release-status.json)
        #[arg(long)]
        file: PathBuf,
        /// Its signature file (release-manifest.sig.json or release-status.sig.json)
        #[arg(long)]
        sig: PathBuf,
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
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
    /// Installer: move an old per-user installation (%LOCALAPPDATA%\MultiStation, 0.2.x) to this installed copy
    #[command(hide = true)]
    MigrateLegacy,
    /// Installer: start the node again after a silent update with the arguments it had before
    #[command(hide = true)]
    Relaunch {
        #[arg(long)]
        args_hex: String,
    },
}

/// Папка данных всегда полным путём: с относительным Edge/Chrome не создаёт свой профиль окна, окно
/// открывается в обычном браузере и «Свернуть в трей» не может его закрыть.
fn data_dir_or_default(dir: Option<PathBuf>) -> PathBuf {
    let dir = dir.unwrap_or_else(dpp::install_mode::default_data_dir);
    std::path::absolute(&dir).unwrap_or(dir)
}

async fn run_node_command(command: Commands) -> AppResult<()> {
    match command {
        Commands::Serve {
            data_dir,
            port,
            peer_port,
            name,
            advertise_url,
            demo,
        } => {
            if demo {
                std::env::set_var("DPP_DEMO", "1");
            }
            let data_dir = data_dir_or_default(data_dir);
            dpp::install_mode::migrate_on_start(&data_dir).await;
            dpp::server::run_serve(data_dir, port, peer_port, name, advertise_url, false, None)
                .await
        }
        Commands::Ui {
            data_dir,
            port,
            peer_port,
            name,
            advertise_url,
            no_window,
            demo,
            open,
        } => {
            if demo {
                std::env::set_var("DPP_DEMO", "1");
            }
            let data_dir = data_dir_or_default(data_dir);
            dpp::install_mode::migrate_on_start(&data_dir).await;
            let open = open
                .as_deref()
                .and_then(dpp::desktop::clean_open_section)
                .map(str::to_string);
            dpp::server::run_serve(
                data_dir,
                port,
                peer_port,
                name,
                advertise_url,
                !no_window,
                open,
            )
            .await
        }
        _ => Err(dpp::AppError::bad_request("not a node command")),
    }
}

fn run_info(data_dir: &std::path::Path) -> AppResult<()> {
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "device".to_string());
    // Служебное открытие без разбора упорядочивания: живой сервер на том же каталоге — владелец восстановления,
    // и его идущее применение нельзя принимать за оборванное.
    let node = Node::open_with(
        NodeConfig {
            data_dir: data_dir.to_path_buf(),
            node_name: format!("{host}-info"),
            local_port: 0,
            peer_port: 0,
            advertise_url: Some("http://127.0.0.1:0".to_string()),
        },
        false,
    )?;
    let identity = node.identity();
    let conn = node.db.lock().expect("db lock");
    let events: i64 = conn.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))?;
    let network: Option<(String, String, String)> = conn
        .query_row(
            "SELECT network_id, name, owner_device_id FROM networks LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    println!("Device: {} ({})", identity.name, identity.device_id);
    match network {
        Some((id, name, owner)) => println!("Network: {name} ({id}), owner {owner}"),
        None => println!("Network: not created yet"),
    }
    println!("Events: {events}");
    Ok(())
}

fn main() {
    // Помощник администратора «Мой ПК» (`dpp.exe syshelp-helper --handoff <файл> --sha256 <hex>`, запускает узел через
    // UAC) — первым делом, до разбора параметров и tokio: он сразу ограничивает поиск DLL папкой System32 и не открывает
    // ни базу, ни сеть; код выхода — причина завершения.
    if let Some(code) = dpp::syshelp::helper::early_helper_entry() {
        std::process::exit(code);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|e| {
            eprintln!("error: tokio runtime: {e}");
            std::process::exit(1);
        });
    runtime.block_on(async_main());
    // Гарантированный выход после остановки узла: блокирующие задачи (`spawn_blocking` — упорядочивание файлов,
    // ожидание ответа в окне UAC) не держат процесс. Упорядочивание устойчиво к обрыву (разбор при следующем запуске),
    // значок в трее и файл сеанса уже убраны в `RunningNode::wait`.
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    std::process::exit(0);
}

async fn async_main() {
    let _ = crypto::now_unix();
    let cli = Cli::parse();
    let Some(command) = cli.command else {
        // Запуск без параметров (двойной щелчок): окно приложения. Программа себя больше не копирует (блок 28):
        // установленная берёт данные из профиля, прежняя и portable — из `data` рядом с exe.
        if cfg!(windows) && dpp::install_mode::open_installed_instead() {
            return;
        }
        let result = if cfg!(windows) {
            let data_dir = dpp::install_mode::launch_data_dir();
            dpp::install_mode::migrate_on_start(&data_dir).await;
            dpp::server::run_serve(data_dir, 3900, 4000, None, None, true, None).await
        } else {
            Err(dpp::AppError::bad_request(
                "no command given: run `dpp ui` or `dpp serve`",
            ))
        };
        if let Err(e) = result {
            eprintln!("error: {}", e.message);
            std::process::exit(1);
        }
        return;
    };
    let result = match command {
        c @ (Commands::Serve { .. } | Commands::Ui { .. }) => run_node_command(c).await,
        Commands::Relaunch { args_hex } => match dpp::install_mode::decode_relaunch(&args_hex) {
            Ok(args) => match Cli::try_parse_from(std::iter::once("dpp".to_string()).chain(args)) {
                Ok(Cli {
                    command: Some(c @ (Commands::Serve { .. } | Commands::Ui { .. })),
                }) => Box::pin(run_node_command(c)).await,
                _ => Err(dpp::AppError::bad_request("bad relaunch arguments")),
            },
            Err(e) => Err(dpp::AppError::bad_request(e)),
        },
        Commands::MigrateLegacy => {
            for line in dpp::install_mode::migrate_legacy().await {
                println!("{line}");
            }
            Ok(())
        }
        Commands::Info { data_dir } => run_info(&data_dir_or_default(data_dir)),
        Commands::ReleaseKeygen { out } => dpp::release::keygen(&out).map(|pk| {
            println!("public key (put into OFFICIAL_PUBLIC_KEYS): {pk}");
            println!(
                "private key written to {}: keep it OUT of the repository and back it up",
                out.display()
            );
        }),
        Commands::ReleaseStatus {
            key,
            latest,
            revoked,
            valid_days,
            message,
            out_dir,
        } => {
            let list: Vec<String> = revoked
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            dpp::status::sign_status(&latest, &list, valid_days, &message, &key, &out_dir)
                .map(|_| println!("release status written to {}", out_dir.display()))
        }
        Commands::ReleaseCosign { key, file, sig } => dpp::release::cosign(&file, &sig, &key)
            .map(|pk| println!("signature added for key {pk}")),
        Commands::ReleaseSign {
            key,
            version,
            out_dir,
            files,
        } => dpp::release::sign_release(&version, &files, &key, &out_dir)
            .map(|_| println!("manifest and signature written to {}", out_dir.display())),
    };
    if let Err(e) = result {
        eprintln!("error: {}", e.message);
        std::process::exit(1);
    }
}
