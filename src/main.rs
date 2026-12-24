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
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
    },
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
        // Запуск без параметров (двойной щелчок по загруженному файлу): установка или открытие окна.
        if let Err(e) = dpp::desktop::default_launch() {
            eprintln!("error: {}", e.message);
            std::process::exit(1);
        }
        return;
    };
    let result = match command {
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
            dpp::server::run_serve(data_dir, port, peer_port, name, advertise_url, false).await
        }
        Commands::Ui {
            data_dir,
            port,
            peer_port,
            name,
            advertise_url,
            no_window,
            demo,
        } => {
            if demo {
                std::env::set_var("DPP_DEMO", "1");
            }
            dpp::server::run_serve(data_dir, port, peer_port, name, advertise_url, !no_window).await
        }
        Commands::Info { data_dir } => run_info(&data_dir),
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
