//! Управление экраном через интернет: настоящие узлы и настоящие соединения iroh на 127.0.0.1 без посредников.
//! Внешние серверы не нужны; экран и ввод — подмена ([`Fake`]).

use dpp::db::{Node, NodeConfig};
use dpp::remote::backend::{Action, Fake};
use dpp::remote::client::{self, Connect};
use dpp::remote::host::{self, Change, FrameRequest};
use dpp::remote::input::InputEvent;
use dpp::remote::internet::{self, TestNet};
use dpp::remote::{frame, store};
use dpp::security::Proof;
use dpp::sync;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;

const PASSWORD: &str = "correct horse 7";
/// Адрес из диапазона для примеров: дома такого устройства нет.
const AWAY: &str = "http://203.0.113.9:4000";

/// Кто где слушает: ключ устройства → узел.
type Phonebook = Arc<Mutex<HashMap<String, Arc<Node>>>>;

struct Peer {
    node: Arc<Node>,
    screen: Arc<Fake>,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn id(&self) -> String {
        self.node.identity().device_id
    }

    async fn internet(&self, on: bool) {
        internet::configure(&self.node, on, None, &Proof::default()).unwrap();
        internet::apply(&self.node).await;
    }

    fn sql(&self, sql: &str, args: &[&str]) {
        let conn = self.node.db.lock().unwrap();
        conn.execute(sql, rusqlite::params_from_iter(args)).unwrap();
    }
}

async fn peer(name: &str, book: &Phonebook) -> Peer {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let node = Node::open(NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: name.into(),
        local_port: 0,
        peer_port: listener.local_addr().unwrap().port(),
        advertise_url: Some(url),
    })
    .unwrap();
    let screen = Arc::new(Fake::new(None));
    node.remote.use_fake_for_tests(screen.clone());
    book.lock()
        .unwrap()
        .insert(node.identity().public_key, node.clone());
    let book = Arc::clone(book);
    node.remote.internet.use_net_for_tests(TestNet {
        bind: "127.0.0.1:0".parse().unwrap(),
        dial: Arc::new(move |key| {
            let node = book.lock().unwrap().get(key).cloned();
            node.map(|n| n.remote.internet.bound_for_tests())
                .unwrap_or_default()
        }),
    });
    tokio::spawn(dpp::server::serve_peer(node.clone(), listener));
    Peer {
        node,
        screen,
        _dir: dir,
    }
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

/// Семья, в которой управляемый уехал из дома: домашнего адреса у него нет. Интернет пока выключен у обоих.
async fn pair() -> (Peer, Peer, Phonebook) {
    let book = Phonebook::default();
    let a = peer("Телефон", &book).await;
    let b = peer("ПК родителей", &book).await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;
    a.sql(
        "UPDATE devices SET address=?2 WHERE device_id=?1",
        &[&b.id(), AWAY],
    );
    allow(&b);
    (a, b, book)
}

fn allow(peer: &Peer) {
    let change = Change {
        enabled: true,
        password: Some(PASSWORD),
    };
    host::configure(&peer.node, change, &Proof::default()).unwrap();
}

async fn connect(a: &Peer, b: &Peer, password: &str) -> Value {
    let request = Connect {
        device_id: b.id(),
        password: Some(password.into()),
        remember: false,
        monitor: 0,
    };
    client::connect(&a.node, request)
        .await
        .unwrap_or_else(|e| json!({ "ok": false, "error": e.code.unwrap_or_default() }))
}

async fn session(a: &Peer, b: &Peer) -> String {
    let reply = connect(a, b, PASSWORD).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["internet"], true, "{reply}");
    reply["view"].as_str().unwrap().to_string()
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("не дождались: {what}");
}

fn reason(b: &Peer) -> Value {
    store::journal(&b.node, 1).unwrap()[0]["reason"].clone()
}

fn key(down: bool) -> Vec<InputEvent> {
    vec![InputEvent::Key {
        code: "ShiftLeft".into(),
        down,
    }]
}

#[tokio::test]
async fn it_is_off_until_both_sides_turn_it_on() {
    let (a, b, _book) = pair().await;
    // Ни одна сторона не включила: в интернет никто не выходит, отказ прежний.
    internet::apply(&b.node).await;
    assert!(b.node.remote.internet.bound_for_tests().is_empty());
    assert_eq!(connect(&a, &b, PASSWORD).await["error"], "remote_not_home");
    assert!(a.node.remote.internet.bound_for_tests().is_empty());

    // Только управляющий: там никто не слушает.
    a.internet(true).await;
    // Звонить ещё некуда — узел не запускается заранее и посреднику не виден.
    assert!(a.node.remote.internet.bound_for_tests().is_empty());
    assert_eq!(
        connect(&a, &b, PASSWORD).await["error"],
        "remote_internet_unreachable"
    );

    // Интернет там включён, а управление компьютером — нет: подключения не принимаются.
    let off = Change {
        enabled: false,
        password: None,
    };
    host::configure(&b.node, off, &Proof::default()).unwrap();
    b.internet(true).await;
    assert!(b.node.remote.internet.bound_for_tests().is_empty());

    // Включено всё: работает.
    allow(&b);
    internet::apply(&b.node).await;
    session(&a, &b).await;
}

#[tokio::test]
async fn a_session_over_the_internet_is_marked_and_ends_with_the_setting() {
    let (a, b, _book) = pair().await;
    a.internet(true).await;
    b.internet(true).await;
    let view = session(&a, &b).await;
    // Человек у экрана видит, что управляют не из дома.
    assert_eq!(
        b.screen.banner().as_deref(),
        Some("Телефон (через интернет)")
    );
    assert_eq!(host::current(&b.node).unwrap()["internet"], true);
    assert_eq!(client::path(&a.node, &view).unwrap(), "direct");

    let packet = client::frame(&a.node, &view, FrameRequest::default())
        .await
        .unwrap();
    assert_eq!(frame::header(&packet).unwrap()["w"], 640);
    client::input(&a.node, &view, key(true)).await.unwrap();
    let pressed = |down: bool| {
        b.screen.actions().contains(&Action::Key {
            scan: 0x2A,
            extended: false,
            down,
        })
    };
    assert!(pressed(true) && !pressed(false));

    // Выключили на управляемом: сеанс закончен, клавиша отпущена, новый не открыть.
    b.internet(false).await;
    assert!(host::current(&b.node).is_none());
    assert!(pressed(false));
    assert_eq!(reason(&b), "internet");
    assert_eq!(
        store::journal(&b.node, 1).unwrap()[0]["internet"],
        json!(true)
    );
    assert!(client::frame(&a.node, &view, FrameRequest::default())
        .await
        .is_err());
    assert_eq!(
        connect(&a, &b, PASSWORD).await["error"],
        "remote_internet_unreachable"
    );

    // Включили снова: можно подключиться. Выключили у управляющего: его окно закрывается.
    b.internet(true).await;
    let view = session(&a, &b).await;
    a.internet(false).await;
    let gone = client::frame(&a.node, &view, FrameRequest::default()).await;
    assert_eq!(gone.unwrap_err().code, Some("remote_ended"));
}

#[tokio::test]
async fn the_password_brake_works_over_the_internet() {
    let (a, b, _book) = pair().await;
    a.internet(true).await;
    b.internet(true).await;
    let wrong = connect(&a, &b, "wrong password").await;
    assert_eq!(wrong["error"], "remote_password_wrong");
    assert_eq!(wrong["retry_after"], 2);
    assert_eq!(connect(&a, &b, PASSWORD).await["error"], "remote_wait");
    assert!(host::current(&b.node).is_none());
}

#[tokio::test]
async fn strangers_and_removed_devices_do_not_get_in() {
    let (a, b, book) = pair().await;
    a.internet(true).await;
    b.internet(true).await;

    // Чужая семья знает ключ и адрес компьютера и даже пароль: соединение закрывается, до пароля дело не доходит.
    let stranger = peer("Чужой", &book).await;
    sync::create_network(&stranger.node, "other").unwrap();
    let network = stranger.node.network_id().unwrap();
    stranger.sql(
        "INSERT INTO devices(device_id, network_id, name, public_key, address, status, joined_at)
         VALUES(?1, ?2, 'ПК', ?3, ?4, 'active', '2026-01-01T00:00:00Z')",
        &[&b.id(), &network, &b.node.identity().public_key, AWAY],
    );
    stranger.internet(true).await;
    let reply = connect(&stranger, &b, PASSWORD).await;
    assert_eq!(reply["error"], "remote_internet_unreachable");
    assert_eq!(store::host(&b.node).unwrap().failures, 0);
    assert!(store::journal(&b.node, 5).unwrap().is_empty());

    // Устройство отключили от семьи посреди сеанса: сеанс обрывается, снова не войти.
    session(&a, &b).await;
    b.sql(
        "UPDATE devices SET status='revoked' WHERE device_id=?1",
        &[&a.id()],
    );
    wait_until("конец сеанса", || {
        host::current(&b.node).is_none()
    })
    .await;
    assert_eq!(reason(&b), "blocked");
    assert_eq!(connect(&a, &b, PASSWORD).await["ok"], false);
    assert!(host::current(&b.node).is_none());
}

#[tokio::test]
async fn the_home_network_is_preferred() {
    let (a, b, _book) = pair().await;
    a.internet(true).await;
    b.internet(true).await;
    let home = b.node.advertise_url();
    a.sql(
        "UPDATE devices SET address=?2 WHERE device_id=?1",
        &[&b.id(), &home],
    );
    let reply = connect(&a, &b, PASSWORD).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["internet"], false);
    assert_eq!(b.screen.banner().as_deref(), Some("Телефон"));
    // Выключение связи через интернет домашний сеанс не трогает.
    b.internet(false).await;
    assert!(host::current(&b.node).is_some());
}

/// Кадр идёт дольше, чем управляемый терпит тишину: сеанс не теряется и клавиши не отпускаются.
#[tokio::test]
async fn a_slow_frame_does_not_end_the_session() {
    let (a, b, _book) = pair().await;
    a.internet(true).await;
    b.internet(true).await;
    let view = session(&a, &b).await;
    client::input(&a.node, &view, key(true)).await.unwrap();
    b.screen
        .capture_delay_ms
        .store(5000, std::sync::atomic::Ordering::SeqCst);
    b.node.remote.set_timeouts_for_tests(2000, 3000);
    client::frame(&a.node, &view, FrameRequest::default())
        .await
        .unwrap();
    assert!(host::current(&b.node).is_some());
    let released = Action::Key {
        scan: 0x2A,
        extended: false,
        down: false,
    };
    assert!(!b.screen.actions().contains(&released));
}

/// Настоящий путь: общие посредники iroh, имена через систему, адрес собеседника не известен. Нужен интернет, поэтому
/// запускается только вручную: `cargo test --test remote_internet -- --ignored`.
#[tokio::test]
#[ignore = "нужен интернет и общие серверы iroh"]
async fn it_works_through_the_real_relays() {
    let (a, b, _book) = pair().await;
    for peer in [&a, &b] {
        peer.node.remote.internet.use_real_net_for_tests();
        peer.internet(true).await;
    }
    let mut relay = Value::Null;
    for _ in 0..80 {
        relay = internet::status(&b.node).unwrap()["connected_relay"].clone();
        if !relay.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(!relay.is_null(), "нет связи с посредником");
    let started = std::time::Instant::now();
    let view = session(&a, &b).await;
    println!("посредник {relay}, подключились за {:?}", started.elapsed());
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let started = std::time::Instant::now();
        let request = FrameRequest {
            full: true,
            ..Default::default()
        };
        client::frame(&a.node, &view, request).await.unwrap();
        println!(
            "кадр за {:?}, путь {}",
            started.elapsed(),
            client::path(&a.node, &view).unwrap()
        );
    }
}
