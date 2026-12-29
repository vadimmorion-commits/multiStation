//! Удалённое управление: два-три настоящих узла на одном компьютере, экран и ввод — подмена ([`Fake`]).
//! Настоящий экран не снимается, настоящий ввод не подаётся.

use dpp::db::{Node, NodeConfig};
use dpp::remote::backend::{Action, Button, Fake};
use dpp::remote::client::{self, Connect};
use dpp::remote::host::{self, Change, FrameRequest};
use dpp::remote::input::InputEvent;
use dpp::remote::phone::{FakePhone, Phone};
use dpp::remote::{frame, store, wire};
use dpp::security::Proof;
use dpp::{sync, AppError};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

const PASSWORD: &str = "correct horse 7";

struct Peer {
    node: Arc<Node>,
    url: String,
    screen: Arc<Fake>,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn id(&self) -> String {
        self.node.identity().device_id
    }
}

async fn peer(name: &str) -> Peer {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let node = Node::open(NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: name.into(),
        local_port: 0,
        peer_port: listener.local_addr().unwrap().port(),
        advertise_url: Some(url.clone()),
    })
    .unwrap();
    let screen = Arc::new(Fake::new(None));
    node.remote.use_fake_for_tests(screen.clone());
    tokio::spawn(dpp::server::serve_peer(node.clone(), listener));
    Peer {
        node,
        url,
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
        owner
            .node
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET status='active' WHERE device_id=?1",
                [member.id()],
            )
            .unwrap();
        sync::join_network(member.node.clone(), &code)
            .await
            .unwrap();
    }
}

/// Семья из управляющего и управляемого; управление на втором включено.
async fn pair() -> (Peer, Peer) {
    let a = peer("Ноутбук").await;
    let b = peer("Домашний ПК").await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;
    enable(&b, PASSWORD);
    (a, b)
}

fn enable(host_peer: &Peer, password: &str) {
    host::configure(
        &host_peer.node,
        Change {
            enabled: true,
            password: Some(password),
        },
        &Proof::default(),
    )
    .unwrap();
}

async fn connect_with(a: &Peer, b: &Peer, password: Option<&str>, remember: bool) -> Value {
    client::connect(
        &a.node,
        Connect {
            device_id: b.id(),
            password: password.map(str::to_string),
            remember,
            monitor: 0,
        },
    )
    .await
    .unwrap_or_else(|e| json!({ "ok": false, "error": e.code.unwrap_or_default(), "status": e.status.as_u16() }))
}

async fn connect(a: &Peer, b: &Peer) -> String {
    let reply = connect_with(a, b, Some(PASSWORD), false).await;
    assert_eq!(reply["ok"], true, "{reply}");
    reply["view"].as_str().unwrap().to_string()
}

async fn next_frame(a: &Peer, view: &str) -> Result<Value, AppError> {
    let packet = client::frame(&a.node, view, FrameRequest::default()).await?;
    Ok(frame::header(&packet).unwrap())
}

fn key(code: &str, down: bool) -> InputEvent {
    InputEvent::Key {
        code: code.into(),
        down,
    }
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

fn journal(b: &Peer) -> Vec<Value> {
    store::journal(&b.node, 50).unwrap()
}

fn shift_released(b: &Peer) -> bool {
    b.screen.actions().contains(&Action::Key {
        scan: 0x2A,
        extended: false,
        down: false,
    })
}

#[tokio::test]
async fn session_shows_the_screen_takes_input_and_releases_keys_on_close() {
    let (a, b) = pair().await;
    let view = connect(&a, &b).await;
    assert_eq!(b.screen.banner().as_deref(), Some("Ноутбук"));
    assert_eq!(host::current(&b.node).unwrap()["device_name"], "Ноутбук");

    // Первый кадр целиком, без изменений — пустой, после изменения — только изменившаяся плитка.
    let first = next_frame(&a, &view).await.unwrap();
    assert_eq!(first["full"], true);
    assert_eq!(first["w"], 640);
    assert_eq!(first["tiles"].as_array().unwrap().len(), 1);
    let same = next_frame(&a, &view).await.unwrap();
    assert_eq!(same["full"], false);
    assert!(same["tiles"].as_array().unwrap().is_empty());
    b.screen.change_screen();
    let changed = next_frame(&a, &view).await.unwrap();
    assert_eq!(changed["tiles"][0][2], 128, "{changed}");

    // Второй монитор: координаты мыши считаются от него.
    let packet = client::frame(
        &a.node,
        &view,
        FrameRequest {
            eco: false,
            full: false,
            monitor: 1,
        },
    )
    .await
    .unwrap();
    let header = frame::header(&packet).unwrap();
    assert_eq!(
        (header["monitor"].as_u64(), header["w"].as_u64()),
        (Some(1), Some(320))
    );
    client::input(
        &a.node,
        &view,
        vec![
            InputEvent::Move { x: 0.0, y: 0.0 },
            key("ShiftLeft", true),
            InputEvent::Button {
                b: Button::Left,
                down: true,
                x: 1.0,
                y: 1.0,
            },
        ],
    )
    .await
    .unwrap();
    let actions = b.screen.actions();
    assert_eq!(actions[0], Action::Move { x: 640, y: 0 });
    assert!(actions.contains(&Action::Move { x: 959, y: 199 }));
    assert!(!shift_released(&b));

    client::close(&a.node, &view).await;
    wait_until("конец сеанса", || {
        host::current(&b.node).is_none()
    })
    .await;
    assert!(shift_released(&b));
    assert!(b.screen.actions().contains(&Action::Button {
        button: Button::Left,
        down: false
    }));
    assert!(b.screen.banner().is_none());
    let log = journal(&b);
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["reason"], "controller");
    assert_eq!(log[0]["device_name"], "Ноутбук");
    assert!(log[0]["seconds"].as_i64().is_some());
    let notes: i64 = b
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE kind='security'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(notes, 2, "уведомления в начале и в конце");
    // Закрытое окно ничего больше не получает.
    assert_eq!(
        next_frame(&a, &view).await.unwrap_err().code,
        Some("remote_ended")
    );
}

#[tokio::test]
async fn off_by_default_strangers_blocked_and_children_are_refused_with_the_right_password() {
    let a = peer("a").await;
    let b = peer("b").await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;

    // Выключено по умолчанию.
    let config = store::host(&b.node).unwrap();
    assert!(!config.enabled && config.password_hash.is_none());
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_off", "{reply}");

    enable(&b, PASSWORD);
    // Чужой узел (не из семьи) со своей подписью.
    let stranger = peer("stranger").await;
    let hello = json!({ "v": 1, "to": b.id(), "eph": wire::ephemeral().unwrap().public });
    let response = sync::signed_post_json(
        &stranger.node,
        &format!("{}/api/peer/remote/hello", b.url),
        hello.clone(),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 401);
    // Без подписи.
    let response = reqwest::Client::new()
        .post(format!("{}/api/peer/remote/hello", b.url))
        .json(&hello)
        .send()
        .await
        .unwrap();
    assert!(!response.status().is_success());

    // Детское устройство семьи.
    let conn_exec = |sql: &str| {
        b.node.db.lock().unwrap().execute(sql, [a.id()]).unwrap();
    };
    conn_exec(
        "INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, 900, 'child', '2026-01-01')",
    );
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_child", "{reply}");
    conn_exec("DELETE FROM device_role_history WHERE device_id=?1");

    // Чёрный список.
    dpp::knocks::blacklist(&b.node, &a.id(), "owner").unwrap();
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_blocked", "{reply}");
    assert!(dpp::knocks::unblacklist(&b.node, &a.id()).unwrap());

    // Отключённое от семьи.
    conn_exec("UPDATE devices SET status='revoked' WHERE device_id=?1");
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_refused", "{reply}");
    assert_ne!(reply["status"], 403, "своему окну 403 не передаётся");
    conn_exec("UPDATE devices SET status='active' WHERE device_id=?1");

    assert!(journal(&b).is_empty() && b.screen.banner().is_none());
    assert_eq!(b.screen.captures(), 0);
    connect(&a, &b).await;
}

#[tokio::test]
async fn only_the_home_network_is_accepted() {
    use axum::extract::ConnectInfo;
    use tower::ServiceExt;
    let (a, b) = pair().await;
    let hello = json!({ "v": 1, "to": b.id(), "eph": wire::ephemeral().unwrap().public });
    let ask = |node: Arc<Node>, source: Option<&'static str>| {
        let body = hello.to_string();
        async move {
            let mut request = axum::http::Request::post("/api/peer/remote/hello")
                .body(axum::body::Body::from(body))
                .unwrap();
            if let Some(source) = source {
                request
                    .extensions_mut()
                    .insert(ConnectInfo(source.parse::<std::net::SocketAddr>().unwrap()));
            }
            let response = dpp::api::peer_router(node).oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let bytes = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            let code = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|v| v["code"].as_str().map(str::to_string))
                .unwrap_or_default();
            (status, code)
        }
    };
    // CGNAT — «своя» сеть для peer-порта, но не для управления; без адреса соединения — тоже нет.
    for source in [Some("100.64.0.9:50000"), None] {
        assert_eq!(
            ask(b.node.clone(), source).await,
            (403, "remote_not_home".to_string()),
            "{source:?}"
        );
    }
    // Из домашней сети без подписи — отказ уже по подписи.
    assert_eq!(ask(b.node.clone(), Some("192.168.1.20:50000")).await.0, 401);
    // Настоящий узел (без подмены) loopback не принимает: так приходят посредник и Tor.
    let dir = tempfile::tempdir().unwrap();
    let real = Node::open(NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: "real".into(),
        local_port: 0,
        peer_port: 4000,
        advertise_url: None,
    })
    .unwrap();
    assert!(!real.remote.backend().supported(), "тест не трогает экран");
    assert_eq!(
        ask(real, Some("127.0.0.1:50000")).await,
        (403, "remote_not_home".to_string())
    );
    // Управляющий не отправляет пароль на адрес из интернета.
    a.node
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE devices SET address='http://203.0.113.5:4000' WHERE device_id=?1",
            [b.id()],
        )
        .unwrap();
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_not_home", "{reply}");
    // Имя вместо адреса не разрешается и не пробуется.
    for address in ["http://home-pc.local:4000", "http://localhost:4000"] {
        a.node
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET address=?2 WHERE device_id=?1",
                [b.id(), address.to_string()],
            )
            .unwrap();
        let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
        assert_eq!(reply["error"], "remote_needs_ip", "{address}: {reply}");
    }
}

#[tokio::test]
async fn guessing_the_password_is_slowed_down_and_locked() {
    let (a, b) = pair().await;
    let reply = connect_with(&a, &b, Some("wrong password"), false).await;
    assert_eq!(reply["error"], "remote_password_wrong", "{reply}");
    assert_eq!(reply["retry_after"], 2);
    // Сразу же даже верный пароль не проверяется. Окно после первой ошибки — всего 2 секунды, а проверка
    // пароля (Argon2) в отладочной сборке под нагрузкой может занять больше — поэтому окно нарочно делаем
    // длиннее: проверяется запрет, а не гонка с таймером. Окно — не больше 16 секунд, иначе ответ
    // уже «закрыто на 15 минут» (remote_locked), а не «подождите».
    store::set_attempts(&b.node, 1, dpp::crypto::now_unix() + 10).unwrap();
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_wait", "{reply}");
    // Четыре ошибки уже были, пятая закрывает вход на 15 минут.
    store::set_attempts(&b.node, 4, 0).unwrap();
    let reply = connect_with(&a, &b, Some("wrong password"), false).await;
    assert_eq!(reply["error"], "remote_locked", "{reply}");
    assert_eq!(reply["retry_after"], 900);
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_locked", "{reply}");
    assert!(reply["retry_after"].as_i64().unwrap() > 800);
    assert!(journal(&b).is_empty() && b.screen.banner().is_none());
    // Записи в журнале программы и уведомления — без паролей.
    let log = dpp::applog::list(&b.node, 50, false, None, Some("security"))
        .unwrap()
        .to_string();
    assert!(log.contains("Неверный пароль управления экраном"));
    assert!(!log.contains("wrong password") && !log.contains(PASSWORD));
    // Новый пароль доступа начинает счёт заново.
    enable(&b, "another password");
    let reply = connect_with(&a, &b, Some("another password"), false).await;
    assert_eq!(reply["ok"], true, "{reply}");
}

#[tokio::test]
async fn password_change_disable_revoke_and_banner_end_a_running_session() {
    let (a, b) = pair().await;
    type Stop = fn(&Peer, &Peer);
    let cases: [(&str, Stop); 5] = [
        ("password", |_, b| enable(b, "a new password")),
        ("disabled", |_, b| {
            host::configure(
                &b.node,
                Change {
                    enabled: false,
                    password: None,
                },
                &Proof::default(),
            )
            .unwrap()
        }),
        ("local", |_, b| b.screen.click_disconnect()),
        // Плашку больше не показать (сменились мониторы): без неё сеанс не идёт.
        ("banner", |_, b| b.screen.lose_banner()),
        // Отключение устройства замечается само, даже если управляющий молчит.
        ("blocked", |a, b| {
            b.node
                .db
                .lock()
                .unwrap()
                .execute(
                    "UPDATE devices SET status='revoked' WHERE device_id=?1",
                    [a.id()],
                )
                .unwrap();
        }),
    ];
    let mut password = PASSWORD.to_string();
    for (index, (reason, stop)) in cases.into_iter().enumerate() {
        enable(&b, &password);
        let reply = connect_with(&a, &b, Some(&password), false).await;
        assert_eq!(reply["ok"], true, "{reason}: {reply}");
        let view = reply["view"].as_str().unwrap().to_string();
        client::input(&a.node, &view, vec![key("ShiftLeft", true)])
            .await
            .unwrap();
        let before = b.screen.actions().len();
        stop(&a, &b);
        wait_until(reason, || host::current(&b.node).is_none()).await;
        assert!(
            b.screen.actions()[before..].contains(&Action::Key {
                scan: 0x2A,
                extended: false,
                down: false
            }),
            "{reason}: клавиша отпущена"
        );
        assert!(b.screen.banner().is_none(), "{reason}");
        assert_eq!(journal(&b)[0]["reason"], reason);
        assert_eq!(journal(&b).len(), index + 1);
        let after = b.screen.actions().len();
        assert!(client::input(&a.node, &view, vec![key("KeyA", true)])
            .await
            .is_err());
        assert_eq!(
            b.screen.actions().len(),
            after,
            "{reason}: ввода больше нет"
        );
        if reason == "password" {
            password = "a new password".into();
        }
    }
}

#[tokio::test]
async fn lost_connection_releases_keys_then_ends_the_session() {
    let (a, b) = pair().await;
    b.node.remote.set_timeouts_for_tests(400, 2_000);
    let view = connect(&a, &b).await;
    client::input(&a.node, &view, vec![key("ShiftLeft", true)])
        .await
        .unwrap();
    wait_until("клавиша отпущена", || shift_released(&b)).await;
    assert!(host::current(&b.node).is_some(), "сеанс ещё идёт");
    wait_until("конец сеанса", || {
        host::current(&b.node).is_none()
    })
    .await;
    assert_eq!(journal(&b)[0]["reason"], "lost");
}

#[tokio::test]
async fn one_session_at_a_time_and_no_session_without_the_banner() {
    let (a, b) = pair().await;
    let c = peer("third").await;
    join(&a, &c).await;
    // `c` узнаёт об управляемом из списка семьи, `b` — о `c` синхронизацией с главным устройством.
    let network = b.node.network_id().unwrap();
    let synced = sync::sync_peer(&b.node, &network, &a.id(), &a.url).await;
    assert!(synced.success, "{:?}", synced.error);
    let synced = sync::sync_peer(&c.node, &network, &a.id(), &a.url).await;
    assert!(synced.success, "{:?}", synced.error);

    b.screen
        .fail_banner
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_banner", "{reply}");
    assert!(host::current(&b.node).is_none() && journal(&b).is_empty());
    b.screen
        .fail_banner
        .store(false, std::sync::atomic::Ordering::SeqCst);

    let view = connect(&a, &b).await;
    let reply = connect_with(&c, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_busy", "{reply}");
    assert_eq!(b.screen.banner().as_deref(), Some("Ноутбук"));
    // То же устройство переподключается: прежнее окно закрывается.
    let again = connect(&a, &b).await;
    assert_eq!(
        next_frame(&a, &view).await.unwrap_err().code,
        Some("remote_ended")
    );
    next_frame(&a, &again).await.unwrap();
    assert_eq!(journal(&b)[1]["reason"], "replaced");
}

/// Свой разбор протокола: подслушанное не читается, повтор не проходит, чужое устройство чужим сеансом не управляет.
#[tokio::test]
async fn messages_are_encrypted_and_cannot_be_replayed() {
    let (a, b) = pair().await;
    // Присоединение третьего узла дольше трёх секунд: клавиша не должна отпуститься по тишине посреди проверки.
    b.node.remote.set_timeouts_for_tests(120_000, 240_000);
    let network = a.node.network_id().unwrap();
    let mine = wire::ephemeral().unwrap();
    let public = mine.public.clone();
    let post = |url: String, body: Value| {
        let node = a.node.clone();
        async move {
            let response = sync::signed_post_json(&node, &url, body).await.unwrap();
            let status = response.status().as_u16();
            (status, response.bytes().await.unwrap().to_vec())
        }
    };
    let (status, hello) = post(
        format!("{}/api/peer/remote/hello", b.url),
        json!({ "v": 1, "to": b.id(), "eph": public }),
    )
    .await;
    assert_eq!(status, 200);
    let hello: Value = serde_json::from_slice(&hello).unwrap();
    let sid = hello["sid"].as_str().unwrap();
    let theirs = hello["eph"].as_str().unwrap();
    let transcript = wire::transcript(&network, &a.id(), &b.id(), sid, &public, theirs);
    let keys = wire::derive(mine, theirs, sid, &transcript).unwrap();
    let encode = |bytes: Vec<u8>| dpp::crypto::b64_encode(&bytes);
    let open = serde_json::to_vec(&json!({ "password": PASSWORD, "monitor": 0 })).unwrap();
    let sealed = encode(keys.seal_to_host(wire::OPEN, 1, open).unwrap());
    let body = json!({ "sid": sid, "box": sealed });
    assert!(!body.to_string().contains(PASSWORD));
    let url = format!("{}/api/peer/remote/open", b.url);
    assert_eq!(post(url.clone(), body.clone()).await.0, 200);
    assert!(host::current(&b.node).is_some());
    // Тот же пароль второй раз по той же паре ключей не принимается.
    assert_eq!(post(url, body).await.0, 409);

    let events = json!({ "events": [{ "t": "key", "code": "KeyA", "down": true }] });
    let sealed = encode(
        keys.seal_to_host(wire::INPUT, 1, events.to_string().into_bytes())
            .unwrap(),
    );
    let input = json!({ "seq": 1, "box": sealed });
    let url = format!("{}/api/peer/remote/s/{sid}/input", b.url);
    assert_eq!(post(url.clone(), input.clone()).await.0, 200);
    let pressed = b.screen.actions().len();
    let (status, answer) = post(url.clone(), input.clone()).await;
    assert_eq!(status, 409, "{}", String::from_utf8_lossy(&answer));
    // Тот же шифротекст под следующим номером не расшифровывается.
    assert_eq!(
        post(url.clone(), json!({ "seq": 2, "box": input["box"] }))
            .await
            .0,
        400
    );
    // Пропавшая посылка (номер перескочил) могла нести отпускание клавиши: зажатое отпускается до новых событий.
    let gap = json!({ "events": [{ "t": "key", "code": "KeyB", "down": true }] });
    let sealed = encode(
        keys.seal_to_host(wire::INPUT, 3, gap.to_string().into_bytes())
            .unwrap(),
    );
    assert_eq!(
        post(url.clone(), json!({ "seq": 3, "box": sealed }))
            .await
            .0,
        200
    );
    let key_action = |scan, down| Action::Key {
        scan,
        extended: false,
        down,
    };
    assert_eq!(
        b.screen.actions()[pressed..],
        [key_action(0x1E, false), key_action(0x30, true)]
    );
    let pressed = b.screen.actions().len();
    // Другое устройство семьи не может писать в чужой сеанс.
    let c = peer("third").await;
    join(&a, &c).await;
    let synced = sync::sync_peer(&c.node, &network, &a.id(), &a.url).await;
    assert!(synced.success, "{:?}", synced.error);
    let synced = sync::sync_peer(&b.node, &network, &a.id(), &a.url).await;
    assert!(synced.success, "{:?}", synced.error);
    let next = encode(
        keys.seal_to_host(wire::INPUT, 4, events.to_string().into_bytes())
            .unwrap(),
    );
    let response = sync::signed_post_json(&c.node, &url, json!({ "seq": 4, "box": next }))
        .await
        .unwrap();
    assert_eq!(response.status(), 410);
    assert_eq!(b.screen.actions().len(), pressed);
}

#[tokio::test]
async fn saved_password_stays_in_remote_db_and_out_of_backups_and_bundle() {
    let (a, b) = pair().await;
    let reply = connect_with(&a, &b, None, false).await;
    assert_eq!(reply["error"], "remote_password_needed", "{reply}");
    let reply = connect_with(&a, &b, Some(PASSWORD), true).await;
    assert_eq!(reply["ok"], true, "{reply}");
    // DPAPI есть только на Windows; на других системах пароль просто не запоминается.
    assert_eq!(reply["remembered"], cfg!(windows));
    client::close(&a.node, reply["view"].as_str().unwrap()).await;

    let contains =
        |bytes: &[u8], what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
    let remote_db = std::fs::read(a.node.data_dir.join(store::FILE)).unwrap();
    assert!(
        !contains(&remote_db, PASSWORD),
        "только в зашифрованном виде"
    );
    let hashed = std::fs::read(b.node.data_dir.join(store::FILE)).unwrap();
    assert!(
        !contains(&hashed, PASSWORD),
        "управляемый хранит только хеш"
    );
    let hash = store::host(&b.node).unwrap().password_hash.unwrap();

    for node in [&a.node, &b.node] {
        let backup = dpp::backup::create_backup(node, "t", None).unwrap();
        let file = node
            .data_dir
            .join("backups")
            .join(backup["file_name"].as_str().unwrap());
        let bytes = std::fs::read(&file).unwrap();
        assert!(!contains(&bytes, PASSWORD) && !contains(&bytes, &hash));
        let copy = rusqlite::Connection::open(&file).unwrap();
        let tables: i64 = copy
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'remote\\_%' ESCAPE '\\'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
        let bundle = dpp::extras::bundle_export(axum::extract::State(node.clone()))
            .await
            .unwrap()
            .0
            .to_string();
        assert!(!bundle.contains(PASSWORD) && !bundle.contains(&hash));
        assert!(!bundle.contains("remote"), "{bundle}");
    }

    #[cfg(windows)]
    {
        assert_eq!(store::saved_devices(&a.node).unwrap(), vec![b.id()]);
        let reply = connect_with(&a, &b, None, false).await;
        assert_eq!(reply["ok"], true, "{reply}");
        client::close(&a.node, reply["view"].as_str().unwrap()).await;
        // Пароль сменили: сохранённый больше не подходит и забывается.
        enable(&b, "changed password");
        let reply = connect_with(&a, &b, None, false).await;
        assert_eq!(reply["error"], "remote_password_wrong", "{reply}");
        assert!(store::saved_devices(&a.node).unwrap().is_empty());
    }
}

#[tokio::test]
async fn settings_need_a_separate_long_password_and_an_adult() {
    let b = peer("b").await;
    let set = |enabled: bool, password: Option<&str>| {
        host::configure(&b.node, Change { enabled, password }, &Proof::default())
            .map_err(|e| e.code.unwrap_or_default())
    };
    assert_eq!(set(true, None), Err("remote_password_needed"));
    assert_eq!(set(true, Some("short")), Err("remote_password_short"));
    dpp::vault::set_password(&b.node, "parent secret", None).unwrap();
    assert_eq!(
        set(true, Some("parent secret")),
        Err("remote_password_reused")
    );
    set(true, Some(PASSWORD)).unwrap();
    assert!(store::enabled(&b.node));
    // Выключить и снова включить с прежним паролем.
    set(false, None).unwrap();
    assert!(!store::enabled(&b.node));
    set(true, None).unwrap();

    for (method, path) in [
        ("PUT", "/api/remote/settings"),
        ("PUT", "/api/remote/internet"),
        ("GET", "/api/remote/view/abc/path"),
        ("POST", "/api/remote/connect"),
        ("POST", "/api/remote/view/abc/frame"),
        ("POST", "/api/remote/view/abc/input"),
        ("DELETE", "/api/remote/saved/abc"),
    ] {
        assert_eq!(
            dpp::child_mode::gate_for(method, path),
            Some(dpp::child_mode::Gate::Adult),
            "{path}"
        );
    }
}

/// Управляющий пропал, пока управляемый открывал сеанс: обработчик запроса отброшен, но сторож всё равно есть.
#[tokio::test]
async fn an_abandoned_open_request_does_not_leave_an_unwatched_session() {
    use std::sync::atomic::Ordering;
    let (a, b) = pair().await;
    b.node.remote.set_timeouts_for_tests(300, 1_500);
    b.screen.banner_delay_ms.store(1_000, Ordering::SeqCst);
    let (node, device_id) = (a.node.clone(), b.id());
    let request = tokio::spawn(async move {
        let _ = client::connect(
            &node,
            Connect {
                device_id,
                password: Some(PASSWORD.to_string()),
                remember: false,
                monitor: 0,
            },
        )
        .await;
    });
    wait_until("плашка создаётся", || {
        b.screen.banner_calls.load(Ordering::SeqCst) == 1
    })
    .await;
    request.abort();
    let _ = request.await;
    wait_until("сеанс начался", || !journal(&b).is_empty()).await;
    wait_until("сторож закончил сеанс", || {
        host::current(&b.node).is_none()
    })
    .await;
    assert_eq!(journal(&b)[0]["reason"], "lost");
    assert!(b.screen.banner().is_none());
}

/// Показывать свой экран и управлять чужим — разные умения: управлять можно и без своего экрана,
/// а узел без экрана не принимает подключения.
#[tokio::test]
async fn showing_a_screen_and_controlling_another_are_separate() {
    use std::sync::atomic::Ordering;
    let (a, b) = pair().await;
    assert!(a.node.remote.can_host() && a.node.remote.can_control());
    assert!(a.node.remote.can_remember() == cfg!(windows));

    // Управляющий узел не умеет показывать свой экран, но подключиться к другому может.
    a.screen.supports_host.store(false, Ordering::SeqCst);
    assert!(!a.node.remote.can_host() && a.node.remote.can_control());
    let view = connect(&a, &b).await;
    client::close(&a.node, &view).await;
    wait_until("сеанс закончен", || {
        host::current(&b.node).is_none()
    })
    .await;

    // А там, где управлять нельзя (не Windows и не Android), отказ на узле.
    a.node.remote.set_control_for_tests(false);
    let set = |enabled: bool, password: Option<&str>| {
        host::configure(&a.node, Change { enabled, password }, &Proof::default())
            .map_err(|e| e.code.unwrap_or_default())
    };
    assert_eq!(set(true, Some(PASSWORD)), Err("remote_unsupported"));
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_unsupported_here", "{reply}");
    assert!(host::current(&b.node).is_none());
    a.node.remote.set_control_for_tests(true);

    // Управляемый без своего экрана отказывает и в настройке, и на hello.
    b.screen.supports_host.store(false, Ordering::SeqCst);
    assert!(!b.node.remote.can_host());
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_unsupported", "{reply}");
    assert!(host::current(&b.node).is_none());
}

/// Управляемый — «телефон»: подмена только того, что делает Android, всё остальное настоящее.
async fn phone_pair() -> (Peer, Peer, Arc<FakePhone>) {
    let (a, b) = pair().await;
    let device = Arc::new(FakePhone::new(None, None));
    b.node
        .remote
        .use_fake_for_tests(Arc::new(Phone::new(Arc::clone(&device))));
    (a, b, device)
}

fn click(x: f64, y: f64) -> Vec<InputEvent> {
    [true, false]
        .map(|down| InputEvent::Button {
            b: Button::Left,
            down,
            x,
            y,
        })
        .to_vec()
}

async fn ended(b: &Peer) {
    wait_until("конец запроса", || {
        host::current(&b.node).is_none()
    })
    .await;
}

#[tokio::test]
async fn a_phone_shows_nothing_and_takes_nothing_until_confirmed_on_it() {
    let (a, b, device) = phone_pair().await;
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        (&reply["phone"], &reply["confirm"]),
        (&json!(true), &json!(true))
    );
    let view = reply["view"].as_str().unwrap().to_string();
    assert_eq!(device.controller().as_deref(), Some("Ноутбук"));
    assert_eq!(host::current(&b.node).unwrap()["waiting"], true);

    let header = next_frame(&a, &view).await.unwrap();
    assert_eq!(header["waiting"], true, "{header}");
    assert!(header["tiles"].as_array().unwrap().is_empty());
    client::input(&a.node, &view, click(0.5, 0.5))
        .await
        .unwrap();
    assert!(device.commands().is_empty());
    assert_eq!(device.grabs.load(std::sync::atomic::Ordering::SeqCst), 0);

    device.allow();
    let header = next_frame(&a, &view).await.unwrap();
    assert_eq!(
        (header["waiting"].as_bool(), header["w"].as_u64()),
        (None, Some(360)),
        "{header}"
    );
    assert_eq!(header["tiles"].as_array().unwrap().len(), 1);
    client::input(&a.node, &view, click(0.0, 1.0))
        .await
        .unwrap();
    client::input(
        &a.node,
        &view,
        vec![InputEvent::Text {
            text: "Привет".into(),
        }],
    )
    .await
    .unwrap();
    assert_eq!(
        device.commands(),
        vec![
            json!({ "c": "stroke", "points": [[0, 799]], "ms": 60 }),
            json!({ "c": "text", "text": "Привет" }),
        ]
    );
    wait_until("начало объявлено", || {
        host::current(&b.node).is_some_and(|s| s["waiting"] == false)
    })
    .await;
    // Повернули экран: кадр приходит с новыми сторонами.
    device.rotate();
    let turned = next_frame(&a, &view).await.unwrap();
    assert_eq!(
        (turned["w"].as_u64(), turned["full"].as_bool()),
        (Some(800), Some(true))
    );

    // Кнопка зажата, и тут на телефоне нажали «Отключить»: начатое перетаскивание не выполняется.
    let held = vec![
        click(0.5, 0.5).remove(0),
        InputEvent::Move { x: 0.9, y: 0.9 },
    ];
    client::input(&a.node, &view, held).await.unwrap();
    device.disconnect();
    ended(&b).await;
    assert_eq!(device.commands().len(), 2);
    assert!(device.controller().is_none(), "захват прекращён");
    assert_eq!(journal(&b)[0]["reason"], "local");
    assert_eq!(
        next_frame(&a, &view).await.unwrap_err().code,
        Some("remote_ended")
    );

    // Система сама прекратила захват.
    let view = connect(&a, &b).await;
    device.allow();
    next_frame(&a, &view).await.unwrap();
    device.lose();
    ended(&b).await;
    assert_eq!(journal(&b)[0]["reason"], "capture");
    // Каждый новый сеанс спрашивает заново.
    assert_eq!(device.asked.load(std::sync::atomic::Ordering::SeqCst), 2);
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["confirm"], true, "{reply}");
    // Неверный пароль телефон даже не спрашивает.
    let reply = connect_with(&a, &b, Some("wrong password"), false).await;
    assert_eq!(reply["error"], "remote_password_wrong", "{reply}");
    assert_eq!(device.asked.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[tokio::test]
async fn two_refusals_in_a_row_pause_new_requests() {
    let (a, b, device) = phone_pair().await;
    // Пауза с запасом: проверка пароля в отладочной сборке сама занимает секунды.
    b.node.remote.set_confirm_for_tests(60_000, 20_000);
    let asked = || device.asked.load(std::sync::atomic::Ordering::SeqCst);
    for _ in 0..2 {
        let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
        assert_eq!(reply["ok"], true, "{reply}");
        let view = reply["view"].as_str().unwrap().to_string();
        device.decline();
        ended(&b).await;
        assert_eq!(
            next_frame(&a, &view).await.unwrap_err().code,
            Some("remote_declined")
        );
        assert_eq!(journal(&b)[0]["reason"], "declined");
    }
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_declined_wait", "{reply}");
    let left = reply["retry_after"].as_u64().unwrap();
    assert!((1..=20).contains(&left), "{reply}");
    assert_eq!(asked(), 2, "на телефоне вопрос не появился");

    // После паузы спросить можно; согласие обнуляет счёт, один отказ паузы не даёт.
    tokio::time::sleep(Duration::from_secs(left) + Duration::from_millis(200)).await;
    let view = connect(&a, &b).await;
    device.allow();
    next_frame(&a, &view).await.unwrap();
    client::close(&a.node, &view).await;
    ended(&b).await;
    connect(&a, &b).await;
    device.decline();
    ended(&b).await;
    connect(&a, &b).await;
    assert_eq!(asked(), 5);
}

#[tokio::test]
async fn silence_and_abandoned_requests_count_as_refusals_and_the_input_service_is_required() {
    let (a, b, device) = phone_pair().await;
    device.set_missing(Some("remote_input_off"));
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_input_off", "{reply}");
    assert!(device.controller().is_none() && journal(&b).is_empty());
    device.set_missing(None);

    // Молчание на телефоне.
    b.node.remote.set_confirm_for_tests(400, 60_000);
    let view = connect(&a, &b).await;
    ended(&b).await;
    assert_eq!(journal(&b)[0]["reason"], "unanswered");
    assert_eq!(journal(&b)[0]["seconds"], 0);
    assert_eq!(
        next_frame(&a, &view).await.unwrap_err().code,
        Some("remote_declined")
    );
    // Управляющий не дождался и закрыл окно: вопрос убирается.
    b.node.remote.set_confirm_for_tests(60_000, 60_000);
    let view = connect(&a, &b).await;
    client::close(&a.node, &view).await;
    ended(&b).await;
    assert!(device.controller().is_none());
    assert_eq!(journal(&b)[0]["reason"], "unanswered");
    let reply = connect_with(&a, &b, Some(PASSWORD), false).await;
    assert_eq!(reply["error"], "remote_declined_wait", "{reply}");
    assert!(reply["retry_after"].as_i64().unwrap() > 55);
}

/// Забытое окно не держит телефон включённым: без действий сеанс заканчивается, хотя кадры идут. Компьютера это
/// не касается.
#[tokio::test]
async fn a_phone_left_without_input_is_let_go_and_the_controller_is_told_why() {
    let (a, b, device) = phone_pair().await;
    b.node.remote.set_idle_input_for_tests(1_500);
    let view = connect(&a, &b).await;
    device.allow();
    next_frame(&a, &view).await.unwrap();
    // Действия продлевают сеанс дольше самого срока.
    for _ in 0..5 {
        client::input(&a.node, &view, click(0.5, 0.5))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(host::current(&b.node).is_some());
    // Дальше только смотрят (и окно само шлёт «отпустить всё»).
    let code = loop {
        let _ = client::input(&a.node, &view, vec![InputEvent::Release]).await;
        match next_frame(&a, &view).await {
            Ok(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            Err(e) => break e.code,
        }
    };
    assert_eq!(code, Some("remote_idle"));
    ended(&b).await;
    assert_eq!(journal(&b)[0]["reason"], "idle");
    assert!(device.controller().is_none(), "захват прекращён");

    // Тот же срок на компьютере ничего не заканчивает.
    let (a, b) = pair().await;
    b.node.remote.set_idle_input_for_tests(100);
    let view = connect(&a, &b).await;
    next_frame(&a, &view).await.unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    next_frame(&a, &view).await.unwrap();
    assert!(host::current(&b.node).is_some());
}
