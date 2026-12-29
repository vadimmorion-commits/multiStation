//! Демонстрация экрана: настоящие узлы на одном компьютере, экран — подмена ([`Fake`]). Настоящий экран не
//! снимается.

use dpp::db::{Node, NodeConfig};
use dpp::remote::backend::Fake;
use dpp::remote::{frame, wire};
use dpp::screen_share::sharer::{self, FrameRequest};
use dpp::screen_share::viewer;
use dpp::sync;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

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

    fn sql(&self, sql: &str, device: &str) {
        self.node.db.lock().unwrap().execute(sql, [device]).unwrap();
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
        owner.sql(
            "UPDATE devices SET status='active' WHERE device_id=?1",
            &member.id(),
        );
        sync::join_network(member.node.clone(), &code)
            .await
            .unwrap();
    }
}

/// Семья из показывающего и зрителя.
async fn pair() -> (Peer, Peer) {
    let a = peer("Домашний ПК").await;
    let b = peer("Ноутбук").await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;
    (a, b)
}

async fn start(a: &Peer, b: &Peer) -> Value {
    sharer::start(&a.node, &b.id(), 0).await.unwrap_or_else(
        |e| json!({ "ok": false, "error": e.code.unwrap_or_default(), "status": e.status.as_u16() }),
    )
}

/// Показ начат и принят: номер окна зрителя.
async fn watching(a: &Peer, b: &Peer) -> String {
    let reply = start(a, b).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["sharing"]["delivered"], true, "{reply}");
    let invite = viewer::invites(&b.node)[0].clone();
    assert_eq!(invite["device_name"], "Домашний ПК");
    let opened = viewer::watch(&b.node, invite["id"].as_str().unwrap())
        .await
        .unwrap();
    opened["view"].as_str().unwrap().to_string()
}

async fn next_frame(b: &Peer, view: &str, eco: bool) -> Result<Value, &'static str> {
    let packet = viewer::frame(&b.node, view, FrameRequest { full: false, eco })
        .await
        .map_err(|e| e.code.unwrap_or_default())?;
    Ok(frame::header(&packet).unwrap())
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

fn reason(a: &Peer) -> String {
    sharer::last(&a.node).map_or_else(String::new, |l| l["reason"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn shown_screen_reaches_only_the_chosen_viewer_and_takes_no_input() {
    let (a, b) = pair().await;
    let reply = start(&a, &b).await;
    assert_eq!(reply["ok"], true, "{reply}");
    // Плашка на экране с именем зрителя сразу, ещё до того как он подключился.
    assert_eq!(a.screen.banner().as_deref(), Some("Ноутбук"));
    assert_eq!(reply["sharing"]["watching"], false);
    assert_eq!(a.screen.captures(), 0, "без зрителя экран не снимается");
    assert_eq!(start(&a, &b).await["error"], "share_busy");

    let invite = viewer::invites(&b.node)[0].clone();
    let id = invite["id"].as_str().unwrap().to_string();
    let view = viewer::watch(&b.node, &id).await.unwrap()["view"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(viewer::invites(&b.node).is_empty());
    assert_eq!(sharer::current(&a.node).unwrap()["watching"], true);

    let first = next_frame(&b, &view, false).await.unwrap();
    assert_eq!((&first["full"], &first["w"]), (&json!(true), &json!(640)));
    assert_eq!(first["tiles"].as_array().unwrap().len(), 1);
    let same = next_frame(&b, &view, false).await.unwrap();
    assert!(same["tiles"].as_array().unwrap().is_empty());
    a.screen.change_screen();
    let changed = next_frame(&b, &view, false).await.unwrap();
    assert_eq!(changed["tiles"].as_array().unwrap().len(), 1, "{changed}");
    let eco = next_frame(&b, &view, true).await.unwrap();
    assert_eq!(eco["full"], true);

    // Управления нет: маршрута ввода не существует, ввод не подаётся.
    let response = sync::signed_post_json(
        &b.node,
        &format!("{}/api/peer/screen-share/s/{id}/input", a.url),
        json!({ "seq": 1, "box": "" }),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 404);
    assert!(a.screen.actions().is_empty());

    viewer::close(&b.node, &view).await;
    wait_until("конец показа", || {
        sharer::current(&a.node).is_none()
    })
    .await;
    assert_eq!(reason(&a), "viewer");
    assert!(a.screen.banner().is_none());
    assert_eq!(
        next_frame(&b, &view, false).await.unwrap_err(),
        "share_ended"
    );
    let notes: i64 = a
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
}

#[tokio::test]
async fn third_device_and_strangers_cannot_watch() {
    let (a, b) = pair().await;
    let c = peer("third").await;
    join(&a, &c).await;
    let network = c.node.network_id().unwrap();
    assert!(
        sync::sync_peer(&c.node, &network, &a.id(), &a.url)
            .await
            .success
    );

    assert_eq!(start(&a, &b).await["ok"], true);
    let id = viewer::invites(&b.node)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(viewer::invites(&c.node).is_empty());
    let hello = json!({ "v": 1, "to": a.id(), "id": id, "eph": wire::ephemeral().unwrap().public });
    let url = format!("{}/api/peer/screen-share/hello", a.url);
    // Другое устройство семьи, даже зная номер показа.
    let response = sync::signed_post_json(&c.node, &url, hello.clone())
        .await
        .unwrap();
    assert_eq!(response.status(), 410);
    // Чужой узел и запрос без подписи.
    let stranger = peer("stranger").await;
    let response = sync::signed_post_json(&stranger.node, &url, hello.clone())
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let response = reqwest::Client::new()
        .post(&url)
        .json(&hello)
        .send()
        .await
        .unwrap();
    assert!(!response.status().is_success());
    assert_eq!(sharer::current(&a.node).unwrap()["watching"], false);
    // Чужой отказ чужой показ не останавливает.
    sync::signed_post_json(
        &c.node,
        &format!("{}/api/peer/screen-share/decline", a.url),
        json!({ "id": id }),
    )
    .await
    .unwrap();
    assert!(sharer::current(&a.node).is_some());
}

#[tokio::test]
async fn stop_decline_banner_and_revoke_end_the_show() {
    let (a, b) = pair().await;

    // «Остановить» на плашке, пока приглашение ещё не принято: у зрителя оно пропадает.
    assert_eq!(start(&a, &b).await["ok"], true);
    a.screen.click_disconnect();
    assert!(sharer::current(&a.node).is_none() && a.screen.banner().is_none());
    assert_eq!(reason(&a), "local");
    wait_until("приглашение убрано", || {
        viewer::invites(&b.node).is_empty()
    })
    .await;

    // Зритель отказался.
    assert_eq!(start(&a, &b).await["ok"], true);
    let id = viewer::invites(&b.node)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    viewer::dismiss(&b.node, &id).await.unwrap();
    assert!(sharer::current(&a.node).is_none());
    assert_eq!(reason(&a), "declined");

    // Остановка во время просмотра.
    let view = watching(&a, &b).await;
    next_frame(&b, &view, false).await.unwrap();
    assert!(sharer::end(&a.node, None, "local"));
    assert_eq!(
        next_frame(&b, &view, false).await.unwrap_err(),
        "share_ended"
    );

    // Плашку больше не показать — показа нет.
    watching(&a, &b).await;
    a.screen.lose_banner();
    wait_until("конец без плашки", || {
        sharer::current(&a.node).is_none()
    })
    .await;
    assert_eq!(reason(&a), "banner");

    // Зрителя отключили от семьи.
    let view = watching(&a, &b).await;
    a.sql(
        "UPDATE devices SET status='revoked' WHERE device_id=?1",
        &b.id(),
    );
    wait_until("конец после отключения", || {
        sharer::current(&a.node).is_none()
    })
    .await;
    assert_eq!(reason(&a), "blocked");
    assert!(next_frame(&b, &view, false).await.is_err());
    assert_eq!(start(&a, &b).await["error"], "share_blocked");
}

#[tokio::test]
async fn silence_ends_the_show() {
    let (a, b) = pair().await;
    a.node.screen_share.set_timeouts_for_tests(600, 600);
    // Никто не принял приглашение.
    assert_eq!(start(&a, &b).await["ok"], true);
    wait_until("не дождались зрителя", || {
        sharer::current(&a.node).is_none()
    })
    .await;
    assert_eq!(reason(&a), "no_answer");
    // Зритель пропал.
    a.node.screen_share.set_timeouts_for_tests(60_000, 600);
    watching(&a, &b).await;
    wait_until("зритель пропал", || {
        sharer::current(&a.node).is_none()
    })
    .await;
    assert_eq!(reason(&a), "lost");
}

#[tokio::test]
async fn no_banner_no_show_and_a_child_profile_cannot_show() {
    let (a, b) = pair().await;
    a.screen.fail_banner.store(true, Ordering::SeqCst);
    assert_eq!(start(&a, &b).await["error"], "share_banner");
    assert!(sharer::current(&a.node).is_none() && viewer::invites(&b.node).is_empty());
    a.screen.fail_banner.store(false, Ordering::SeqCst);

    // Система, где свой экран не показать.
    a.screen.supports_host.store(false, Ordering::SeqCst);
    assert_eq!(start(&a, &b).await["error"], "share_unsupported");
    a.screen.supports_host.store(true, Ordering::SeqCst);

    // Зритель не принимает приглашение от устройства, которое у него числится детским.
    b.sql(
        "INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, 900, 'child', '2026-01-01')",
        &a.id(),
    );
    let reply = start(&a, &b).await;
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(sharer::current(&a.node).is_none() && viewer::invites(&b.node).is_empty());
    assert_eq!(reason(&a), "refused");
    b.sql(
        "DELETE FROM device_role_history WHERE device_id=?1",
        &a.id(),
    );

    // Детский профиль на самом компьютере (неподтверждённая политика тоже детская).
    a.node
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO role_policy(id, policy, signature, updated_at) VALUES(1, '{}', 'x', '2026-01-01')",
            [],
        )
        .unwrap();
    assert_eq!(start(&a, &b).await["error"], "child_forbidden");
    assert!(a.screen.banner().is_none());
    assert_eq!(
        dpp::child_mode::gate_for("POST", "/api/screen-share/start"),
        Some(dpp::child_mode::Gate::Adult)
    );
    for open in ["/api/screen-share/stop", "/api/screen-share/watch"] {
        assert_eq!(dpp::child_mode::gate_for("POST", open), None, "{open}");
    }
}

/// Только домашняя сеть.
#[tokio::test]
async fn invites_and_viewers_from_outside_are_rejected() {
    use axum::extract::ConnectInfo;
    use tower::ServiceExt;
    let (a, _b) = pair().await;
    for path in [
        "/api/peer/screen-share/hello",
        "/api/peer/screen-share/invite",
        "/api/peer/screen-share/cancel",
        "/api/peer/screen-share/decline",
        "/api/peer/screen-share/s/abc/frame",
    ] {
        for source in [Some("8.8.8.8:5000"), None] {
            let mut request = axum::http::Request::post(path)
                .body(axum::body::Body::from("{}"))
                .unwrap();
            if let Some(source) = source {
                request
                    .extensions_mut()
                    .insert(ConnectInfo(source.parse::<std::net::SocketAddr>().unwrap()));
            }
            let response = dpp::api::peer_router(a.node.clone())
                .oneshot(request)
                .await
                .unwrap();
            assert!(!response.status().is_success(), "{path} {source:?}");
        }
    }
}

/// Программа у зрителя закрыта: показ ждёт, приглашение повторяется и доходит, когда она открылась.
#[tokio::test]
async fn invitation_is_repeated_until_the_viewer_is_reachable() {
    let (a, b) = pair().await;
    let address = |url: &str| {
        a.node
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET address=?1 WHERE device_id=?2",
                [url.to_string(), b.id()],
            )
            .unwrap();
    };
    // Свободный порт, на котором никто не слушает.
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    address(&closed);
    let reply = start(&a, &b).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["sharing"]["delivered"], false);
    assert!(viewer::invites(&b.node).is_empty());
    assert_eq!(a.screen.banner().as_deref(), Some("Ноутбук"));

    // Показывающий запоминает адрес на момент начала: новый действует со следующего показа.
    assert!(sharer::end(&a.node, None, "local"));
    address(&b.url);
    assert_eq!(start(&a, &b).await["sharing"]["delivered"], true);
    let first = viewer::invites(&b.node)[0]["id"].clone();
    // Зритель перезапустил программу и забыл приглашение: оно приходит снова.
    b.node.screen_share.forget_invites_for_tests();
    assert!(viewer::invites(&b.node).is_empty());
    wait_until("повторное приглашение", || {
        !viewer::invites(&b.node).is_empty()
    })
    .await;
    assert_eq!(viewer::invites(&b.node)[0]["id"], first);
}
