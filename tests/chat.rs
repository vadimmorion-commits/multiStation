//! Чаты: удаление у всех и у себя, правка, очистка, удаление чата, закрепление, реакции, избранное,
//! непрочитанные, ограничения детского профиля и коды ошибок. Два узла синхронизируются как в mvp1.rs.

use dpp::api::local_router;
use dpp::db::{Node, NodeConfig};
use dpp::events::{apply_projection_tx, Event};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpListener;

struct TestNode {
    node: Arc<Node>,
    local: String,
    _dir: TempDir,
    client: reqwest::Client,
}

impl TestNode {
    async fn start(name: &str) -> TestNode {
        let dir = tempfile::tempdir().expect("tempdir");
        let local_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind local");
        let peer_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind peer");
        let local_port = local_listener.local_addr().unwrap().port();
        let peer_port = peer_listener.local_addr().unwrap().port();
        let node = Node::open(NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: name.to_string(),
            local_port,
            peer_port,
            advertise_url: Some(format!("http://127.0.0.1:{peer_port}")),
        })
        .expect("open node");
        let local_node = Arc::clone(&node);
        let peer_node = Arc::clone(&node);
        tokio::spawn(async move {
            let _ = axum::serve(local_listener, local_router(local_node)).await;
        });
        tokio::spawn(async move {
            dpp::server::serve_peer(peer_node, peer_listener).await;
        });
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-dpp-token", node.local_token.parse().unwrap());
        TestNode {
            node,
            local: format!("http://127.0.0.1:{local_port}"),
            _dir: dir,
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .default_headers(headers)
                .build()
                .unwrap(),
        }
    }

    fn id(&self) -> String {
        self.node.identity().device_id
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = self
            .client
            .request(method, format!("{}{}", self.local, path));
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn ok(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Value {
        let (status, value) = self.send(method.clone(), path, body).await;
        assert!(
            status.is_success(),
            "{method} {path} failed: {status} {value}"
        );
        value
    }

    async fn get(&self, path: &str) -> Value {
        self.ok(reqwest::Method::GET, path, None).await
    }
    async fn post(&self, path: &str, body: Value) -> Value {
        self.ok(reqwest::Method::POST, path, Some(body)).await
    }
    async fn put(&self, path: &str, body: Value) -> Value {
        self.ok(reqwest::Method::PUT, path, Some(body)).await
    }
    async fn patch(&self, path: &str, body: Value) -> Value {
        self.ok(reqwest::Method::PATCH, path, Some(body)).await
    }
    async fn delete(&self, path: &str) -> Value {
        self.ok(reqwest::Method::DELETE, path, None).await
    }

    async fn sync(&self) {
        self.post("/api/sync/run", json!({})).await;
    }

    async fn messages(&self, chat: &str) -> Vec<Value> {
        self.get(&format!("/api/chats/{chat}/messages")).await["messages"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn chat(&self, chat: &str) -> Option<Value> {
        self.get("/api/chats").await["chats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["conversation_id"] == chat)
            .cloned()
    }

    async fn send_message(&self, chat: &str, body: &str) -> String {
        self.post(
            &format!("/api/chats/{chat}/messages"),
            json!({ "body": body }),
        )
        .await["message_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn new_chat(&self, title: &str) -> String {
        self.post("/api/chats", json!({ "title": title })).await["conversation_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn raw_body(&self, message_id: &str) -> Option<String> {
        let conn = self.node.db.lock().unwrap();
        conn.query_row(
            "SELECT body FROM messages WHERE message_id=?1",
            [message_id],
            |r| r.get(0),
        )
        .ok()
    }
}

fn find<'a>(messages: &'a [Value], id: &str) -> &'a Value {
    messages
        .iter()
        .find(|m| m["message_id"] == id)
        .unwrap_or_else(|| panic!("message {id} not found in {messages:?}"))
}

async fn pair() -> (TestNode, TestNode) {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let code = a.post("/api/network/invite", json!({})).await["invite_code"]
        .as_str()
        .unwrap()
        .to_string();
    let first = b
        .post("/api/network/join", json!({ "invite_code": code }))
        .await;
    assert_eq!(first["join"]["pending"], true);
    a.post(&format!("/api/devices/{}/approve", b.id()), json!({}))
        .await;
    b.post("/api/network/join", json!({ "invite_code": code }))
        .await;
    a.sync().await;
    b.sync().await;
    (a, b)
}

async fn sync_both(a: &TestNode, b: &TestNode) {
    a.sync().await;
    b.sync().await;
    a.sync().await;
}

/// Детский профиль задаётся подписанной политикой; для этого нужен пароль родителя.
async fn set_child(node: &TestNode) {
    node.post("/api/parent/password", json!({ "password": "parent-pass" }))
        .await;
    node.put("/api/roles/policy", json!({ "role": "child" }))
        .await;
}

fn search_hits(v: &Value, id: &str) -> bool {
    v["results"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["entity_id"] == id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_for_all_wipes_body_and_search_on_peer() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let secret = a.send_message(&chat, "пароль от вайфая абракадабра").await;
    let keep = a.send_message(&chat, "обычное сообщение").await;
    sync_both(&a, &b).await;
    assert!(search_hits(
        &b.get("/api/search?q=абракадабра").await,
        &secret
    ));

    // Чужое сообщение удалить у всех нельзя: спокойная ошибка с кодом.
    let (code, err) = b
        .send(
            reqwest::Method::DELETE,
            &format!("/api/messages/{secret}?scope=all"),
            None,
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "not_author");
    assert!(!err["error"].as_str().unwrap().is_empty());

    let res = a.delete(&format!("/api/messages/{secret}?scope=all")).await;
    assert_eq!(res["deleted"], true);
    // Повторное удаление безопасно.
    let again = a.delete(&format!("/api/messages/{secret}?scope=all")).await;
    assert_eq!(again["already"], true);
    sync_both(&a, &b).await;

    for node in [&a, &b] {
        let msgs = node.messages(&chat).await;
        let m = find(&msgs, &secret);
        assert_eq!(m["deleted"], true, "{m}");
        assert_eq!(m["body"], "");
        assert_eq!(find(&msgs, &keep)["deleted"], false);
        assert_eq!(
            node.raw_body(&secret).as_deref(),
            Some(""),
            "тело затёрто в проекции"
        );
        assert!(!search_hits(
            &node.get("/api/search?q=абракадабра").await,
            &secret
        ));
        let found = node
            .get(&format!(
                "/api/chats/search?q=абракадабра&conversation_id={chat}"
            ))
            .await;
        assert!(found["messages"].as_array().unwrap().is_empty());
    }

    // Удалённое нельзя править, реагировать на него и закреплять.
    let (code, err) = a
        .send(
            reqwest::Method::PATCH,
            &format!("/api/messages/{secret}"),
            Some(json!({"body": "x"})),
        )
        .await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(err["code"], "message_deleted");
    let (_, err) = b
        .send(
            reqwest::Method::PUT,
            &format!("/api/messages/{secret}/reaction"),
            Some(json!({"emoji": "👍"})),
        )
        .await;
    assert_eq!(err["code"], "message_deleted");
    let (_, err) = b
        .send(
            reqwest::Method::PUT,
            &format!("/api/chats/{chat}/pin"),
            Some(json!({"message_id": secret})),
        )
        .await;
    assert_eq!(err["code"], "message_deleted");

    // «Удалить у меня» скрывает только на этом устройстве.
    b.delete(&format!("/api/messages/{keep}?scope=me")).await;
    assert!(b
        .messages(&chat)
        .await
        .iter()
        .all(|m| m["message_id"] != keep.as_str()));
    sync_both(&a, &b).await;
    assert_eq!(
        find(&a.messages(&chat).await, &keep)["body"],
        "обычное сообщение"
    );
}

fn event(
    device: &str,
    seq: u64,
    entity_type: &str,
    op: &str,
    entity_id: &str,
    payload: Value,
) -> Event {
    Event {
        event_id: uuid::Uuid::new_v4().to_string(),
        network_id: String::new(),
        device_id: device.to_string(),
        seq,
        entity_type: entity_type.to_string(),
        op: op.to_string(),
        entity_id: entity_id.to_string(),
        payload,
        created_at: "2026-12-22T10:00:00.000Z".to_string(),
        deps: BTreeMap::new(),
        signature: String::new(),
        payload_hash: None,
        sig2: None,
        redacted: false,
    }
}

fn project(node: &TestNode, ev: &Event) {
    let mut conn = node.node.db.lock().unwrap();
    let tx = conn.transaction().unwrap();
    apply_projection_tx(&tx, ev).unwrap();
    tx.commit().unwrap();
}

fn create_payload(mid: &str, chat: &str, sender: &str, body: &str) -> Value {
    json!({
        "message_id": mid, "conversation_id": chat, "sender_device_id": sender, "sender_name": "Папа",
        "body": body, "created_at": "2026-12-22T09:00:00.000Z", "reply_to": null, "forwarded_from": null,
        "attachment_hash": null, "attachment_kind": null,
    })
}

#[tokio::test]
async fn delete_before_create_does_not_resurrect_and_foreign_events_are_ignored() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let chat = a.new_chat("Порядок событий").await;
    let author = "device-author";

    // Удаление автора пришло раньше создания: сообщение появляется уже удалённым.
    project(
        &a,
        &event(
            author,
            2,
            "message",
            "delete",
            "m1",
            json!({"message_id": "m1", "deleted_at": "2026-12-22T09:30:00.000Z"}),
        ),
    );
    project(
        &a,
        &event(
            author,
            1,
            "message",
            "create",
            "m1",
            create_payload("m1", &chat, author, "лишнее фото"),
        ),
    );
    let msgs = a.messages(&chat).await;
    let m1 = find(&msgs, "m1");
    assert_eq!(m1["deleted"], true);
    assert_eq!(m1["body"], "");
    assert_eq!(a.raw_body("m1").as_deref(), Some(""));
    assert!(!search_hits(&a.get("/api/search?q=лишнее").await, "m1"));

    // Удаление чужим устройством раньше создания не применяется.
    project(
        &a,
        &event(
            "device-stranger",
            1,
            "message",
            "delete",
            "m2",
            json!({"message_id": "m2"}),
        ),
    );
    project(
        &a,
        &event(
            author,
            3,
            "message",
            "create",
            "m2",
            create_payload("m2", &chat, author, "живое"),
        ),
    );
    assert_eq!(find(&a.messages(&chat).await, "m2")["body"], "живое");

    // Чужая правка и чужое удаление после создания игнорируются проекцией.
    project(
        &a,
        &event(
            "device-stranger",
            2,
            "message",
            "edit",
            "m2",
            json!({"message_id": "m2", "body": "подмена", "edited_at": "2026-12-22T11:00:00.000Z"}),
        ),
    );
    project(
        &a,
        &event(
            "device-stranger",
            3,
            "message",
            "delete",
            "m2",
            json!({"message_id": "m2"}),
        ),
    );
    let m2 = a.messages(&chat).await;
    let m2 = find(&m2, "m2");
    assert_eq!(m2["body"], "живое");
    assert_eq!(m2["deleted"], false);
    assert!(m2["edited_at"].is_null());

    // Правка автора: более старая не перетирает более новую.
    project(
        &a,
        &event(
            author,
            4,
            "message",
            "edit",
            "m2",
            json!({"message_id": "m2", "body": "новее", "edited_at": "2026-12-22T12:00:00.000Z"}),
        ),
    );
    project(
        &a,
        &event(
            author,
            5,
            "message",
            "edit",
            "m2",
            json!({"message_id": "m2", "body": "старее", "edited_at": "2026-12-22T11:00:00.000Z"}),
        ),
    );
    assert_eq!(find(&a.messages(&chat).await, "m2")["body"], "новее");

    // Повторное создание (дубликат события) не воскрешает удалённое.
    project(
        &a,
        &event(
            author,
            6,
            "message",
            "create",
            "m1",
            create_payload("m1", &chat, author, "лишнее фото"),
        ),
    );
    assert_eq!(find(&a.messages(&chat).await, "m1")["deleted"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edit_by_author_reaches_peer_and_foreign_edit_is_rejected() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Правка").await;
    let mid = a.send_message(&chat, "встречаемся в 7").await;
    sync_both(&a, &b).await;

    let res = a
        .patch(
            &format!("/api/messages/{mid}"),
            json!({ "body": "встречаемся в 8" }),
        )
        .await;
    assert!(res["edited_at"].is_string());
    sync_both(&a, &b).await;
    let m = b.messages(&chat).await;
    let m = find(&m, &mid);
    assert_eq!(m["body"], "встречаемся в 8");
    assert!(m["edited_at"].is_string());
    let found = b.get("/api/search?q=встречаемся").await;
    assert!(search_hits(&found, &mid));

    let (code, err) = b
        .send(
            reqwest::Method::PATCH,
            &format!("/api/messages/{mid}"),
            Some(json!({"body": "чужая правка"})),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "not_author");
    let (code, err) = a
        .send(
            reqwest::Method::PATCH,
            &format!("/api/messages/{mid}"),
            Some(json!({"body": "x".repeat(4001)})),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], "too_long");
    let (code, err) = a
        .send(
            reqwest::Method::PATCH,
            "/api/messages/no-such-id",
            Some(json!({"body": "x"})),
        )
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], "message_not_found");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pin_reactions_stars_and_unread() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Общий").await;
    let m1 = a.send_message(&chat, "первое").await;
    let _m2 = a.send_message(&chat, "второе").await;
    sync_both(&a, &b).await;

    // Непрочитанные считаются на сервере и обнуляются одним событием read_upto.
    assert_eq!(b.chat(&chat).await.unwrap()["unread"], 2);
    assert_eq!(
        a.chat(&chat).await.unwrap()["unread"],
        0,
        "свои сообщения не считаются"
    );
    let read = b.post(&format!("/api/chats/{chat}/read"), json!({})).await;
    assert_eq!(read["marked"], 2);
    assert_eq!(b.chat(&chat).await.unwrap()["unread"], 0);
    let again = b.post(&format!("/api/chats/{chat}/read"), json!({})).await;
    assert_eq!(again["marked"], 0, "повторное прочтение не плодит событий");
    sync_both(&a, &b).await;
    assert_eq!(find(&a.messages(&chat).await, &m1)["read"], true);
    a.send_message(&chat, "третье").await;
    sync_both(&a, &b).await;
    assert_eq!(b.chat(&chat).await.unwrap()["unread"], 1);

    // Закрепление общее на чат.
    b.put(
        &format!("/api/chats/{chat}/pin"),
        json!({ "message_id": m1 }),
    )
    .await;
    sync_both(&a, &b).await;
    let ca = a.chat(&chat).await.unwrap();
    assert_eq!(ca["pinned_message_id"], m1.as_str());
    assert_eq!(ca["pinned_by"], b.id().as_str());
    a.put(
        &format!("/api/chats/{chat}/pin"),
        json!({ "message_id": null }),
    )
    .await;
    sync_both(&a, &b).await;
    assert!(b.chat(&chat).await.unwrap()["pinned_message_id"].is_null());

    // Реакция ставится и снимается.
    b.put(
        &format!("/api/messages/{m1}/reaction"),
        json!({ "emoji": "👍" }),
    )
    .await;
    sync_both(&a, &b).await;
    let r = find(&a.messages(&chat).await, &m1)["reactions"].clone();
    assert_eq!(r, json!([{ "emoji": "👍", "count": 1, "mine": false }]));
    let r = find(&b.messages(&chat).await, &m1)["reactions"].clone();
    assert_eq!(r, json!([{ "emoji": "👍", "count": 1, "mine": true }]));
    b.put(
        &format!("/api/messages/{m1}/reaction"),
        json!({ "emoji": null }),
    )
    .await;
    sync_both(&a, &b).await;
    assert_eq!(find(&a.messages(&chat).await, &m1)["reactions"], json!([]));
    // Старый маршрут добавления по-прежнему работает.
    a.post(
        &format!("/api/messages/{m1}/reactions"),
        json!({ "emoji": "❤️" }),
    )
    .await;
    assert_eq!(
        find(&a.messages(&chat).await, &m1)["reactions"][0]["mine"],
        true
    );

    // Избранное видно только своему устройству.
    b.put(
        &format!("/api/messages/{m1}/star"),
        json!({ "starred": true }),
    )
    .await;
    sync_both(&a, &b).await;
    let starred = b.get("/api/starred").await["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(starred.len(), 1);
    assert_eq!(starred[0]["message_id"], m1.as_str());
    assert_eq!(starred[0]["conversation_title"], "Общий");
    assert_eq!(find(&b.messages(&chat).await, &m1)["starred"], true);
    assert!(a.get("/api/starred").await["messages"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(find(&a.messages(&chat).await, &m1)["starred"], false);
    b.put(
        &format!("/api/messages/{m1}/star"),
        json!({ "starred": false }),
    )
    .await;
    assert!(b.get("/api/starred").await["messages"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clear_and_delete_chat_for_me_and_for_all() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Поход").await;
    a.send_message(&chat, "раз").await;
    a.send_message(&chat, "два").await;
    sync_both(&a, &b).await;
    b.send_message(&chat, "три").await;
    sync_both(&a, &b).await;
    assert_eq!(a.chat(&chat).await.unwrap()["created_by"], a.id().as_str());

    // Очистка у меня не трогает второй узел.
    let cleared = a
        .post(
            &format!("/api/chats/{chat}/clear"),
            json!({ "scope": "me" }),
        )
        .await;
    assert_eq!(cleared["scope"], "me");
    assert!(a.messages(&chat).await.is_empty());
    assert_eq!(a.chat(&chat).await.unwrap()["message_count"], 0);
    sync_both(&a, &b).await;
    assert_eq!(b.messages(&chat).await.len(), 3);
    assert!(b
        .messages(&chat)
        .await
        .iter()
        .all(|m| m["deleted"] == false));

    // Не создатель не может очистить или удалить чат у всех.
    let (code, err) = b
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/clear"),
            Some(json!({"scope": "all"})),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "not_owner");
    let (code, err) = b
        .send(
            reqwest::Method::DELETE,
            &format!("/api/chats/{chat}?scope=all"),
            None,
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "not_owner");

    // Очистка у всех затирает сообщения на втором узле.
    a.post(
        &format!("/api/chats/{chat}/clear"),
        json!({ "scope": "all" }),
    )
    .await;
    sync_both(&a, &b).await;
    let msgs = b.messages(&chat).await;
    assert_eq!(msgs.len(), 3);
    assert!(
        msgs.iter().all(|m| m["deleted"] == true && m["body"] == ""),
        "{msgs:?}"
    );
    assert_eq!(b.chat(&chat).await.unwrap()["unread"], 0);

    // Скрыть чат у себя: пропадает из списка и возвращается с новым сообщением (без старой истории).
    b.send_message(&chat, "после очистки").await;
    sync_both(&a, &b).await;
    a.delete(&format!("/api/chats/{chat}?scope=me")).await;
    assert!(a.chat(&chat).await.is_none());
    assert!(b.chat(&chat).await.is_some());
    let fresh = b.send_message(&chat, "вы тут?").await;
    sync_both(&a, &b).await;
    let back = a
        .chat(&chat)
        .await
        .expect("чат вернулся с новым сообщением");
    assert_eq!(back["message_count"], 1);
    assert_eq!(a.messages(&chat).await[0]["message_id"], fresh.as_str());

    // Удалить у всех: чат исчезает у второго узла, писать в него нельзя.
    a.delete(&format!("/api/chats/{chat}?scope=all")).await;
    sync_both(&a, &b).await;
    assert!(b.chat(&chat).await.is_none());
    // Месяц чат лежит в корзине, потом каждое устройство стирает его само.
    assert_eq!(b.raw_body(&fresh).as_deref(), Some("вы тут?"));
    for node in [&a, &b] {
        assert_eq!(purge_in(node, 29), 0);
        assert_eq!(purge_in(node, 31), 1);
    }
    assert_eq!(b.raw_body(&fresh).as_deref(), Some(""));
    let (code, err) = b
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/messages"),
            Some(json!({"body": "ау"})),
        )
        .await;
    assert_eq!(code, StatusCode::GONE);
    assert_eq!(err["code"], "chat_deleted");
    let gone = b.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(gone["chat_deleted"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_profile_limits_and_error_codes() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let parent_msg = a.send_message(&chat, "уроки сделал?").await;
    sync_both(&a, &b).await;
    set_child(&b).await;

    // Ребёнок пишет, реагирует, правит и удаляет своё.
    let own = b.send_message(&chat, "дя").await;
    b.patch(&format!("/api/messages/{own}"), json!({ "body": "да" }))
        .await;
    b.put(
        &format!("/api/messages/{parent_msg}/reaction"),
        json!({ "emoji": "👍" }),
    )
    .await;
    let typo = b.send_message(&chat, "случайно").await;
    b.delete(&format!("/api/messages/{typo}?scope=all")).await;

    // Чужое не удаляет и не правит.
    let (code, err) = b
        .send(
            reqwest::Method::DELETE,
            &format!("/api/messages/{parent_msg}?scope=all"),
            None,
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "not_author");

    // Не очищает и не удаляет чат у всех, даже свой.
    let own_chat = b.new_chat("Мой чат").await;
    for path in [chat.as_str(), own_chat.as_str()] {
        let (code, err) = b
            .send(
                reqwest::Method::POST,
                &format!("/api/chats/{path}/clear"),
                Some(json!({"scope": "all"})),
            )
            .await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "child_forbidden");
        let (code, err) = b
            .send(
                reqwest::Method::DELETE,
                &format!("/api/chats/{path}?scope=all"),
                None,
            )
            .await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "child_forbidden");
    }
    // У себя очистить можно.
    b.post(
        &format!("/api/chats/{chat}/clear"),
        json!({ "scope": "me" }),
    )
    .await;

    sync_both(&a, &b).await;
    let msgs = a.messages(&chat).await;
    assert_eq!(find(&msgs, &own)["body"], "да");
    assert_eq!(find(&msgs, &typo)["deleted"], true);
    assert_eq!(find(&msgs, &parent_msg)["deleted"], false);

    // Коды ошибок.
    let (code, err) = a
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/messages"),
            Some(json!({"body": "я".repeat(4001)})),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], "too_long");
    let (_, err) = a
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/messages"),
            Some(json!({"body": "   "})),
        )
        .await;
    assert_eq!(err["code"], "empty");
    let (code, err) = a
        .send(
            reqwest::Method::POST,
            "/api/chats/no-such-chat/messages",
            Some(json!({"body": "привет"})),
        )
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], "chat_not_found");
    let (code, err) = a
        .send(
            reqwest::Method::DELETE,
            &format!("/api/messages/{parent_msg}?scope=everywhere"),
            None,
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], "bad_scope");
    let ok = a
        .post(
            &format!("/api/chats/{chat}/messages"),
            json!({"body": "я".repeat(4000)}),
        )
        .await;
    assert!(ok["message_id"].is_string());
}

#[tokio::test]
async fn contact_messages_delete_and_clear_for_me() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    {
        let conn = a.node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO family_contacts(contact_id, name, their_key, addresses, direction, status, intro, requested_at, updated_at)
             VALUES('c1', 'Соседи', 'key', '[]', 'out', 'friend', '', 1, 1)",
            [],
        )
        .unwrap();
    }
    let me = a.id();
    for (i, mid) in ["k1", "k2", "k3"].iter().enumerate() {
        project(
            &a,
            &event(
                &me,
                100 + i as u64,
                "contact_message",
                "add",
                mid,
                json!({
                    "message_id": mid, "contact_id": "c1", "direction": "in", "body": format!("текст {mid}"),
                    "ts": 1000 + i as i64, "delivered": 1, "status": "delivered",
                }),
            ),
        );
    }
    let list = |v: Value| {
        v["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        list(a.get("/api/contacts/c1/messages").await),
        vec!["k1", "k2", "k3"]
    );

    let res = a.delete("/api/contacts/c1/messages/k2").await;
    assert_eq!(res["remote"], false);
    assert_eq!(res["scope"], "me");
    assert_eq!(
        list(a.get("/api/contacts/c1/messages").await),
        vec!["k1", "k3"]
    );
    // Повторное событие добавления (пришло от другого устройства семьи позже) не возвращает удалённое.
    project(
        &a,
        &event(
            "device-other",
            1,
            "contact_message",
            "add",
            "k2",
            json!({
                "message_id": "k2", "contact_id": "c1", "direction": "in", "body": "текст k2", "ts": 1001, "delivered": 1,
            }),
        ),
    );
    assert_eq!(
        list(a.get("/api/contacts/c1/messages").await),
        vec!["k1", "k3"]
    );

    let cleared = a.post("/api/contacts/c1/clear", json!({})).await;
    assert_eq!(cleared["cleared"], 2);
    assert_eq!(cleared["remote"], false);
    assert!(list(a.get("/api/contacts/c1/messages").await).is_empty());
    // Старое сообщение, пришедшее после очистки, не появляется; новое появляется.
    project(
        &a,
        &event(
            "device-other",
            2,
            "contact_message",
            "add",
            "k0",
            json!({
                "message_id": "k0", "contact_id": "c1", "direction": "in", "body": "старое", "ts": 999, "delivered": 1,
            }),
        ),
    );
    project(
        &a,
        &event(
            "device-other",
            3,
            "contact_message",
            "add",
            "k9",
            json!({
                "message_id": "k9", "contact_id": "c1", "direction": "in", "body": "новое", "ts": 5000, "delivered": 1,
            }),
        ),
    );
    assert_eq!(list(a.get("/api/contacts/c1/messages").await), vec!["k9"]);
}

#[test]
fn migration_adds_chat_columns_to_existing_database() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = rusqlite::Connection::open(dir.path().join("platform.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversations (conversation_id TEXT PRIMARY KEY, title TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'group',
                                         members TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL);
             CREATE TABLE messages (message_id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, sender_device_id TEXT NOT NULL,
                                    sender_name TEXT NOT NULL, body TEXT NOT NULL, created_at TEXT NOT NULL, reply_to TEXT,
                                    forwarded_from TEXT, attachment_hash TEXT);
             INSERT INTO conversations VALUES('c-old', 'Старый чат', 'group', '[]', '2026-01-01T00:00:00.000Z');
             INSERT INTO messages VALUES('m-old', 'c-old', 'dev', 'Папа', 'привет', '2026-01-01T00:00:01.000Z', NULL, NULL, NULL);",
        )
        .unwrap();
    }
    for _ in 0..2 {
        // Повторное открытие тоже безопасно.
        let node = Node::open(NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "Old".to_string(),
            local_port: 0,
            peer_port: 0,
            advertise_url: None,
        })
        .expect("open old database");
        let conn = node.db.lock().unwrap();
        let row: (String, Option<String>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT m.body, m.deleted_at, m.edited_at, c.created_by FROM messages m
                 JOIN conversations c ON c.conversation_id=m.conversation_id WHERE m.message_id='m-old'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row, ("привет".to_string(), None, None, None));
        let pinned: Option<String> = conn
            .query_row(
                "SELECT pinned_message_id FROM conversations WHERE conversation_id='c-old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(pinned.is_none());
    }
}

// ---------- Вычистка из журнала, причинность, перепроигрывание ----------

/// Все тела событий узла (запечатанные открываются сетевым ключом) одной строкой: для поиска текста.
fn decoded_events_text(node: &TestNode, events: &[Value]) -> String {
    let key: Option<String> = {
        let conn = node.node.db.lock().unwrap();
        conn.query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .ok()
    };
    let mut out = String::new();
    for e in events {
        let p = &e["payload"];
        let plain = match (p.get("sealed").and_then(Value::as_str), key.as_deref()) {
            (Some(sealed), Some(k)) => dpp::e2ee::open_payload(sealed, k)
                .ok()
                .flatten()
                .unwrap_or(Value::Null),
            _ => p.clone(),
        };
        out.push_str(&plain.to_string());
        out.push('\n');
    }
    out
}

async fn join_third(a: &TestNode, name: &str) -> TestNode {
    let c = TestNode::start(name).await;
    let code = a.post("/api/network/invite", json!({})).await["invite_code"]
        .as_str()
        .unwrap()
        .to_string();
    c.post("/api/network/join", json!({ "invite_code": code }))
        .await;
    a.post(&format!("/api/devices/{}/approve", c.id()), json!({}))
        .await;
    c.post("/api/network/join", json!({ "invite_code": code }))
        .await;
    a.sync().await;
    c.sync().await;
    c
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_for_all_removes_body_from_events_bundle_and_new_devices() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Секреты").await;
    let secret = a.send_message(&chat, "пин-код карты 4321 зеброид").await;
    let keep = a.send_message(&chat, "обычное").await;
    sync_both(&a, &b).await;
    // До удаления текст в журнале есть (проверка самого теста).
    let ev = a.get("/api/events?limit=500").await["events"]
        .as_array()
        .unwrap()
        .clone();
    assert!(decoded_events_text(&a, &ev).contains("зеброид"));

    a.delete(&format!("/api/messages/{secret}?scope=all")).await;
    sync_both(&a, &b).await;
    for node in [&a, &b] {
        let ev = node.get("/api/events?limit=500").await["events"]
            .as_array()
            .unwrap()
            .clone();
        let text = decoded_events_text(node, &ev);
        assert!(!text.contains("зеброид"), "тело осталось в /api/events");
        assert!(text.contains("обычное"), "живое сообщение не тронуто");
        let created = ev
            .iter()
            .find(|e| {
                e["entity_type"] == "message"
                    && e["op"] == "create"
                    && e["entity_id"] == secret.as_str()
            })
            .expect("событие создания осталось в журнале (цепочка seq не рвётся)");
        assert_eq!(created["redacted"], true);
        assert_eq!(created["payload_hash"].as_str().map(str::len), Some(64));
        assert!(created["sig2"].is_string());
        let bundle = node.get("/api/bundle/export").await["events"]
            .as_array()
            .unwrap()
            .clone();
        assert!(
            !decoded_events_text(node, &bundle).contains("зеброид"),
            "тело осталось в выгрузке"
        );
    }
    // Старая версия (без caps) вычищенное событие не получает: она отвергла бы подпись и остановила синхронизацию.
    {
        let conn = a.node.db.lock().unwrap();
        let net: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='network_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let (legacy, _) =
            dpp::sync::missing_events_for_pull(&conn, &net, &BTreeMap::new(), 1000, false).unwrap();
        assert!(legacy.iter().all(|e| !e.redacted));
        let first_redacted = {
            let (all, _) =
                dpp::sync::missing_events_for_pull(&conn, &net, &BTreeMap::new(), 1000, true)
                    .unwrap();
            all.iter()
                .find(|e| e.redacted)
                .map(|e| (e.device_id.clone(), e.seq))
                .unwrap()
        };
        assert!(
            legacy
                .iter()
                .all(|e| e.device_id != first_redacted.0 || e.seq < first_redacted.1),
            "после вычищенного — пауза, без разрыва seq"
        );
    }
    // Новое устройство получает вычищенное событие, проверяет его по подписи v2 и видит «удалено» на месте.
    let c = join_third(&a, "C").await;
    let msgs = c.messages(&chat).await;
    let m = find(&msgs, &secret);
    assert_eq!(m["deleted"], true);
    assert_eq!(m["body"], "");
    assert_eq!(find(&msgs, &keep)["body"], "обычное");
    let ev = c.get("/api/events?limit=500").await["events"]
        .as_array()
        .unwrap()
        .clone();
    assert!(!decoded_events_text(&c, &ev).contains("зеброид"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edit_redacts_previous_text_and_new_device_gets_latest() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Правки").await;
    let mid = a.send_message(&chat, "первый вариант ягуарундий").await;
    sync_both(&a, &b).await;
    a.patch(
        &format!("/api/messages/{mid}"),
        json!({ "body": "второй вариант" }),
    )
    .await;
    a.patch(
        &format!("/api/messages/{mid}"),
        json!({ "body": "третий вариант" }),
    )
    .await;
    sync_both(&a, &b).await;
    for node in [&a, &b] {
        let ev = node.get("/api/events?limit=500").await["events"]
            .as_array()
            .unwrap()
            .clone();
        let text = decoded_events_text(node, &ev);
        assert!(
            !text.contains("ягуарундий"),
            "исходный текст остался в журнале"
        );
        assert!(
            !text.contains("второй вариант"),
            "прошлая правка осталась в журнале"
        );
        assert!(text.contains("третий вариант"));
        assert_eq!(
            find(&node.messages(&chat).await, &mid)["body"],
            "третий вариант"
        );
    }
    let c = join_third(&a, "C").await;
    assert_eq!(
        find(&c.messages(&chat).await, &mid)["body"],
        "третий вариант"
    );
}

#[tokio::test]
async fn clear_for_all_uses_causality_not_clocks() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let owner = "dev-owner";
    let skewed = "dev-skewed";
    let chat = "c-causal";
    project(
        &a,
        &event(
            owner,
            1,
            "conversation",
            "upsert",
            chat,
            json!({
                "conversation_id": chat, "title": "Часы", "kind": "group", "members": [], "created_at": "2026-12-22T08:00:00.000Z",
                "created_by": owner,
            }),
        ),
    );
    let msg = |mid: &str, created_at: &str| {
        json!({
            "message_id": mid, "conversation_id": chat, "sender_device_id": skewed, "sender_name": "Бабушка",
            "body": format!("текст {mid}"), "created_at": created_at, "reply_to": null, "forwarded_from": null,
            "attachment_hash": null, "attachment_kind": null,
        })
    };
    // Часы отправителя убежали на год вперёд: сообщения «из будущего», но владелец чата их уже видел.
    project(
        &a,
        &event(
            skewed,
            1,
            "message",
            "create",
            "s1",
            msg("s1", "2027-12-22T09:00:00.000Z"),
        ),
    );
    project(
        &a,
        &event(
            skewed,
            2,
            "message",
            "create",
            "s2",
            msg("s2", "2027-12-22T09:01:00.000Z"),
        ),
    );
    let mut clear = event(
        owner,
        2,
        "conversation",
        "clear",
        chat,
        json!({ "conversation_id": chat, "upto": "2026-12-22T10:00:00.000Z" }),
    );
    clear.deps = BTreeMap::from([(owner.to_string(), 1), (skewed.to_string(), 2)]);
    project(&a, &clear);
    // После очистки: часы отстали на год, но сообщение причинно после очистки и должно остаться.
    project(
        &a,
        &event(
            skewed,
            3,
            "message",
            "create",
            "s3",
            msg("s3", "2025-01-01T00:00:00.000Z"),
        ),
    );
    let msgs = a.messages(chat).await;
    assert_eq!(
        find(&msgs, "s1")["deleted"],
        true,
        "часы впереди не спасают от очистки"
    );
    assert_eq!(find(&msgs, "s2")["deleted"], true);
    assert_eq!(
        find(&msgs, "s3")["deleted"],
        false,
        "часы позади не стирают новое"
    );
    assert_eq!(find(&msgs, "s3")["body"], "текст s3");
    assert_eq!(a.raw_body("s1").as_deref(), Some(""));

    // Сообщение, пришедшее после очистки, но отправленное до неё (seq <= deps), сразу приходит удалённым.
    let late = "dev-late";
    project(
        &a,
        &event(
            late,
            1,
            "message",
            "create",
            "l1",
            json!({
                "message_id": "l1", "conversation_id": chat, "sender_device_id": late, "sender_name": "Дядя",
                "body": "запоздавшее", "created_at": "2030-01-01T00:00:00.000Z", "reply_to": null, "forwarded_from": null,
                "attachment_hash": null, "attachment_kind": null,
            }),
        ),
    );
    assert_eq!(
        find(&a.messages(chat).await, "l1")["deleted"],
        false,
        "устройство очистки его не видело: остаётся"
    );

    // Закрепление: причинно более позднее выигрывает, даже если его время «раньше».
    let mut pin1 = event(
        skewed,
        4,
        "conversation",
        "pin",
        chat,
        json!({ "conversation_id": chat, "message_id": "s3", "pinned_at": "2099-01-01T00:00:00.000Z" }),
    );
    pin1.created_at = "2027-12-22T12:00:00.000Z".to_string();
    project(&a, &pin1);
    let mut pin2 = event(
        owner,
        3,
        "conversation",
        "pin",
        chat,
        json!({ "conversation_id": chat, "message_id": null }),
    );
    pin2.created_at = "2026-12-22T12:00:00.000Z".to_string();
    pin2.deps = BTreeMap::from([(owner.to_string(), 2), (skewed.to_string(), 4)]);
    project(&a, &pin2);
    assert!(
        a.chat(chat).await.unwrap()["pinned_message_id"].is_null(),
        "снятие, видевшее закрепление, выигрывает"
    );
    // Строка-мусор в pinned_at payload больше не участвует в сравнении.
    let mut pin3 = event(
        skewed,
        5,
        "conversation",
        "pin",
        chat,
        json!({ "conversation_id": chat, "message_id": "s3", "pinned_at": "9" }),
    );
    pin3.created_at = "2020-01-01T00:00:00.000Z".to_string();
    pin3.deps = BTreeMap::from([(owner.to_string(), 3), (skewed.to_string(), 4)]);
    project(&a, &pin3);
    assert_eq!(a.chat(chat).await.unwrap()["pinned_message_id"], "s3");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clear_upto_is_validated() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Порог").await;
    let mid = a.send_message(&chat, "не стирать").await;
    sync_both(&a, &b).await;
    for (scope, upto) in [
        ("all", "9"),
        ("all", "завтра"),
        ("me", "9"),
        ("all", "2999-01-01T00:00:00Z"),
    ] {
        let (code, err) = a
            .send(
                reqwest::Method::POST,
                &format!("/api/chats/{chat}/clear"),
                Some(json!({"scope": scope, "upto": upto})),
            )
            .await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{scope} {upto}");
        assert_eq!(err["code"], "bad_upto");
    }
    assert_eq!(find(&a.messages(&chat).await, &mid)["deleted"], false);
    // Небольшое расхождение часов браузера (секунды) приводится к «сейчас».
    let soon = (chrono::Utc::now() + chrono::Duration::seconds(20)).to_rfc3339();
    let res = a
        .post(
            &format!("/api/chats/{chat}/clear"),
            json!({"scope": "me", "upto": soon}),
        )
        .await;
    assert!(res["upto"].as_str().unwrap() <= dpp::crypto::now_rfc3339().as_str());
    // Сообщение после очистки у меня видно (метки с точностью до миллисекунды — ждём следующую).
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let fresh = b.send_message(&chat, "новое").await;
    sync_both(&a, &b).await;
    assert_eq!(
        a.messages(&chat)
            .await
            .iter()
            .map(|m| m["message_id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>(),
        vec![fresh]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hide_and_clear_for_me_drop_notifications_and_messages_are_paged() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Уведомления").await;
    let m1 = a.send_message(&chat, "тайна один").await;
    let m2 = a.send_message(&chat, "тайна два").await;
    for i in 0..3 {
        a.send_message(&chat, &format!("ещё {i}")).await;
    }
    sync_both(&a, &b).await;
    let notif = |id: &str| -> i64 {
        let conn = b.node.db.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM notifications WHERE notification_id=?1",
            [format!("msg:{id}")],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(notif(&m1), 1);
    b.delete(&format!("/api/messages/{m1}?scope=me")).await;
    assert_eq!(notif(&m1), 0, "скрытое у меня не остаётся в уведомлениях");
    assert_eq!(notif(&m2), 1);
    b.post(&format!("/api/chats/{chat}/clear"), json!({"scope": "me"}))
        .await;
    assert_eq!(notif(&m2), 0, "очищенное у меня не остаётся в уведомлениях");

    // Страницы: по умолчанию последние, `has_more`; `before` листает назад, `since` — вперёд.
    let page = a.get(&format!("/api/chats/{chat}/messages?limit=2")).await;
    let ids = |v: &Value| {
        v["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["body"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&page), vec!["ещё 1", "ещё 2"]);
    assert_eq!(page["has_more"], true);
    let first_at = page["messages"][0]["created_at"]
        .as_str()
        .unwrap()
        .to_string();
    let older = a
        .get(&format!(
            "/api/chats/{chat}/messages?limit=2&before={}",
            urlenc(&first_at)
        ))
        .await;
    assert_eq!(ids(&older), vec!["тайна два", "ещё 0"]);
    let all = a.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(all["messages"].as_array().unwrap().len(), 5);
    assert_eq!(all["has_more"], false);
    let m1_at = find(all["messages"].as_array().unwrap(), &m1)["created_at"]
        .as_str()
        .unwrap()
        .to_string();
    let newer = a
        .get(&format!(
            "/api/chats/{chat}/messages?limit=2&since={}",
            urlenc(&m1_at)
        ))
        .await;
    assert_eq!(ids(&newer), vec!["тайна два", "ещё 0"]);
    assert_eq!(newer["has_more"], true);
}

fn urlenc(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => format!("%{:02X}", c as u32),
        })
        .collect()
}

#[tokio::test]
async fn replay_after_update_applies_skipped_events_once_and_is_idempotent() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let chat = a.new_chat("Старая версия").await;
    let gone = a.send_message(&chat, "удалить потом выхухоль").await;
    let edited = a.send_message(&chat, "до правки").await;
    let me = a.id();
    // Версия 0.2.9 сохранила, но не применила удаление и правку: пишем их в журнал без проекции.
    {
        let conn = a.node.db.lock().unwrap();
        let net: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='network_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let next: i64 = conn
            .query_row(
                "SELECT MAX(seq)+1 FROM events WHERE device_id=?1",
                [&me],
                |r| r.get(0),
            )
            .unwrap();
        let raw = |seq: i64, op: &str, id: &str, payload: Value| {
            conn.execute(
                "INSERT INTO events(event_id, network_id, device_id, seq, entity_type, op, entity_id, payload, created_at, deps, signature)
                 VALUES(?1, ?2, ?3, ?4, 'message', ?5, ?6, ?7, '2026-12-22T12:00:00.000Z', '{}', 'old')",
                rusqlite::params![uuid::Uuid::new_v4().to_string(), net, me, seq, op, id, payload.to_string()],
            )
            .unwrap();
        };
        raw(
            next,
            "delete",
            &gone,
            json!({"message_id": gone, "deleted_at": "2026-12-22T12:00:00.000Z"}),
        );
        raw(
            next + 1,
            "edit",
            &edited,
            json!({"message_id": edited, "body": "после правки", "edited_at": "2099-12-22T12:00:00.000Z"}),
        );
        conn.execute(
            "DELETE FROM settings WHERE key=?1",
            [dpp::chat::REPLAY_FLAG],
        )
        .unwrap();
        conn.execute("DELETE FROM notifications", []).unwrap();
    }
    assert_eq!(
        find(&a.messages(&chat).await, &gone)["deleted"],
        false,
        "до обновления удаление не применено"
    );
    for _ in 0..2 {
        let conn = a.node.db.lock().unwrap();
        dpp::chat::startup(&conn).unwrap();
        // Ручной повторный прогон тоже безопасен.
        dpp::chat::replay_chat_events(&conn).unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM notifications", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "перепроигрывание не плодит уведомлений");
    }
    let msgs = a.messages(&chat).await;
    assert_eq!(find(&msgs, &gone)["deleted"], true);
    assert_eq!(find(&msgs, &edited)["body"], "после правки");
    let ev = a.get("/api/events?limit=500").await["events"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        !decoded_events_text(&a, &ev).contains("выхухоль"),
        "тело удалённого вычищено и из журнала"
    );
    let flag: Option<String> = {
        let conn = a.node.db.lock().unwrap();
        conn.query_row(
            "SELECT value FROM settings WHERE key=?1",
            [dpp::chat::REPLAY_FLAG],
            |r| r.get(0),
        )
        .ok()
    };
    assert!(flag.is_some());
}

#[tokio::test]
async fn forged_upsert_cannot_take_over_chat_and_child_cannot_moderate() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let me = a.id();
    let own = a.new_chat("Мой").await;
    // Поддельный upsert другого устройства с created_by = себе не меняет создателя.
    project(
        &a,
        &event(
            "dev-evil",
            1,
            "conversation",
            "upsert",
            &own,
            json!({
                "conversation_id": own, "title": "Захвачен", "kind": "group", "members": [], "created_at": "2026-12-22T08:00:00.000Z",
                "created_by": "dev-evil",
            }),
        ),
    );
    assert_eq!(a.chat(&own).await.unwrap()["created_by"], me.as_str());
    // Старый чат без создателя: поддельный upsert не присваивает его себе.
    {
        let conn = a.node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO conversations(conversation_id, title, kind, members, created_at) VALUES('legacy', 'Старый', 'group', '[]', '2026-01-01T00:00:00.000Z')",
            [],
        )
        .unwrap();
    }
    project(
        &a,
        &event(
            "dev-evil",
            2,
            "conversation",
            "upsert",
            "legacy",
            json!({
                "conversation_id": "legacy", "title": "Старый", "kind": "group", "members": [], "created_at": "2026-01-01T00:00:00.000Z",
                "created_by": "dev-evil",
            }),
        ),
    );
    assert!(a.chat("legacy").await.unwrap()["created_by"].is_null());
    assert_eq!(a.chat(&own).await.unwrap()["can_moderate"], true);
    set_child(&a).await;
    assert_eq!(
        a.chat(&own).await.unwrap()["can_moderate"],
        false,
        "детский профиль не модерирует даже свой чат"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_cannot_pin_or_unpin_but_adult_can() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let msg = a.send_message(&chat, "важное").await;
    sync_both(&a, &b).await;
    // Взрослый закрепляет.
    a.put(
        &format!("/api/chats/{chat}/pin"),
        json!({ "message_id": msg }),
    )
    .await;
    sync_both(&a, &b).await;
    assert_eq!(
        b.chat(&chat).await.unwrap()["pinned_message_id"],
        msg.as_str()
    );

    set_child(&b).await;
    // Ребёнок не закрепляет и не открепляет для всей семьи.
    for body in [json!({ "message_id": msg }), json!({ "message_id": null })] {
        let (code, err) = b
            .send(
                reqwest::Method::PUT,
                &format!("/api/chats/{chat}/pin"),
                Some(body),
            )
            .await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "child_forbidden");
    }
    sync_both(&a, &b).await;
    assert_eq!(
        a.chat(&chat).await.unwrap()["pinned_message_id"],
        msg.as_str(),
        "закрепление не изменилось"
    );
    // Взрослый открепляет.
    a.put(
        &format!("/api/chats/{chat}/pin"),
        json!({ "message_id": null }),
    )
    .await;
    assert!(a.chat(&chat).await.unwrap()["pinned_message_id"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delivery_status_is_local_until_a_second_device_syncs() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    a.post("/api/network/create", json!({ "name": "Семья" }))
        .await;
    let chat = a.new_chat("Семья").await;

    // Других устройств нет: «только на этом устройстве», а не «в очереди».
    let sent = a
        .post(
            &format!("/api/chats/{chat}/messages"),
            json!({ "body": "одиноко" }),
        )
        .await;
    assert_eq!(sent["delivery_status"], "local");
    let mid = sent["message_id"].as_str().unwrap().to_string();
    assert_eq!(
        find(&a.messages(&chat).await, &mid)["delivery_status"],
        "local"
    );

    // Второе устройство подключено и одобрено, но синхронизации ещё не было: сообщение в очереди.
    let code = a.post("/api/network/invite", json!({})).await["invite_code"]
        .as_str()
        .unwrap()
        .to_string();
    b.post("/api/network/join", json!({ "invite_code": code }))
        .await;
    a.post(&format!("/api/devices/{}/approve", b.id()), json!({}))
        .await;
    b.post("/api/network/join", json!({ "invite_code": code }))
        .await;
    let queued = a
        .post(
            &format!("/api/chats/{chat}/messages"),
            json!({ "body": "ждёт" }),
        )
        .await;
    assert_eq!(queued["delivery_status"], "queued");
    assert_eq!(
        find(&a.messages(&chat).await, &mid)["delivery_status"],
        "queued"
    );

    // После синхронизации обоих узлов: доставлено.
    sync_both(&a, &b).await;
    assert_eq!(
        find(&a.messages(&chat).await, &mid)["delivery_status"],
        "delivered"
    );
    assert_eq!(
        find(&b.messages(&chat).await, &mid)["delivery_status"],
        "delivered"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn muted_chat_is_local_silent_and_still_counts_unread() {
    let (a, b) = pair().await;
    let quiet = a.new_chat("Тихий").await;
    let loud = a.new_chat("Громкий").await;
    sync_both(&a, &b).await;

    // Ошибки: нет чата, время в прошлом, мусор вместо времени.
    let (code, err) = a
        .send(
            reqwest::Method::PUT,
            "/api/chats/nope/mute",
            Some(json!({ "muted": true })),
        )
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], "chat_not_found");
    for until in ["2000-01-01T00:00:00Z", "завтра"] {
        let (code, err) = a
            .send(
                reqwest::Method::PUT,
                &format!("/api/chats/{quiet}/mute"),
                Some(json!({ "muted": true, "until": until })),
            )
            .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert_eq!(err["code"], "bad_until");
    }
    assert_eq!(a.chat(&quiet).await.unwrap()["muted"], false);

    // Заглушаем на устройстве A; на B ничего не меняется (настройка не синхронизируется).
    let res = a
        .put(
            &format!("/api/chats/{quiet}/mute"),
            json!({ "muted": true }),
        )
        .await;
    assert_eq!(res["muted"], true);
    assert!(res["muted_until"].is_null());
    let listed = a.chat(&quiet).await.unwrap();
    assert_eq!(listed["muted"], true);
    assert!(listed["muted_until"].is_null());
    sync_both(&a, &b).await;
    assert_eq!(b.chat(&quiet).await.unwrap()["muted"], false);
    assert_eq!(b.chat(&quiet).await.unwrap()["muted_until"], Value::Null);

    // Сообщения с B: в заглушенном чате уведомление без звука и бейджа, непрочитанные считаются.
    b.send_message(&quiet, "тихо").await;
    b.send_message(&loud, "громко").await;
    sync_both(&a, &b).await;
    assert_eq!(a.chat(&quiet).await.unwrap()["unread"], 1);
    let ntf = a.get("/api/notifications").await;
    let items = ntf["notifications"].as_array().unwrap();
    let quiet_ntf = items
        .iter()
        .find(|n| n["entity_id"] == quiet.as_str())
        .expect("уведомление заглушенного чата");
    let loud_ntf = items
        .iter()
        .find(|n| n["entity_id"] == loud.as_str())
        .expect("уведомление обычного чата");
    assert_eq!(quiet_ntf["silent"], true);
    assert_eq!(loud_ntf["silent"], false);
    let unread_all = ntf["unread"].as_i64().unwrap();
    let unread_messages = items
        .iter()
        .filter(|n| n["kind"] == "message" && n["read_at"].is_null() && n["silent"] == false)
        .count() as i64;
    assert_eq!(unread_messages, 1);
    assert!(unread_all >= 1);
    assert!(
        items
            .iter()
            .filter(|n| n["read_at"].is_null() && n["silent"] == false)
            .count() as i64
            == unread_all,
        "бейдж не считает заглушенные"
    );

    // «До времени»: в ответе то же время; истёкшая заглушка не действует.
    let until = (chrono::Utc::now() + chrono::Duration::hours(1))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let res = a
        .put(
            &format!("/api/chats/{loud}/mute"),
            json!({ "muted": true, "until": until }),
        )
        .await;
    assert_eq!(res["muted"], true);
    assert!(res["muted_until"]
        .as_str()
        .unwrap()
        .starts_with(&until[..19]));
    assert_eq!(a.chat(&loud).await.unwrap()["muted"], true);
    {
        let conn = a.node.db.lock().unwrap();
        conn.execute(
            "UPDATE chat_prefs SET muted_until='2001-01-01T00:00:00.000Z' WHERE conversation_id=?1",
            [&loud],
        )
        .unwrap();
    }
    let expired = a.chat(&loud).await.unwrap();
    assert_eq!(expired["muted"], false);
    assert!(expired["muted_until"].is_null());

    // Вернуть звук.
    let res = a
        .put(
            &format!("/api/chats/{quiet}/mute"),
            json!({ "muted": false }),
        )
        .await;
    assert_eq!(res["muted"], false);
    assert_eq!(a.chat(&quiet).await.unwrap()["muted"], false);
    b.send_message(&quiet, "снова громко").await;
    sync_both(&a, &b).await;
    let ntf = a.get("/api/notifications").await;
    assert!(ntf["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["entity_id"] == quiet.as_str())
        .any(|n| n["silent"] == false));

    // Детский профиль управляет только своим устройством: разрешено.
    set_child(&b).await;
    let res = b
        .put(
            &format!("/api/chats/{quiet}/mute"),
            json!({ "muted": true }),
        )
        .await;
    assert_eq!(res["muted"], true);
}

/// Изменённая программа на детском устройстве шлёт закрепление в обход проверки: семья его не применяет,
/// потому что роль устройства пришла в журнале (`device_role/set`) раньше этого события.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn family_ignores_pin_from_device_that_published_child_role() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let msg = a.send_message(&chat, "важное").await;
    sync_both(&a, &b).await;
    set_child(&b).await;
    sync_both(&a, &b).await;
    let known: Option<String> = {
        let conn = a.node.db.lock().unwrap();
        conn.query_row(
            "SELECT role FROM device_role_history WHERE device_id=?1 ORDER BY seq DESC LIMIT 1",
            [b.id()],
            |r| r.get(0),
        )
        .ok()
    };
    assert_eq!(known.as_deref(), Some("child"), "роль B дошла до A");

    dpp::events::create_local_event(
        &b.node,
        "conversation",
        "pin",
        &chat,
        json!({ "conversation_id": chat, "message_id": msg, "pinned_at": "2026-12-24T10:00:00.000Z" }),
    )
    .unwrap();
    sync_both(&a, &b).await;
    assert!(
        a.chat(&chat).await.unwrap()["pinned_message_id"].is_null(),
        "закрепление от детского устройства не применяется"
    );

    // Снова взрослый (родитель ещё не вышел): закрепление от B применяется.
    b.put("/api/roles/policy", json!({ "role": "adult" })).await;
    b.put(
        &format!("/api/chats/{chat}/pin"),
        json!({ "message_id": msg }),
    )
    .await;
    sync_both(&a, &b).await;
    assert_eq!(
        a.chat(&chat).await.unwrap()["pinned_message_id"],
        msg.as_str()
    );
}

/// Неподписанная заглушка «удалено» без своего основания (удаления, очистки) не гасит сообщение: узел просит
/// исходное событие у семьи и возвращает его по подписи v1 и хэшу тела.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn forged_deleted_stub_is_restored_from_family() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let msg = a.send_message(&chat, "обычный текст").await;
    sync_both(&a, &b).await;

    // На B то же состояние, как если бы чужое устройство прислало вместо события заглушку.
    {
        let conn = b.node.db.lock().unwrap();
        let (event_id, seq): (String, i64) = conn
            .query_row(
                "SELECT event_id, seq FROM events WHERE entity_type='message' AND op='create' AND entity_id=?1",
                [&msg],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let stub = json!({ "redacted": "deleted", "message_id": msg, "conversation_id": chat,
                           "sender_name": "A", "created_at": "2026-12-24T09:00:00.000Z" });
        assert!(dpp::events::redact_event_id(&conn, &event_id, &stub).unwrap());
        conn.execute(
            "INSERT INTO redaction_claims(event_id, entity_type, op, entity_id, device_id, seq, scope_id, kind, received_at)
             VALUES(?1, 'message', 'create', ?2, ?3, ?4, ?5, 'deleted', ?6)",
            rusqlite::params![event_id, msg, a.id(), seq, chat, dpp::crypto::now_rfc3339()],
        )
        .unwrap();
        conn.execute(
            "UPDATE messages SET body='', deleted_at='2026-12-24T09:00:00.000Z' WHERE message_id=?1",
            [&msg],
        )
        .unwrap();
    }
    assert_eq!(b.raw_body(&msg).as_deref(), Some(""));

    b.sync().await;
    let restored = find(&b.messages(&chat).await, &msg).clone();
    assert_eq!(restored["body"], "обычный текст", "{restored}");
    assert_eq!(restored["deleted"], false, "{restored}");
    {
        let conn = b.node.db.lock().unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM redaction_claims", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "заявка закрыта");
    }

    // Настоящее удаление у всех подтверждает вычистку: ничего не возвращается.
    a.delete(&format!("/api/messages/{msg}?scope=all")).await;
    sync_both(&a, &b).await;
    b.sync().await;
    assert_eq!(b.raw_body(&msg).as_deref(), Some(""));
}

/// Заглушка с подложным `conversation_id` (удалённый у всех другой чат) не «подтверждается» удалением того чата:
/// чат сообщения из неподписанной заглушки не берётся, исходное возвращается от семьи.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn forged_stub_pointing_to_a_deleted_chat_is_still_restored() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    let other = a.new_chat("Старый").await;
    let msg = a.send_message(&chat, "важный текст").await;
    sync_both(&a, &b).await;
    a.delete(&format!("/api/chats/{other}?scope=all")).await;
    sync_both(&a, &b).await;

    {
        let conn = b.node.db.lock().unwrap();
        let (event_id, seq): (String, i64) = conn
            .query_row(
                "SELECT event_id, seq FROM events WHERE entity_type='message' AND op='create' AND entity_id=?1",
                [&msg],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let stub = json!({ "redacted": "deleted", "message_id": msg, "conversation_id": other,
                           "sender_name": "A", "created_at": "2020-01-01T00:00:00.000Z" });
        assert!(dpp::events::redact_event_id(&conn, &event_id, &stub).unwrap());
        conn.execute(
            "INSERT INTO redaction_claims(event_id, entity_type, op, entity_id, device_id, seq, scope_id, kind, received_at)
             VALUES(?1, 'message', 'create', ?2, ?3, ?4, ?5, 'deleted', ?6)",
            rusqlite::params![event_id, msg, a.id(), seq, other, dpp::crypto::now_rfc3339()],
        )
        .unwrap();
        conn.execute(
            "UPDATE messages SET body='', deleted_at='2026-12-24T09:00:00.000Z' WHERE message_id=?1",
            [&msg],
        )
        .unwrap();
    }
    b.sync().await;
    let restored = find(&b.messages(&chat).await, &msg).clone();
    assert_eq!(restored["body"], "важный текст", "{restored}");

    // Просроченная заявка снимается, исходное больше не просится.
    {
        let conn = b.node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO redaction_claims(event_id, entity_type, op, entity_id, device_id, seq, received_at)
             VALUES('old-claim', 'message', 'create', 'm-old', ?1, 1, '2020-01-01T00:00:00.000Z')",
            [a.id()],
        )
        .unwrap();
        assert!(dpp::events::wanted_originals(&conn).unwrap().is_empty());
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM redaction_claims", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}

/// «Прошло `days` дней»: чистка корзины с поддельным временем.
fn purge_in(node: &TestNode, days: i64) -> usize {
    dpp::chat::purge_trash(
        &node.node,
        chrono::Utc::now() + chrono::Duration::days(days),
    )
    .map_err(|e| e.message)
    .expect("purge")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trashed_chat_is_hidden_and_creator_can_restore_it() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Дача").await;
    let msg = a.send_message(&chat, "ключи под абракадаброй").await;
    sync_both(&a, &b).await;
    a.delete(&format!("/api/chats/{chat}?scope=all")).await;
    sync_both(&a, &b).await;

    for node in [&a, &b] {
        assert!(node.chat(&chat).await.is_none());
        assert!(!search_hits(
            &node.get("/api/search?q=абракадаброй").await,
            &msg
        ));
        assert!(!search_hits(&node.get("/api/search?q=Дача").await, &chat));
    }
    let trash = a.get("/api/chats/trash").await;
    assert_eq!(trash["chats"][0]["conversation_id"], chat.as_str());
    assert!(trash["chats"][0]["purge_at"].is_string());
    // Чужую корзину не видно и не восстановить.
    assert_eq!(b.get("/api/chats/trash").await["chats"], json!([]));
    let (code, err) = b
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/restore"),
            Some(json!({})),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN, "{err}");

    a.post(&format!("/api/chats/{chat}/restore"), json!({}))
        .await;
    sync_both(&a, &b).await;
    assert_eq!(b.messages(&chat).await[0]["body"], "ключи под абракадаброй");
    assert!(search_hits(
        &b.get("/api/search?q=абракадаброй").await,
        &msg
    ));
    assert_eq!(purge_in(&b, 31), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoking_the_creator_cancels_their_deletion() {
    let (a, b) = pair().await;
    let chat = b.new_chat("Общий").await;
    b.send_message(&chat, "не стирать").await;
    sync_both(&a, &b).await;
    b.delete(&format!("/api/chats/{chat}?scope=all")).await;
    sync_both(&a, &b).await;
    assert!(a.chat(&chat).await.is_none());

    a.post(&format!("/api/devices/{}/revoke", b.id()), json!({}))
        .await;
    assert_eq!(a.messages(&chat).await[0]["body"], "не стирать");
    assert_eq!(purge_in(&a, 31), 0);
}

async fn main_of(node: &TestNode) -> String {
    node.get("/api/family/ownership").await["owner_device_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Несколько кругов, чтобы все узнали о возможностях друг друга и получили записи.
async fn sync_all(nodes: &[&TestNode]) {
    for _ in 0..2 {
        for n in nodes {
            n.sync().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn main_device_transfer_backup_takeover_and_forged_claims() {
    let (a, b) = pair().await;
    let c = join_third(&a, "C").await;
    sync_all(&[&a, &b, &c]).await;

    // Не главный роль не передаёт и запасного не назначает; захват без назначения и с чужим кодом отклонён.
    for (path, body) in [
        ("/api/family/transfer", json!({ "device_id": c.id() })),
        ("/api/family/backup", json!({ "device_id": c.id() })),
        ("/api/family/takeover", json!({})),
        ("/api/family/takeover", json!({ "code": "0000-0000" })),
    ] {
        let (code, err) = b.send(reqwest::Method::POST, path, Some(body)).await;
        assert!(code.is_client_error(), "{path}: {code} {err}");
    }

    // Поддельная запись о захвате: подписана своим ключом, назначения нет.
    let forged = dpp::ownership::Bundle {
        chain: vec![dpp::ownership::Record {
            kind: "takeover".into(),
            gen: 1,
            from: a.id(),
            to: b.id(),
            at: dpp::crypto::now_unix(),
            old_seq: 0,
            sig: "AAAA".into(),
            warrant: None,
            by: String::new(),
            votes: Vec::new(),
        }],
        ..Default::default()
    };
    dpp::ownership::merge(&c.node, &forged)
        .map_err(|e| e.message)
        .unwrap();
    assert_eq!(main_of(&c).await, a.id());

    // Передача роли: B становится главным и сам подключает и отключает.
    a.post("/api/family/transfer", json!({ "device_id": b.id() }))
        .await;
    sync_all(&[&a, &b, &c]).await;
    for n in [&a, &b, &c] {
        assert_eq!(main_of(n).await, b.id());
    }
    let d = join_third(&b, "D").await;
    sync_all(&[&b, &a, &c, &d]).await;
    assert_eq!(main_of(&d).await, b.id());

    // Главный удаляет чужой чат, создатель это видит и восстанавливает.
    let chat = c.new_chat("Чужой").await;
    sync_all(&[&c, &b, &a]).await;
    b.delete(&format!("/api/chats/{chat}?scope=all")).await;
    sync_all(&[&b, &a, &c]).await;
    assert!(c.chat(&chat).await.is_none());
    assert!(a.chat(&chat).await.is_none());
    c.post(&format!("/api/chats/{chat}/restore"), json!({}))
        .await;
    sync_all(&[&c, &b, &a]).await;
    assert!(b.chat(&chat).await.is_some());

    // Запасное берёт роль, прежнее главное отключается.
    b.post("/api/family/backup", json!({ "device_id": c.id() }))
        .await;
    sync_all(&[&b, &c, &a]).await;
    c.post("/api/family/takeover", json!({})).await;
    sync_all(&[&c, &a]).await;
    assert_eq!(main_of(&c).await, c.id());
    assert_eq!(main_of(&a).await, c.id());
    let devices = a.get("/api/devices").await;
    let old = devices["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["device_id"] == b.id().as_str())
        .unwrap();
    assert_eq!(old["status"], "revoked", "{devices}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_reports_and_recovery_code_makes_it_main() {
    let (a, b) = pair().await;
    let c = join_third(&a, "C").await;
    sync_all(&[&a, &b, &c]).await;
    let code = a.post("/api/family/recovery-code", json!({})).await["code"]
        .as_str()
        .unwrap()
        .to_string();
    sync_all(&[&a, &b, &c]).await;
    set_child(&b).await;
    sync_all(&[&b, &a, &c]).await;

    b.post("/api/family/report", json!({ "device_id": c.id() }))
        .await;
    sync_all(&[&b, &a, &c]).await;
    let reported: i64 = a
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE notification_id LIKE 'report:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reported, 1);
    assert_eq!(main_of(&a).await, a.id(), "сообщение ничего не отключает");

    // Без кода ребёнок роль не берёт, с кодом — берёт.
    let (status, _) = b
        .send(
            reqwest::Method::POST,
            "/api/family/takeover",
            Some(json!({})),
        )
        .await;
    assert!(status.is_client_error());
    b.post(
        "/api/family/takeover",
        json!({ "code": code.to_uppercase() }),
    )
    .await;
    sync_all(&[&b, &c]).await;
    assert_eq!(main_of(&b).await, b.id());
    assert_eq!(main_of(&c).await, b.id());
}

async fn vote(node: &TestNode, to: &str) -> StatusCode {
    node.send(
        reqwest::Method::POST,
        "/api/family/vote",
        Some(json!({ "device_id": to })),
    )
    .await
    .0
}

async fn try_takeover(node: &TestNode) -> StatusCode {
    node.send(
        reqwest::Method::POST,
        "/api/family/takeover",
        Some(json!({})),
    )
    .await
    .0
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn single_adult_cannot_take_over_without_the_code() {
    let (a, b) = pair().await;
    let c = join_third(&a, "C").await;
    set_child(&c).await;
    sync_all(&[&c, &a, &b]).await;

    assert_eq!(
        b.get("/api/family/ownership").await["votes_needed"],
        json!(null)
    );
    assert!(vote(&b, &b.id()).await.is_client_error());
    assert!(
        vote(&c, &b.id()).await.is_client_error(),
        "ребёнок не голосует"
    );
    assert!(try_takeover(&b).await.is_client_error());
    assert_eq!(main_of(&b).await, a.id());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn majority_of_adults_elects_a_new_main_device() {
    let (a, b) = pair().await;
    let c = join_third(&a, "C").await;
    let d = join_third(&a, "D").await;
    let kid = join_third(&a, "Kid").await;
    set_child(&kid).await;
    let all = [&kid, &a, &b, &c, &d];
    sync_all(&all).await;
    sync_all(&all).await;

    let status = b.get("/api/family/ownership").await;
    assert_eq!(status["voters"].as_array().unwrap().len(), 3, "{status}");
    assert_eq!(status["votes_needed"], 2);
    assert!(vote(&kid, &b.id()).await.is_client_error());
    assert!(
        vote(&b, &kid.id()).await.is_client_error(),
        "ребёнка не выбирают"
    );
    assert!(
        vote(&b, &a.id()).await.is_client_error(),
        "главный не кандидат"
    );

    // Главное «выключено»: его дальше не синхронизируем. Одного голоса мало.
    assert_eq!(vote(&b, &b.id()).await, StatusCode::OK);
    assert!(try_takeover(&b).await.is_client_error());

    // Голос отозван — старый голос больше не считается.
    assert_eq!(vote(&c, &b.id()).await, StatusCode::OK);
    sync_all(&[&c, &b, &d]).await;
    let old_votes = dpp::ownership::bundle(&b.node.db.lock().unwrap()).votes;
    assert_eq!(old_votes.len(), 2);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(vote(&c, "").await, StatusCode::OK);
    sync_all(&[&c, &b, &d]).await;
    assert!(try_takeover(&b).await.is_client_error(), "голос отозван");
    dpp::ownership::merge(
        &b.node,
        &dpp::ownership::Bundle {
            votes: old_votes,
            ..Default::default()
        },
    )
    .map_err(|e| e.message)
    .unwrap();
    assert!(
        try_takeover(&b).await.is_client_error(),
        "старая копия голоса"
    );

    // Два голоса из трёх взрослых — хватает.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(vote(&d, &b.id()).await, StatusCode::OK);
    sync_all(&[&d, &b, &c]).await;
    assert_eq!(try_takeover(&b).await, StatusCode::OK);
    sync_all(&[&b, &c, &d]).await;
    for n in [&b, &c, &d] {
        assert_eq!(main_of(n).await, b.id());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn family_passport_is_restored_only_with_the_recovery_code() {
    let (a, b) = pair().await;
    sync_all(&[&a, &b]).await;
    let (status, _) = a
        .send(
            reqwest::Method::POST,
            "/api/family/passport/export",
            Some(json!({})),
        )
        .await;
    assert!(status.is_client_error(), "без кода паспорт не делается");
    let code = a.post("/api/family/recovery-code", json!({})).await["code"]
        .as_str()
        .unwrap()
        .to_string();
    a.post(
        "/api/notes",
        json!({ "title": "Пароль от Wi-Fi", "body": "секретная-строка" }),
    )
    .await;
    a.post("/api/tasks", json!({ "title": "Полить цветы" }))
        .await;
    sync_all(&[&a, &b]).await;

    // Паспорт делает и не главное устройство.
    let file = b.post("/api/family/passport/export", json!({})).await["data"]
        .as_str()
        .unwrap()
        .to_string();
    let raw = dpp::crypto::b64_decode(&file)
        .map_err(|e| e.message)
        .unwrap();
    let readable = String::from_utf8_lossy(&raw).into_owned();
    assert!(!readable.contains("секретная-строка") && !readable.contains("Полить"));

    let (fresh, other) = pair().await;
    let restore = |code: &str| json!({ "data": file, "code": code });
    let (status, _) = fresh
        .send(
            reqwest::Method::POST,
            "/api/family/passport/restore",
            Some(restore("0000-0000")),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let done = fresh
        .post("/api/family/passport/restore", restore(&code))
        .await;
    assert_eq!(done["notes"], 1, "{done}");
    assert_eq!(done["tasks"], 1, "{done}");
    let again = fresh
        .post("/api/family/passport/restore", restore(&code))
        .await;
    assert_eq!(again["notes"], 0, "повтор ничего не дублирует");
    sync_both(&fresh, &other).await;
    let notes = other.get("/api/notes").await;
    assert!(notes.to_string().contains("секретная-строка"), "{notes}");
}

/// Чужой «паспорт» с чужим кодом не попадает в семью, у которой есть свой код восстановления.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn family_passport_of_another_family_is_refused() {
    let (evil, _e) = pair().await;
    let (a, _b) = pair().await;
    let code = evil.post("/api/family/recovery-code", json!({})).await["code"]
        .as_str()
        .unwrap()
        .to_string();
    evil.post("/api/notes", json!({ "title": "подложено", "body": "x" }))
        .await;
    let file = evil.post("/api/family/passport/export", json!({})).await["data"]
        .as_str()
        .unwrap()
        .to_string();
    a.post("/api/family/recovery-code", json!({})).await;
    let (status, _) = a
        .send(
            reqwest::Method::POST,
            "/api/family/passport/restore",
            Some(json!({ "data": file, "code": code })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!a.get("/api/notes").await.to_string().contains("подложено"));
}

/// Бывшее детское устройство голосует только после подтверждения главным.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn former_child_votes_only_after_the_main_device_confirms() {
    let (a, b) = pair().await;
    let c = join_third(&a, "C").await;
    set_child(&b).await;
    sync_all(&[&b, &a, &c]).await;
    b.put("/api/roles/policy", json!({ "role": "adult" })).await;
    sync_all(&[&b, &a, &c]).await;
    let status = a.get("/api/family/ownership").await;
    assert_eq!(status["voters"], json!([c.id()]), "{status}");
    assert_eq!(status["unconfirmed"], json!([b.id()]), "{status}");
    a.post("/api/family/confirm-adult", json!({ "device_id": b.id() }))
        .await;
    sync_all(&[&a, &b, &c]).await;
    let status = c.get("/api/family/ownership").await;
    assert_eq!(status["voters"].as_array().unwrap().len(), 2, "{status}");
    assert_eq!(status["unconfirmed"], json!([]));
}

// ---------- Вложения ----------

const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 1, 2, 3, 4,
];

impl TestNode {
    async fn upload(&self, chat: &str, query: &str, bytes: &[u8]) -> (StatusCode, Value) {
        let resp = self
            .client
            .post(format!(
                "{}/api/chats/{chat}/attachments?{query}",
                self.local
            ))
            .body(bytes.to_vec())
            .send()
            .await
            .expect("upload");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn download(&self, hash: &str) -> (StatusCode, String, Vec<u8>) {
        let resp = self
            .client
            .get(format!("{}/api/attachments/{hash}", self.local))
            .send()
            .await
            .expect("download");
        let status = resp.status();
        let kind = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (status, kind, resp.bytes().await.unwrap().to_vec())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn attachments_reach_the_peer_and_disappear_with_the_message() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;

    // Негодное не принимается: чужой вид, «фото», которое не картинка, неизвестный и непроверенный хэш.
    for query in ["kind=video&name=a", "kind=photo&name=a.jpg"] {
        let (code, err) = a.upload(&chat, query, b"<html></html>").await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert_eq!(err["code"], "bad_attachment");
    }
    for hash in ["0".repeat(64), "..".to_string()] {
        let (code, _) = a
            .send(
                reqwest::Method::POST,
                &format!("/api/chats/{chat}/messages"),
                Some(json!({"body": "", "attachment_hash": hash, "attachment_kind": "photo"})),
            )
            .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
    }

    let (code, up) = a.upload(&chat, "kind=photo&name=..%2Fcat.jpg", JPEG).await;
    assert_eq!(code, StatusCode::OK, "{up}");
    let hash = up["hash"].as_str().unwrap().to_string();
    let sent = a
        .post(
            &format!("/api/chats/{chat}/messages"),
            json!({"body": "", "attachment_hash": hash, "attachment_kind": "photo"}),
        )
        .await["message_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(a.chat(&chat).await.unwrap()["last_body"], "📷 Фото");

    sync_both(&a, &b).await;
    let got = b.messages(&chat).await;
    let m = find(&got, &sent);
    assert_eq!(m["attachment_name"], "cat.jpg");
    assert_eq!(m["attachment_size"], JPEG.len());
    assert_eq!(m["attachment_local"], false);
    // Пока не скачано, на устройстве содержимого нет; после скачивания — те же байты.
    assert_eq!(b.download(&hash).await.0, StatusCode::NOT_FOUND);
    let res = b
        .post(&format!("/api/attachments/{hash}/fetch"), json!({}))
        .await;
    assert_eq!(res["complete"], true);
    let (code, kind, bytes) = b.download(&hash).await;
    assert_eq!(
        (code, kind.as_str(), bytes.as_slice()),
        (StatusCode::OK, "image/jpeg", JPEG)
    );
    assert_eq!(
        find(&b.messages(&chat).await, &sent)["attachment_local"],
        true
    );

    // Удаление у всех убирает и файл на обоих устройствах.
    a.delete(&format!("/api/messages/{sent}?scope=all")).await;
    sync_both(&a, &b).await;
    for n in [&a, &b] {
        dpp::chat::flush_redactions(&n.node);
        assert_eq!(n.download(&hash).await.0, StatusCode::NOT_FOUND);
        assert!(!n.node.data_dir.join("blobs").join(&hash).exists());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_sends_photo_and_voice_but_not_files() {
    let (a, b) = pair().await;
    let chat = a.new_chat("Семья").await;
    sync_both(&a, &b).await;
    let (code, up) = a.upload(&chat, "kind=file&name=doc.txt", b"text").await;
    assert_eq!(code, StatusCode::OK, "{up}");
    let file = up["hash"].as_str().unwrap().to_string();
    a.post(
        &format!("/api/chats/{chat}/messages"),
        json!({"body": "", "attachment_hash": file, "attachment_kind": "file"}),
    )
    .await;
    sync_both(&a, &b).await;
    set_child(&b).await;

    let (code, err) = b.upload(&chat, "kind=file&name=a.txt", b"mine").await;
    assert_eq!(code, StatusCode::FORBIDDEN, "{err}");
    assert_eq!(err["code"], "child_forbidden");
    // И чужой файл из переписки ребёнок не пересылает.
    let (code, _) = b
        .send(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/messages"),
            Some(json!({"body": "", "attachment_hash": file, "attachment_kind": "file"})),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);

    let (code, up) = b.upload(&chat, "kind=photo&name=a.jpg", JPEG).await;
    assert_eq!(code, StatusCode::OK, "{up}");
    b.post(
        &format!("/api/chats/{chat}/messages"),
        json!({"body": "", "attachment_hash": up["hash"], "attachment_kind": "photo"}),
    )
    .await;
}

/// Бывшее детское устройство, само объявившее себя взрослым, не удаляет и не очищает общие чаты, пока главное это
/// не подтвердило; после подтверждения — может, даже если его действие пришло раньше самого подтверждения.
#[tokio::test]
async fn former_child_moderates_chats_only_after_the_main_device_confirms() {
    let (a, b) = pair().await;
    let chat = b.new_chat("Мой чат").await;
    b.send_message(&chat, "привет").await;
    set_child(&b).await;
    b.put("/api/roles/policy", json!({ "role": "adult" })).await;
    b.sync().await;

    // Своё устройство говорит об этом сразу.
    let (status, err) = b
        .send(
            reqwest::Method::DELETE,
            &format!("/api/chats/{chat}?scope=all"),
            None,
        )
        .await;
    assert_eq!(
        (status, err["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("adult_unconfirmed")),
        "{err}"
    );
    // Изменённой программе, которая это не проверяет, семья не верит.
    let trash = |node: &TestNode| {
        dpp::events::create_local_event(
            &node.node,
            "conversation",
            "trash",
            &chat,
            json!({ "conversation_id": chat }),
        )
        .unwrap();
    };
    trash(&b);
    b.sync().await;
    assert!(
        a.chat(&chat).await.is_some(),
        "без подтверждения не удаляется"
    );

    a.post("/api/family/confirm-adult", json!({ "device_id": b.id() }))
        .await;
    b.sync().await;
    assert!(
        a.chat(&chat).await.is_some(),
        "сделанное до подтверждения не оживает"
    );
    // Подтверждение ещё не дошло до третьего устройства, а действие уже дошло: применяется вместе с ним.
    let confirm: (String, u64) = {
        let conn = a.node.db.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT by_device, by_seq FROM device_role_confirmed WHERE device_id=?1",
                [b.id()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)),
            )
            .unwrap();
        conn.execute("DELETE FROM device_role_confirmed", [])
            .unwrap();
        row
    };
    trash(&b);
    b.sync().await;
    assert!(a.chat(&chat).await.is_some());
    // Номер сети берётся до блокировки базы: сам он тоже ходит в базу.
    let network_id = a.node.network_id().unwrap();
    {
        let conn = a.node.db.lock().unwrap();
        let event = dpp::events::Event {
            event_id: "replayed-confirm".into(),
            network_id,
            device_id: confirm.0,
            seq: confirm.1,
            entity_type: "device_role".into(),
            op: "confirm".into(),
            entity_id: b.id(),
            payload: json!({ "device_id": b.id(), "upto": i64::MAX }),
            created_at: String::new(),
            deps: Default::default(),
            signature: String::new(),
            payload_hash: None,
            sig2: None,
            redacted: false,
        };
        dpp::child_mode::project_confirm(&conn, &event).unwrap();
    }
    assert!(
        a.chat(&chat).await.is_none(),
        "дошедшее раньше подтверждения"
    );
}
