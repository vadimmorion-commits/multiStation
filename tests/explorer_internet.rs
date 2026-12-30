//! Проводник через интернет: настоящие узлы и соединения iroh на 127.0.0.1 без посредников и внешних серверов.
//! Вместо дисков — временные папки.

use dpp::db::{Node, NodeConfig};
use dpp::explorer::access::{self, Config, OwnDevice, Share};
use dpp::explorer::jobs::{self, Place, Progress, Request, Side};
use dpp::remote::internet::{self, Change, TestNet};
use dpp::security::Proof;
use dpp::sync;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

/// Адрес из диапазона для примеров: дома такого устройства нет.
const AWAY: &str = "http://203.0.113.9:4000";

/// Кто где слушает: ключ устройства → узел.
type Phonebook = Arc<Mutex<HashMap<String, Arc<Node>>>>;

struct Peer {
    node: Arc<Node>,
    url: String,
    files: PathBuf,
    book: Phonebook,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn id(&self) -> String {
        self.node.identity().device_id
    }

    fn key(&self) -> String {
        self.node.identity().public_key
    }

    async fn files_online(&self, on: bool) {
        self.change(Change {
            files: Some(on),
            ..Default::default()
        })
        .await;
    }

    async fn change(&self, change: Change<'_>) {
        internet::configure(&self.node, change, &Proof::default()).unwrap();
        internet::apply(&self.node).await;
    }

    fn sql(&self, sql: &str, args: &[&str]) {
        let conn = self.node.db.lock().unwrap();
        conn.execute(sql, rusqlite::params_from_iter(args)).unwrap();
    }

    fn write(&self, name: &str, body: &[u8]) {
        let path = self.files.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    /// Пропал из сети: дозвониться некуда, соединения оборваны без прощания.
    fn lose(&self, other: &Peer) {
        self.book.lock().unwrap().remove(&other.key());
        self.node.remote.internet.drop_calls_for_tests();
    }

    fn find_again(&self, other: &Peer) {
        let mut book = self.book.lock().unwrap();
        book.insert(other.key(), other.node.clone());
    }
}

async fn peer(name: &str, book: &Phonebook) -> Peer {
    static TRASH: OnceLock<()> = OnceLock::new();
    TRASH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("explorer-internet-trash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DPP_TRASH_DIR", &dir);
    });
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let node = Node::open(NodeConfig {
        data_dir: files.join("program-data"),
        node_name: name.into(),
        local_port: 0,
        peer_port: listener.local_addr().unwrap().port(),
        advertise_url: Some(url.clone()),
    })
    .unwrap();
    node.explorer.use_roots_for_tests(vec![files.clone()]);
    let peer = Peer {
        node: node.clone(),
        url,
        files,
        book: Arc::clone(book),
        _dir: dir,
    };
    book.lock().unwrap().insert(peer.key(), node.clone());
    let book = Arc::clone(book);
    node.remote.internet.use_net_for_tests(TestNet {
        bind: "127.0.0.1:0".parse().unwrap(),
        dial: Arc::new(move |key| {
            let node = book.lock().unwrap().get(key).cloned();
            node.map(|n| n.remote.internet.bound_for_tests())
                .unwrap_or_default()
        }),
    });
    tokio::spawn(dpp::server::serve_peer(node, listener));
    peer
}

async fn join(owner: &Peer, member: &Peer) {
    let invite = sync::create_invite(&owner.node).unwrap();
    let code = invite["invite_code"].as_str().unwrap().to_string();
    let joined = sync::join_network(member.node.clone(), &code)
        .await
        .unwrap();
    if joined["joined"] != true {
        owner.sql(
            "UPDATE devices SET status='active' WHERE device_id=?1",
            &[&member.id()],
        );
        sync::join_network(member.node.clone(), &code)
            .await
            .unwrap();
    }
}

/// `a` уехал и открывает файлы `b`; домашнего адреса `b` у него нет. Интернет пока выключен у обоих.
async fn pair() -> (Peer, Peer) {
    let book = Phonebook::default();
    let a = peer("Ноутбук", &book).await;
    let b = peer("Домашний ПК", &book).await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;
    address(&a, &b, AWAY);
    (a, b)
}

fn address(at: &Peer, of: &Peer, address: &str) {
    at.sql(
        "UPDATE devices SET address=?2 WHERE device_id=?1",
        &[&of.id(), address],
    );
}

async fn online(a: &Peer, b: &Peer) {
    a.files_online(true).await;
    b.files_online(true).await;
}

fn configure(owner: &Peer, own: &[&Peer], shares: Vec<Share>) {
    let own = own
        .iter()
        .map(|p| OwnDevice {
            device_id: p.id(),
            public_key: p.key(),
        })
        .collect();
    let config = Config {
        network_id: owner.node.network_id().unwrap(),
        own,
        shares,
    };
    access::save(&owner.node, &config).unwrap();
}

fn parts(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn place(device: &str, path: &str) -> Place {
    Place {
        device: device.to_string(),
        root: "t0".to_string(),
        parts: parts(path),
    }
}

/// Что видно на другом устройстве: доступ и корни — или код отказа.
async fn look(a: &Peer, b: &Peer) -> (String, Vec<String>) {
    let side = match Side::new(&a.node, &b.id()) {
        Ok(side) => side,
        Err(e) => return (e.code.unwrap_or("?").to_string(), Vec::new()),
    };
    match side.roots(&a.node).await {
        Ok(reply) => {
            let reply = serde_json::to_value(reply).unwrap();
            let ids = reply["roots"].as_array().unwrap().iter();
            (
                reply["access"].as_str().unwrap().to_string(),
                ids.map(|r| r["id"].as_str().unwrap().to_string()).collect(),
            )
        }
        Err(e) => (e.code.unwrap_or("?").to_string(), Vec::new()),
    }
}

fn link(a: &Peer, b: &Peer) -> &'static str {
    Side::new(&a.node, &b.id()).unwrap().link(&a.node)
}

fn job(at: &Peer, id: &str) -> Progress {
    let all = jobs::all(&at.node);
    all.into_iter().find(|j| j.id == id).unwrap()
}

async fn until(at: &Peer, id: &str, what: &str, done: impl Fn(&Progress) -> bool) -> Progress {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(60) {
        let job = job(at, id);
        if done(&job) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
    let state = serde_json::to_string(&job(at, id)).unwrap();
    panic!("не дождались: {what}: {state}");
}

async fn start(at: &Peer, from: Place, name: &str, to: Place) -> String {
    let request = Request {
        from,
        names: vec![name.to_string()],
        to,
        conflicts: String::new(),
        remove: false,
    };
    jobs::start(&at.node, request).await.unwrap()
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

fn part_files(at: &Peer) -> usize {
    std::fs::read_dir(&at.files)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".dpp-part"))
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn files_have_their_own_switch_on_both_sides() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    assert_eq!(look(&a, &b).await.0, "explorer_not_home");

    // Управление экраном через интернет разрешено у обоих: файлов это не открывает.
    let screen = |on| Change {
        screen: Some(on),
        ..Default::default()
    };
    a.change(screen(true)).await;
    b.change(screen(true)).await;
    assert_eq!(look(&a, &b).await.0, "explorer_not_home");
    a.change(screen(false)).await;
    b.change(screen(false)).await;

    // Только у открывающего: там никто не отвечает.
    a.files_online(true).await;
    assert!(b.node.remote.internet.bound_for_tests().is_empty());
    assert_eq!(look(&a, &b).await.0, "explorer_internet_unreachable");

    b.files_online(true).await;
    assert_eq!(look(&a, &b).await.0, "full");
    assert_eq!(link(&a, &b), "direct");

    // Выключили там: следующий запрос уже не проходит.
    b.files_online(false).await;
    let refused = look(&a, &b).await.0;
    assert!(refused.starts_with("explorer_internet_"), "{refused}");
    // Выключили здесь: прежнее поведение, в интернет не выходим.
    b.files_online(true).await;
    a.files_online(false).await;
    assert_eq!(look(&a, &b).await.0, "explorer_not_home");
    assert!(a.node.remote.internet.bound_for_tests().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn access_rules_are_the_same_as_at_home() {
    let (a, b) = pair().await;
    online(&a, &b).await;
    b.write("secret.txt", b"secret");
    // По умолчанию не открыто ничего.
    assert_eq!(look(&a, &b).await, ("none".to_string(), Vec::new()));

    // Не своему — только папка, которую ему открыли.
    std::fs::create_dir_all(b.files.join("shared")).unwrap();
    let real = std::fs::canonicalize(b.files.join("shared")).unwrap();
    let share = Share {
        id: "s1".into(),
        name: "Общая".into(),
        path: dpp::organizer::io::strip_long_path(&real)
            .to_string_lossy()
            .into_owned(),
        everyone: false,
        devices: vec![a.id()],
        write: false,
    };
    configure(&b, &[], vec![share]);
    let (access, roots) = look(&a, &b).await;
    assert_ne!(access, "full");
    assert_eq!(roots.len(), 1);
    let side = Side::new(&a.node, &b.id()).unwrap();
    let outside = side.list(&a.node, "t0", &[]).await;
    assert_eq!(outside.err().unwrap().code, Some("explorer_denied"));
    let made = side.mkdir(&a.node, &roots[0], &parts("new")).await;
    assert_eq!(made.err().unwrap().code, Some("explorer_read_only"));

    // Своему — всё, кроме закрытого: данные программы не видны.
    configure(&b, &[&a], Vec::new());
    assert_eq!(look(&a, &b).await.0, "full");
    let data = side.list(&a.node, "t0", &parts("program-data")).await;
    assert!(data.is_err());

    // Устройство стало детским, потом отозвано: соединение уже есть, но следующий запрос не проходит.
    let id = a.id();
    b.sql("INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, 900, 'child', '2026-01-01')", &[&id]);
    assert_eq!(look(&a, &b).await.0, "explorer_child");
    b.sql(
        "UPDATE devices SET status='revoked' WHERE device_id=?1",
        &[&id],
    );
    let refused = look(&a, &b).await;
    assert!(refused.0.starts_with("explorer_"), "{refused:?}");
    assert!(refused.1.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_home_network_comes_first() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    online(&a, &b).await;
    address(&a, &b, &b.url);
    assert_eq!(look(&a, &b).await.0, "full");
    assert_eq!(link(&a, &b), "home");

    // Ушли из дома: по прежнему адресу отвечает чужое устройство. Находим своё через интернет, не ждём.
    let stranger = peer("Чужой", &Phonebook::default()).await;
    sync::create_network(&stranger.node, "other").unwrap();
    address(&a, &b, &stranger.url);
    assert_eq!(look(&a, &b).await.0, "full");
    assert_eq!(link(&a, &b), "direct");

    // Вернулись домой: там снова отвечают, но пока помнится путь через интернет — связь не рвётся.
    address(&a, &b, &b.url);
    assert_eq!(look(&a, &b).await.0, "full");

    // Ушли из дома: по прежнему адресу никого.
    let empty = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let nobody = format!("http://{}", empty.local_addr().unwrap());
    drop(empty);
    address(&a, &b, &nobody);
    assert_eq!(look(&a, &b).await.0, "full");
    assert_eq!(link(&a, &b), "direct");
}

#[tokio::test(flavor = "multi_thread")]
async fn copies_go_both_ways_and_survive_a_lost_connection() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    online(&a, &b).await;
    let big = pattern(16 * 1024 * 1024 + 77);
    b.write("big.bin", &big);
    b.write("small/empty", b"");
    b.write("small/note.txt", b"note");

    // Соединение оборвалось, но дозвониться можно: копирование этого не замечает.
    let id = start(&a, place(&b.id(), ""), "big.bin", place("local", "")).await;
    until(&a, &id, "первые куски", |j| j.bytes_done > 0).await;
    a.node.remote.internet.drop_calls_for_tests();
    // Устройство пропало совсем: ждём и продолжаем с того же места.
    a.lose(&b);
    let waiting = until(&a, &id, "ожидание связи", |j| j.waiting).await;
    assert_eq!(waiting.state, "running");
    let before = waiting.bytes_done;
    assert!(before > 0 && before < big.len() as u64, "{before}");
    a.find_again(&b);
    let done = until(&a, &id, "конец", |j| j.state != "running").await;
    assert_eq!(done.state, "done", "{:?}", done.error);
    assert!(!done.waiting);
    assert_eq!(done.link, "direct");
    assert!(std::fs::read(a.files.join("big.bin")).unwrap() == big);

    // Обратно, под другим именем папки, тоже с обрывом.
    a.write("back/big.bin", &big);
    let id = start(&a, place("local", ""), "back", place(&b.id(), "")).await;
    until(&a, &id, "первые куски", |j| j.bytes_done > 0).await;
    a.lose(&b);
    until(&a, &id, "ожидание связи", |j| j.waiting).await;
    a.find_again(&b);
    let done = until(&a, &id, "конец", |j| j.state != "running").await;
    assert_eq!(done.state, "done", "{:?}", done.error);
    assert!(std::fs::read(b.files.join("back/big.bin")).unwrap() == big);

    let id = start(&a, place(&b.id(), ""), "small", place("local", "")).await;
    let done = until(&a, &id, "конец", |j| j.state != "running").await;
    assert_eq!(done.state, "done", "{:?}", done.error);
    assert_eq!(
        std::fs::read(a.files.join("small/note.txt")).unwrap(),
        b"note"
    );
    assert_eq!(std::fs::read(a.files.join("small/empty")).unwrap(), b"");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_does_not_wait_for_a_lost_device_and_the_switch_stops_a_copy() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    online(&a, &b).await;
    b.write("big.bin", &pattern(16 * 1024 * 1024));

    let id = start(&a, place(&b.id(), ""), "big.bin", place("local", "")).await;
    until(&a, &id, "первые куски", |j| j.bytes_done > 0).await;
    a.lose(&b);
    until(&a, &id, "ожидание связи", |j| j.waiting).await;
    let asked = Instant::now();
    assert!(jobs::cancel(&a.node, &id));
    let end = until(&a, &id, "отмена", |j| j.state != "running").await;
    assert_eq!(end.state, "cancelled");
    assert!(
        asked.elapsed() < Duration::from_secs(3),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(part_files(&a), 0);
    assert!(!a.files.join("big.bin").exists());

    // Там выключили файлы через интернет: копирование заканчивается, а не ждёт три минуты.
    a.find_again(&b);
    let id = start(&a, place(&b.id(), ""), "big.bin", place("local", "")).await;
    until(&a, &id, "первые куски", |j| j.bytes_done > 0).await;
    let asked = Instant::now();
    b.files_online(false).await;
    let end = until(&a, &id, "конец", |j| j.state != "running").await;
    assert_ne!(end.state, "done");
    assert!(
        asked.elapsed() < Duration::from_secs(20),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(part_files(&a), 0);
    assert!(!a.files.join("big.bin").exists());
}

/// Вручную: `cargo test --test explorer_internet -- --ignored --nocapture`. Настоящая сеть и общие серверы iroh; узлы
/// временные, файл выдуманный.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "нужен интернет и общие серверы iroh"]
async fn it_works_through_the_real_relays() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    for peer in [&a, &b] {
        peer.node.remote.internet.use_real_net_for_tests();
    }
    online(&a, &b).await;
    let begun = Instant::now();
    while look(&a, &b).await.0 != "full" {
        assert!(begun.elapsed() < Duration::from_secs(60), "нет связи");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    println!("связь: {:?}, {}", begun.elapsed(), link(&a, &b));
    let data = pattern(8 * 1024 * 1024);
    b.write("big.bin", &data);
    let begun = Instant::now();
    let id = start(&a, place(&b.id(), ""), "big.bin", place("local", "")).await;
    let done = until(&a, &id, "конец", |j| j.state != "running").await;
    assert_eq!(done.state, "done", "{:?}", done.error);
    println!("8 МБ: {:?}, {}", begun.elapsed(), done.link);
    assert!(std::fs::read(a.files.join("big.bin")).unwrap() == data);
}
