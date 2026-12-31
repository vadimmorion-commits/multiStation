use dpp::api::local_router;
use dpp::crypto;
use dpp::db::{signing_key, state_vector, Node, NodeConfig};
use dpp::files::CHUNK_SIZE;
use dpp::sync::{
    decode_invite, encode_invite, signed_get, signed_post_json, InvitePayload, HEADER_DEVICE,
    HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP,
};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

struct TestNode {
    node: Arc<Node>,
    local: String,
    peer: String,
    token: String,
    _dir: TempDir,
    handles: Vec<JoinHandle<()>>,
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
        let h1 = tokio::spawn(async move {
            let _ = axum::serve(local_listener, local_router(local_node)).await;
        });
        let h2 = tokio::spawn(async move {
            dpp::server::serve_peer(peer_node, peer_listener).await;
        });
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-dpp-token", node.local_token.parse().unwrap());
        let token = node.local_token.clone();
        TestNode {
            node,
            local: format!("http://127.0.0.1:{local_port}"),
            peer: format!("http://127.0.0.1:{peer_port}"),
            token,
            _dir: dir,
            handles: vec![h1, h2],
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

    fn stop(&mut self) {
        for h in self.handles.drain(..) {
            h.abort();
        }
    }

    async fn get(&self, path: &str) -> Value {
        let resp = self
            .client
            .get(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("GET send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "GET {path} failed: {status} {value}");
        value
    }

    async fn get_status(&self, path: &str) -> (StatusCode, Value) {
        let resp = self
            .client
            .get(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("GET send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn post_status(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let resp = self
            .client
            .post(format!("{}{}", self.local, path))
            .json(&body)
            .send()
            .await
            .expect("POST send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        (status, value)
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (status, value) = self.post_status(path, body).await;
        assert!(status.is_success(), "POST {path} failed: {status} {value}");
        value
    }

    async fn patch(&self, path: &str, body: Value) -> Value {
        let resp = self
            .client
            .patch(format!("{}{}", self.local, path))
            .json(&body)
            .send()
            .await
            .expect("PATCH send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "PATCH {path} failed: {status} {value}");
        value
    }

    async fn put(&self, path: &str, body: Value) -> Value {
        let resp = self
            .client
            .put(format!("{}{}", self.local, path))
            .json(&body)
            .send()
            .await
            .expect("PUT send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "PUT {path} failed: {status} {value}");
        value
    }

    async fn put_status(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let resp = self
            .client
            .put(format!("{}{}", self.local, path))
            .json(&body)
            .send()
            .await
            .expect("PUT send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn delete(&self, path: &str) -> Value {
        let resp = self
            .client
            .delete(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("DELETE send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        assert!(
            status.is_success(),
            "DELETE {path} failed: {status} {value}"
        );
        value
    }

    async fn sync_all(&self) -> Value {
        self.post("/api/sync/run", json!({})).await
    }
}

async fn create_network(a: &TestNode) -> String {
    let res = a
        .post("/api/network/create", json!({"name": "Тестовая сеть"}))
        .await;
    res["network_id"].as_str().unwrap().to_string()
}

/// Отказ установки из файла: на Windows — по проверке подписи и отзыву, на Linux функции нет вовсе.
fn install_refusal() -> StatusCode {
    if cfg!(windows) {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::BAD_REQUEST
    }
}

async fn invite_code(a: &TestNode) -> String {
    a.post("/api/network/invite", json!({})).await["invite_code"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn join_with_approval(a: &TestNode, b: &TestNode, code: &str) -> Value {
    let first = b
        .post("/api/network/join", json!({ "invite_code": code }))
        .await;
    assert_eq!(
        first["join"]["pending"], true,
        "join must wait for owner approval: {first}"
    );
    let devices = a.get("/api/devices").await;
    let pending = devices["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["device_id"] == b.id().as_str())
        .expect("pending device is visible to owner");
    assert_eq!(pending["status"], "pending");
    a.post(&format!("/api/devices/{}/approve", b.id()), json!({}))
        .await;
    b.post("/api/network/join", json!({ "invite_code": code }))
        .await
}

async fn note_titles(node: &TestNode) -> Vec<String> {
    node.get("/api/notes").await["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_core_search_and_backup_restore() {
    let a = TestNode::start("A").await;

    let status = a.get("/api/status").await;
    assert_eq!(status["identity"]["name"], "A");
    assert!(!status["identity"]["public_key"]
        .as_str()
        .unwrap()
        .is_empty());
    assert!(status["network"].is_null());

    let network_id = create_network(&a).await;
    assert!(!network_id.is_empty());

    let note = a
        .post(
            "/api/notes",
            json!({"title": "Отпуск на море", "body": "Билеты и отель"}),
        )
        .await;
    assert!(note["event_id"].is_string());

    let task = a
        .post(
            "/api/tasks",
            json!({"title": "Купить билеты", "due_date": "2026-12-20", "notes": "до пятницы"}),
        )
        .await;
    let task_id = task["task_id"].as_str().unwrap();
    a.patch(&format!("/api/tasks/{task_id}"), json!({"title": "Купить билеты", "done": true, "due_date": "2026-12-20", "notes": "до пятницы"})).await;

    let item = a
        .post("/api/library", json!({"title": "Дюна", "kind": "book", "status": "wishlist", "priority": "high", "notes": "перечитать"}))
        .await;
    assert!(item["item_id"].is_string());

    let chat = a.post("/api/chats", json!({"title": "Семья"})).await;
    let chat_id = chat["conversation_id"].as_str().unwrap();
    a.post(
        &format!("/api/chats/{chat_id}/messages"),
        json!({"body": "Привет из локального узла"}),
    )
    .await;

    let notes = a.get("/api/notes").await["notes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["title"], "Отпуск на море");

    let tasks = a.get("/api/tasks").await["tasks"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["done"], true);

    let items = a.get("/api/library").await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Дюна");

    let chats = a.get("/api/chats").await["chats"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0]["message_count"], 1);

    // Search across title and body.
    let found = a
        .get("/api/search?q=%D0%BE%D1%82%D0%BF%D1%83%D1%81%D0%BA")
        .await; // "отпуск"
    let results = found["results"].as_array().unwrap();
    assert!(results
        .iter()
        .any(|r| r["entity_type"] == "note" && r["title"] == "Отпуск на море"));
    let found_body = a
        .get("/api/search?q=%D0%B1%D0%B8%D0%BB%D0%B5%D1%82%D1%8B")
        .await; // "билеты"
    let body_results = found_body["results"].as_array().unwrap();
    assert!(body_results.iter().any(|r| r["entity_type"] == "note"));
    assert!(body_results.iter().any(|r| r["entity_type"] == "task"));

    // Event log entries are signed and causally ordered.
    let events = a.get("/api/events?limit=100").await["events"]
        .as_array()
        .unwrap()
        .clone();
    assert!(events.len() >= 6);
    assert!(events
        .iter()
        .all(|e| !e["signature"].as_str().unwrap().is_empty()));
    assert!(events.iter().all(|e| e["deps"].is_object()));

    // Backup -> mutate -> verify -> restore.
    let backup = a.post("/api/backups", json!({})).await;
    let backup_id = backup["backup_id"].as_str().unwrap().to_string();
    assert_eq!(backup["verified"], true);

    // Изменённый файл копии не восстанавливается (SHA-256 сверяется и при восстановлении).
    let file = a
        .node
        .data_dir
        .join("backups")
        .join(backup["file_name"].as_str().expect("backup file name"));
    let good = std::fs::read(&file).unwrap();
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    std::fs::write(&file, &bad).unwrap();
    let (status, _) = a
        .post_status(&format!("/api/backups/{backup_id}/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    std::fs::write(&file, &good).unwrap();

    a.post(
        "/api/notes",
        json!({"title": "Временная заметка", "body": "Должна исчезнуть"}),
    )
    .await;
    assert_eq!(note_titles(&a).await.len(), 2);

    let verified = a
        .post(&format!("/api/backups/{backup_id}/verify"), json!({}))
        .await;
    assert_eq!(verified["verified"], true);

    let restored = a
        .post(&format!("/api/backups/{backup_id}/restore"), json!({}))
        .await;
    assert_eq!(restored["restored"], true);

    let titles = note_titles(&a).await;
    assert_eq!(titles, vec!["Отпуск на море".to_string()]);

    // Identity survives restore and the node remains operational.
    let after = a.get("/api/status").await;
    assert_eq!(after["identity"]["name"], "A");
    a.post(
        "/api/notes",
        json!({"title": "После восстановления", "body": "ok"}),
    )
    .await;
    assert_eq!(note_titles(&a).await.len(), 2);

    let backups = a.get("/api/backups").await["backups"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(backups.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn three_nodes_converge_preserve_conflicts_tombstones_and_revoke() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    let c = TestNode::start("C").await;
    let rogue = TestNode::start("Rogue").await;

    create_network(&a).await;
    let code = invite_code(&a).await;
    let joined_b = join_with_approval(&a, &b, &code).await;
    assert_eq!(joined_b["join"]["joined"], true);
    let joined_c = join_with_approval(&a, &c, &code).await;
    assert_eq!(joined_c["join"]["joined"], true);

    // Spread device.add events and addresses across all three nodes.
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    a.sync_all().await;

    let chat = a.post("/api/chats", json!({"title": "Общий чат"})).await;
    assert!(chat["conversation_id"].is_string());
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    for node in [&a, &b, &c] {
        let chats = node.get("/api/chats").await["chats"]
            .as_array()
            .unwrap()
            .clone();
        assert!(
            chats.iter().any(|ch| ch["title"] == "Общий чат"),
            "chat missing"
        );
    }

    // Shared note, fully synced.
    let note = a
        .post("/api/notes", json!({"title": "Планы", "body": "v1"}))
        .await;
    let note_id = note["note_id"].as_str().unwrap().to_string();
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    for node in [&a, &b, &c] {
        let notes = node.get("/api/notes").await["notes"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["body"], "v1");
    }

    // Concurrent offline edits by A and B without syncing in between.
    b.patch(
        &format!("/api/notes/{note_id}"),
        json!({"title": "Планы", "body": "версия от B"}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    a.patch(
        &format!("/api/notes/{note_id}"),
        json!({"title": "Планы", "body": "версия от A"}),
    )
    .await;

    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    a.sync_all().await;
    b.sync_all().await;

    let mut bodies = Vec::new();
    for node in [&a, &b, &c] {
        let notes = node.get("/api/notes").await["notes"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(notes.len(), 1);
        bodies.push(notes[0]["body"].as_str().unwrap().to_string());
        let conflicts = node.get("/api/note-conflicts").await["conflicts"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(
            conflicts.len(),
            1,
            "conflict must be preserved on each node"
        );
        let conflict = &conflicts[0];
        assert_eq!(
            conflict["kept_device_id"],
            a.id(),
            "later edit from A wins deterministically"
        );
        assert_eq!(conflict["incoming_body"], "версия от B");
        assert_eq!(conflict["kept_body"], "версия от A");
    }
    assert_eq!(bodies, vec!["версия от A", "версия от A", "версия от A"]);

    // Tombstone: deletion propagates and is not resurrected by re-sync.
    a.delete(&format!("/api/notes/{note_id}")).await;
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    a.sync_all().await;
    for node in [&a, &b, &c] {
        assert!(
            note_titles(node).await.is_empty(),
            "deleted note must stay deleted"
        );
    }

    // Library and tasks converge.
    a.post("/api/library", json!({"title": "Кино", "kind": "film", "status": "planned", "priority": "normal", "notes": ""})).await;
    let task = a
        .post(
            "/api/tasks",
            json!({"title": "Задача 1", "done": false, "due_date": null, "notes": ""}),
        )
        .await;
    let tid = task["task_id"].as_str().unwrap();
    a.sync_all().await;
    b.sync_all().await;
    let b_tasks = b.get("/api/tasks").await["tasks"]
        .as_array()
        .unwrap()
        .clone();
    assert!(b_tasks.iter().any(|t| t["title"] == "Задача 1"));
    let b_items = b.get("/api/library").await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(b_items.iter().any(|i| i["title"] == "Кино"));
    b.patch(
        &format!("/api/tasks/{tid}"),
        json!({"title": "Задача 1", "done": true, "due_date": null, "notes": ""}),
    )
    .await;
    b.sync_all().await;
    c.sync_all().await;
    let c_tasks = c.get("/api/tasks").await["tasks"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        c_tasks.iter().find(|t| t["title"] == "Задача 1").unwrap()["done"],
        true
    );

    // Idempotency: repeated sync does not create duplicate notes or events.
    for _ in 0..2 {
        for node in [&a, &b, &c] {
            node.sync_all().await;
        }
    }
    let b_events_before = b.get("/api/events?limit=500").await["events"]
        .as_array()
        .unwrap()
        .len();
    b.sync_all().await;
    a.sync_all().await;
    let b_events_after = b.get("/api/events?limit=500").await["events"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(b_events_before, b_events_after);
    let c_notes = c.get("/api/notes").await["notes"].as_array().unwrap().len();
    let a_notes = a.get("/api/notes").await["notes"].as_array().unwrap().len();
    assert_eq!(c_notes, a_notes);

    // Missed events are returned in pages (limit=2).
    for i in 0..5 {
        a.post(
            "/api/notes",
            json!({"title": format!("Пакетная заметка {i}"), "body": "batch"}),
        )
        .await;
    }
    let have = {
        let conn = b.node.db.lock().unwrap();
        state_vector(&conn).unwrap()
    };
    let pull_url = format!("{}/api/peer/sync/pull", a.peer);
    let resp = signed_post_json(
        &b.node,
        &pull_url,
        json!({"network_id": a.get("/api/network").await["network_id"], "have": have, "limit": 2, "listen_url": b.node.advertise_url()}),
    )
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let page: Value = resp.json().await.unwrap();
    assert_eq!(page["events"].as_array().unwrap().len(), 2);
    assert_eq!(page["more"], true);
    b.sync_all().await;
    let b_titles = note_titles(&b).await;
    for i in 0..5 {
        assert!(b_titles.contains(&format!("Пакетная заметка {i}")));
    }

    // Unregistered device is rejected on peer API.
    let have_b = {
        let conn = b.node.db.lock().unwrap();
        state_vector(&conn).unwrap()
    };
    let rogue_resp = signed_post_json(
        &rogue.node,
        &pull_url,
        json!({"network_id": a.get("/api/network").await["network_id"], "have": have_b, "limit": 10, "listen_url": rogue.node.advertise_url()}),
    )
    .await
    .unwrap();
    assert_eq!(rogue_resp.status(), StatusCode::UNAUTHORIZED);

    // Wrong invite secret is rejected.
    let real_invite = decode_invite(&code).unwrap().0;
    let bad_invite = InvitePayload {
        invite_secret: "wrong-secret".to_string(),
        ..real_invite.clone()
    };
    let (status, _) = rogue
        .post_status(
            "/api/network/join",
            json!({"invite_code": encode_invite(&bad_invite)}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(rogue.get("/api/status").await["network"].is_null());

    // Replay of the exact same signed request is rejected.
    let replay_body = serde_json::to_vec(&json!({
        "network_id": a.get("/api/network").await["network_id"],
        "have": have_b,
        "limit": 1,
        "listen_url": b.node.advertise_url(),
    }))
    .unwrap();
    let nonce = "fixed-replay-nonce-for-test";
    let timestamp = crypto::now_unix();
    let signing_input = crypto::request_signing_input(
        "POST",
        "/api/peer/sync/pull",
        timestamp,
        nonce,
        &replay_body,
    );
    let sk = signing_key(&b.node.identity()).unwrap();
    let signature = crypto::sign(&sk, signing_input.as_bytes());
    let send_replay = || {
        b.client
            .post(&pull_url)
            .header(HEADER_DEVICE, b.id())
            .header(HEADER_TIMESTAMP, timestamp.to_string())
            .header(HEADER_NONCE, nonce)
            .header(HEADER_SIGNATURE, &signature)
            .header("content-type", "application/json")
            .body(replay_body.clone())
            .send()
    };
    // Запрос ниже идёт простым HTTP (проверяется повтор номера, а не TLS).
    dpp::peer_link::forget_tls(&a.node, &b.id());
    assert_eq!(send_replay().await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        send_replay().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // Owner revokes C; after sync with owner, B rejects C's signed requests.
    let revoked = a
        .post(&format!("/api/devices/{}/revoke", c.id()), json!({}))
        .await;
    assert_eq!(revoked["revoked"], true);
    a.sync_all().await;
    let b_devices = b.get("/api/devices").await["devices"]
        .as_array()
        .unwrap()
        .clone();
    let c_on_b = b_devices.iter().find(|d| d["device_id"] == c.id()).unwrap();
    assert_eq!(c_on_b["status"], "revoked");

    let c_to_b = signed_post_json(
        &c.node,
        &format!("{}/api/peer/sync/pull", b.peer),
        json!({"network_id": b.get("/api/network").await["network_id"], "have": {}, "limit": 10, "listen_url": c.node.advertise_url()}),
    )
    .await
    .unwrap();
    assert_eq!(c_to_b.status(), StatusCode::FORBIDDEN);

    // A revoked device cannot re-join with the same invite.
    let (status, _) = c
        .post_status("/api/network/join", json!({"invite_code": code}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Non-owner cannot revoke devices.
    let (status, _) = b
        .post_status(&format!("/api/devices/{}/revoke", a.id()), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_chunked_resume_integrity_and_replica() {
    let mut a = TestNode::start("Src").await;
    let b = TestNode::start("Dst").await;

    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;
    a.sync_all().await;
    b.sync_all().await;
    a.sync_all().await;

    let len = CHUNK_SIZE * 2 + 1234;
    let bytes: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();

    let upload_resp = a
        .client
        .post(format!("{}/api/files?name=big.bin&share=true", a.local))
        .body(bytes.clone())
        .send()
        .await
        .unwrap();
    let status = upload_resp.status();
    let uploaded: Value = upload_resp.json().await.unwrap();
    assert!(status.is_success(), "upload failed: {uploaded}");
    let file_id = uploaded["file_id"].as_str().unwrap().to_string();
    assert_eq!(uploaded["chunks"], 3);
    assert_eq!(
        uploaded["hash"].as_str().unwrap(),
        crypto::sha256_hex(&bytes)
    );

    a.sync_all().await;
    b.sync_all().await;

    let files_on_b = b.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .clone();
    let file_on_b = files_on_b
        .iter()
        .find(|f| f["file_id"] == file_id)
        .expect("file metadata synced");
    assert_eq!(file_on_b["chunks"], 3);
    assert_eq!(file_on_b["local_chunks"], 0);
    assert!(file_on_b["locations"]
        .as_str()
        .unwrap()
        .split(',')
        .any(|x| x == a.id()));

    // Pause after every chunk and resume with the persisted cursor.
    let pull_path = format!("/api/files/{file_id}/pull");
    let first = b
        .post(
            &pull_path,
            json!({"peer_device_id": a.id(), "max_chunks": 1}),
        )
        .await;
    assert_eq!(first["next_chunk"], 1);
    assert_eq!(first["total_chunks"], 3);
    assert_eq!(first["complete"], false);

    let second = b
        .post(
            &pull_path,
            json!({"peer_device_id": a.id(), "max_chunks": 1}),
        )
        .await;
    assert_eq!(second["next_chunk"], 2);
    assert_eq!(second["complete"], false);

    let third = b
        .post(
            &pull_path,
            json!({"peer_device_id": a.id(), "max_chunks": 1}),
        )
        .await;
    assert_eq!(third["next_chunk"], 3);
    assert_eq!(third["complete"], true);

    let downloaded = b
        .client
        .get(format!("{}/api/files/{file_id}/download", b.local))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(downloaded.as_ref(), bytes.as_slice());

    let files_after = b.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .clone();
    let file_after = files_after
        .iter()
        .find(|f| f["file_id"] == file_id)
        .unwrap();
    assert_eq!(file_after["local_chunks"], 3);
    let locations: Vec<&str> = file_after["locations"]
        .as_str()
        .unwrap()
        .split(',')
        .collect();
    assert!(locations.contains(&a.id().as_str()));
    assert!(locations.contains(&b.id().as_str()));

    // Private file is not exposed through the peer API.
    let private_resp = a
        .client
        .post(format!("{}/api/files?name=secret.txt&share=false", a.local))
        .body("top secret".as_bytes().to_vec())
        .send()
        .await
        .unwrap();
    let private: Value = private_resp.json().await.unwrap();
    let private_id = private["file_id"].as_str().unwrap();
    let denied = signed_get(
        &b.node,
        &format!("{}/api/peer/files/{private_id}/chunks/0", a.peer),
    )
    .await
    .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);

    // Replica remains downloadable when the source node is offline.
    a.stop();
    let downloaded_offline = b
        .client
        .get(format!("{}/api/files/{file_id}/download", b.local))
        .send()
        .await
        .unwrap();
    assert!(downloaded_offline.status().is_success());
    assert_eq!(
        downloaded_offline.bytes().await.unwrap().as_ref(),
        bytes.as_slice()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn messenger_offline_queue_becomes_delivered() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    let c = TestNode::start("C").await;

    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;
    join_with_approval(&a, &c, &code).await;
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    a.sync_all().await;

    let chat = b.post("/api/chats", json!({"title": "Поход"})).await;
    let chat_id = chat["conversation_id"].as_str().unwrap().to_string();
    b.sync_all().await;

    // Message is queued while the other nodes have not received it.
    b.post(
        &format!("/api/chats/{chat_id}/messages"),
        json!({"body": "Собираемся в 8"}),
    )
    .await;
    let before = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0]["delivery_status"], "queued");

    b.sync_all().await;
    let after = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(after[0]["delivery_status"], "delivered");

    for node in [&a, &c] {
        let chats = node.get("/api/chats").await["chats"]
            .as_array()
            .unwrap()
            .clone();
        assert!(chats.iter().any(|ch| ch["title"] == "Поход"));
        let messages = node.get(&format!("/api/chats/{chat_id}/messages")).await["messages"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["body"], "Собираемся в 8");
        assert_eq!(messages[0]["delivery_status"], "delivered");
    }

    // A reply from another node reaches B after sync.
    a.post(
        &format!("/api/chats/{chat_id}/messages"),
        json!({"body": "Буду к восьми"}),
    )
    .await;
    a.sync_all().await;
    b.sync_all().await;
    let b_messages = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(b_messages.len(), 2);
    assert!(b_messages.iter().any(|m| m["body"] == "Буду к восьми"));
}

#[tokio::test]
async fn local_api_requires_token_and_invites_are_signed_with_expiry() {
    let a = TestNode::start("A").await;
    let anon = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap();

    let r = anon
        .get(format!("{}/api/status", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = anon.get(format!("{}/", a.local)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = anon
        .get(format!("{}/?t={}", a.local, a.token))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::SEE_OTHER);
    let cookie = r
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(cookie.contains("dpp_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert_eq!(r.headers().get("location").unwrap(), "/");
    let r = anon
        .get(format!("{}/?t=wrong", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

    let r = anon
        .post(format!("{}/api/network/create", a.local))
        .header("x-dpp-token", &a.token)
        .header("origin", "http://evil.example")
        .json(&json!({"name": "x"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let host = a.local.trim_start_matches("http://");
    let r = anon
        .post(format!("{}/api/network/create", a.local))
        .header("x-dpp-token", &a.token)
        .header("origin", format!("http://{host}"))
        .json(&json!({"name": "Защищённая сеть"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    let net = a.get("/api/network").await;
    let code = net["invite_code"].as_str().unwrap();
    let invite = decode_invite(code).unwrap().0;
    assert!(invite.expires_at > crypto::now_unix());
    assert!(!invite.invite_signature.is_empty());

    let b = TestNode::start("B").await;
    let expired = InvitePayload {
        expires_at: crypto::now_unix() - 1,
        ..invite.clone()
    };
    let err = dpp::sync::join_network(b.node.clone(), &encode_invite(&expired))
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    let tampered = InvitePayload {
        expires_at: invite.expires_at + 3600,
        ..invite.clone()
    };
    let err = dpp::sync::join_network(b.node.clone(), &encode_invite(&tampered))
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::FORBIDDEN);
    assert!(b.get("/api/status").await["network"].is_null());

    let joined = dpp::sync::join_network(b.node.clone(), code).await.unwrap();
    assert_eq!(joined["network_id"], net["network_id"]);
}

#[tokio::test]
async fn encrypted_backup_requires_passphrase_and_nonce_persists() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть бэкапов"}))
        .await;
    let pass = "correct horse battery staple";
    let backup = a.post("/api/backups", json!({"passphrase": pass})).await;
    assert_eq!(backup["encrypted"], true);
    let backup_id = backup["backup_id"].as_str().unwrap().to_string();

    // Файл на диске зашифрован, а не является SQLite-базой.
    let file_name = backup["file_name"].as_str().unwrap();
    let raw = std::fs::read(a._dir.path().join("backups").join(file_name)).unwrap();
    assert!(raw.starts_with(b"DPPB1ENC"));
    assert!(!raw.starts_with(b"SQLite format 3\0"));

    let (status, _) = a
        .post_status(&format!("/api/backups/{backup_id}/verify"), json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a
        .post_status(
            &format!("/api/backups/{backup_id}/verify"),
            json!({"passphrase": "wrong"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let verified = a
        .post(
            &format!("/api/backups/{backup_id}/verify"),
            json!({"passphrase": pass}),
        )
        .await;
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["encrypted"], true);

    a.post(
        "/api/notes",
        json!({"title": "После снимка", "body": "tmp"}),
    )
    .await;
    let (status, _) = a
        .post_status(&format!("/api/backups/{backup_id}/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a
        .post_status(
            &format!("/api/backups/{backup_id}/restore"),
            json!({"passphrase": "wrong"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let restored = a
        .post(
            &format!("/api/backups/{backup_id}/restore"),
            json!({"passphrase": pass}),
        )
        .await;
    assert_eq!(restored["restored"], true);
    let list = a.get("/api/backups").await["backups"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["encrypted"], true);

    // Nonce сохраняется в SQLite и не принимается повторно даже после перезапуска узла.
    let dir = TempDir::new().unwrap();
    let config = |name: &str| NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: name.to_string(),
        local_port: 0,
        peer_port: 0,
        advertise_url: None,
    };
    let now = crypto::now_unix();
    let n1 = Node::open(config("N1")).expect("open n1");
    dpp::sync::consume_nonce(&n1, "fixed-nonce", now).unwrap();
    drop(n1);
    let n2 = Node::open(config("N2")).expect("open n2");
    let err = dpp::sync::consume_nonce(&n2, "fixed-nonce", now).unwrap_err();
    assert_eq!(err.status, StatusCode::UNAUTHORIZED);
    // Новый nonce по-прежнему принимается.
    dpp::sync::consume_nonce(&n2, "fresh-nonce", now).unwrap();
}

#[tokio::test]
async fn password_totp_and_recovery_codes_gate_the_local_ui() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть безопасности"}))
        .await;

    // Без пароля статус открыт, пароль короче 8 символов отклоняется.
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], false);
    assert_eq!(st["totp_enabled"], false);
    let (status, _) = a
        .post_status("/api/security/password", json!({"new_password": "коротко"}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    a.post(
        "/api/security/password",
        json!({"new_password": "надёжный-пароль-1"}),
    )
    .await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], true);

    // Смена пароля требует текущий пароль; неверный отклоняется.
    let (status, _) = a
        .post_status(
            "/api/security/password",
            json!({"current_password": "неверно", "new_password": "другой-пароль-2"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // TOTP: настройка, неверный код, верный код, коды восстановления.
    let setup = a
        .post(
            "/api/security/totp/setup",
            json!({"password": "надёжный-пароль-1"}),
        )
        .await;
    let secret = setup["secret"].as_str().unwrap().to_string();
    let (status, _) = a
        .post_status("/api/security/totp/enable", json!({"code": "000000"}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let code = dpp::security::totp_now_b32(&secret).unwrap();
    let enabled = a
        .post("/api/security/totp/enable", json!({"code": code}))
        .await;
    let recovery = enabled["recovery_codes"].as_array().unwrap().clone();
    assert_eq!(recovery.len(), 10);
    let st = a.get("/api/security/status").await;
    assert_eq!(st["totp_enabled"], true);
    assert_eq!(st["recovery_codes_left"], 10);

    // Разблокировка: пустой запрос отклонён, неверный код отклонён,
    // код восстановления принят и сгорает (повторно не работает).
    let (status, _) = a.post_status("/api/security/unlock", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = a
        .post_status(
            "/api/security/unlock",
            json!({"password": "надёжный-пароль-1", "totp_code": "000000"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let rc = match recovery[0].as_str() {
        Some(r) => r.to_string(),
        None => recovery[0]["code"]
            .as_str()
            .expect("recovery code")
            .to_string(),
    };
    let ok = a
        .post(
            "/api/security/unlock",
            json!({"password": "надёжный-пароль-1", "recovery_code": rc}),
        )
        .await;
    assert_eq!(ok["unlocked"], true);
    let st = a.get("/api/security/status").await;
    assert_eq!(st["recovery_codes_left"], 9);
    let (status, _) = a
        .post_status(
            "/api/security/unlock",
            json!({"password": "надёжный-пароль-1", "recovery_code": rc}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Отключение 2FA и пароля требует пароль и второй фактор.
    assert_eq!(rc.replace('-', "").len(), 16);
    let (status, _) = a
        .post_status("/api/security/totp/disable", json!({"password": "нет"}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for path in [
        "/api/security/totp/disable",
        "/api/security/password/disable",
        "/api/security/recovery/regenerate",
    ] {
        let (status, _) = a
            .post_status(path, json!({"password": "надёжный-пароль-1"}))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    // Код, принятый при включении, второй раз не проходит.
    let (status, _) = a
        .post_status(
            "/api/security/totp/disable",
            json!({"password": "надёжный-пароль-1", "totp_code": code}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "replay");
    // Коды прежних версий (без соли) действуют до перевыпуска.
    a.node
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO recovery_codes(code_hash, created_at) VALUES(?1, 'x')",
            rusqlite::params![dpp::crypto::sha256_hex(b"ABCD2345")],
        )
        .unwrap();
    a.post(
        "/api/security/totp/disable",
        json!({"password": "надёжный-пароль-1", "recovery_code": "abcd-2345"}),
    )
    .await;
    a.post(
        "/api/security/password/disable",
        json!({"password": "надёжный-пароль-1"}),
    )
    .await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], false);
    assert_eq!(st["totp_enabled"], false);

    // Подтверждения включаются с паролем; выключить их можно только с паролем.
    a.post(
        "/api/security/password",
        json!({"new_password": "пароль-номер-3"}),
    )
    .await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["confirm_dangerous"], true);
    let (status, _) = a
        .post_status("/api/security/confirm", json!({"enabled": false}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let st = a
        .post(
            "/api/security/confirm",
            json!({"enabled": false, "password": "пароль-номер-3"}),
        )
        .await;
    assert_eq!(st["confirm_dangerous"], false);
    a.post("/api/security/password/disable", json!({})).await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], false);
}

#[tokio::test]
async fn tips_are_off_by_default_and_dismissed_ones_stay_hidden() {
    let a = TestNode::start("A").await;
    let off = a.get("/api/tips").await;
    assert_eq!(off["enabled"], false);
    assert_eq!(off["tips"], json!([]));
    let on = a.post("/api/tips", json!({"enabled": true})).await;
    assert!(on["tips"].as_array().unwrap().contains(&json!("no_backup")));
    let after = a.post("/api/tips", json!({"dismiss": "no_backup"})).await;
    assert!(!after["tips"]
        .as_array()
        .unwrap()
        .contains(&json!("no_backup")));
}

#[tokio::test]
async fn unlocked_app_stays_unlocked_until_locked_again() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Вход"})).await;
    let open = || async {
        let session = dpp::security::create_session(&a.node).unwrap();
        dpp::security::session_unlocked(&a.node, &session).unwrap()
    };
    assert_eq!(open().await, Some(true));
    a.post(
        "/api/security/password",
        json!({"new_password": "пароль-на-вход"}),
    )
    .await;
    assert_eq!(open().await, Some(true), "owner has just typed it");
    a.post("/api/security/lock", json!({})).await;
    let locked = dpp::security::create_session(&a.node).unwrap();
    assert_eq!(
        dpp::security::session_unlocked(&a.node, &locked).unwrap(),
        Some(false)
    );
    dpp::security::unlock(&a.node, &locked, Some("пароль-на-вход"), None, None).unwrap();
    assert_eq!(open().await, Some(true), "not asked again until restart");
}

#[tokio::test]
async fn file_stream_supports_http_range_requests() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть медиа"}))
        .await;

    let bytes: Vec<u8> = (0..2000usize).map(|i| (i % 256) as u8).collect();
    let upload_resp = a
        .client
        .post(format!("{}/api/files?name=clip.mp4&share=true", a.local))
        .body(bytes.clone())
        .send()
        .await
        .unwrap();
    assert!(upload_resp.status().is_success());
    let uploaded: Value = upload_resp.json().await.unwrap();
    let file_id = uploaded["file_id"].as_str().unwrap().to_string();
    let stream_url = format!("{}/api/files/{file_id}/stream", a.local);

    // Полный ответ: 200, mime по расширению, Accept-Ranges.
    let full = a.client.get(&stream_url).send().await.unwrap();
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(full.headers()["content-type"], "video/mp4");
    assert_eq!(full.headers()["accept-ranges"], "bytes");
    assert_eq!(full.bytes().await.unwrap().len(), 2000);

    // Диапазон bytes=100-109 → 206 с Content-Range и ровно 10 байтами.
    let part = a
        .client
        .get(&stream_url)
        .header("range", "bytes=100-109")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], "bytes 100-109/2000");
    let part_bytes = part.bytes().await.unwrap();
    assert_eq!(part_bytes.len(), 10);
    assert_eq!(part_bytes.as_ref(), &bytes[100..110]);

    // Хвостовой диапазон bytes=-5 → последние 5 байт.
    let tail = a
        .client
        .get(&stream_url)
        .header("range", "bytes=-5")
        .send()
        .await
        .unwrap();
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.headers()["content-range"], "bytes 1995-1999/2000");
    assert_eq!(tail.bytes().await.unwrap().as_ref(), &bytes[1995..2000]);

    // Открытый диапазон bytes=1500- обрезается до конца файла.
    let open = a
        .client
        .get(&stream_url)
        .header("range", "bytes=1500-")
        .send()
        .await
        .unwrap();
    assert_eq!(open.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(open.headers()["content-range"], "bytes 1500-1999/2000");

    // Невыполнимый диапазон → 416 с bytes */len.
    let bad = a
        .client
        .get(&stream_url)
        .header("range", "bytes=2000-3000")
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(bad.headers()["content-range"], "bytes */2000");

    // Скачивание остаётся вложением, потоковая отдача — inline.
    let dl = a
        .client
        .get(format!("{}/api/files/{file_id}/download", a.local))
        .send()
        .await
        .unwrap();
    assert!(dl.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("attachment"));
    let st = a.client.get(&stream_url).send().await.unwrap();
    assert!(st.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("inline"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lan_discovery_lists_peers_and_verifies_peer_address() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    let b = TestNode::start("B").await;
    join_with_approval(&a, &b, &code).await;
    a.sync_all().await;

    let network_id = a.get("/api/status").await["network"][0]
        .as_str()
        .unwrap()
        .to_string();
    {
        let mut peers = a.node.discovered.lock().unwrap();
        peers.insert(
            b.id(),
            (
                "B".to_string(),
                b.peer.clone(),
                network_id,
                crypto::now_unix(),
            ),
        );
    }
    let list = a.get("/api/discovery").await;
    let peers = list["peers"].as_array().unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0]["device_id"], b.id());
    assert_eq!(peers[0]["same_network"], true);

    // Адрес принимается, когда по нему отвечает именно это устройство.
    a.post(
        &format!("/api/devices/{}/address", b.id()),
        json!({"address": b.peer}),
    )
    .await;
    let devs = a.get("/api/devices").await["devices"]
        .as_array()
        .unwrap()
        .clone();
    let dev_b = devs.iter().find(|d| d["device_id"] == b.id()).unwrap();
    assert_eq!(dev_b["address"], b.peer);

    // Свой узел, неверная схема и чужой узел отклоняются.
    let (status, _) = a
        .post_status(
            &format!("/api/devices/{}/address", a.id()),
            json!({"address": b.peer}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a
        .post_status(
            &format!("/api/devices/{}/address", b.id()),
            json!({"address": "ftp://bad"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a
        .post_status(
            &format!("/api/devices/{}/address", b.id()),
            json!({"address": a.peer}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Карта сети на настоящих узлах: связь с устройством семьи — по адресу и исходу синхронизации; без токена — 401;
/// в ответе нет адресов, портов, ключей, токена и полных device_id.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn network_topology_reflects_real_family_sync_without_secrets() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    let mut b = TestNode::start("B").await;
    join_with_approval(&a, &b, &code).await;

    let no_token = reqwest::Client::new()
        .get(format!("{}/api/network/topology", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(no_token.status(), StatusCode::UNAUTHORIZED);

    let t = a.get("/api/network/topology").await;
    let dev_b = t["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "B")
        .expect("B на карте")
        .clone();
    assert_eq!(dev_b["kind"], "family");
    let short: String = b.id().chars().take(6).collect();
    assert_eq!(dev_b["short_id"], short);
    let edge = |t: &Value| {
        t["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["to"] == dev_b["id"])
            .unwrap()
            .clone()
    };
    assert_eq!(
        edge(&t)["via"],
        "same_computer",
        "оба узла на этом компьютере (127.0.0.1)"
    );
    // A сам ещё не синхронизировался, но B при присоединении уже тянул данные с A — связь есть.
    assert_eq!(edge(&t)["last_sync_ago"], Value::Null, "{t}");
    assert!(edge(&t)["last_inbound_ago"].as_i64().is_some(), "{t}");
    assert_eq!(
        edge(&t)["status"],
        "ok",
        "входящая синхронизация при присоединении: {t}"
    );

    a.sync_all().await;
    let t = a.get("/api/network/topology").await;
    let e = edge(&t);
    assert_eq!(
        (e["kind"].as_str(), e["status"].as_str()),
        (Some("family"), Some("ok")),
        "{t}"
    );
    assert!(
        e["last_sync_ago"]
            .as_i64()
            .is_some_and(|s| (0..60).contains(&s)),
        "{e}"
    );
    assert!(e["last_contact_ago"].as_i64().is_some(), "{e}");
    assert_eq!(t["this"]["in_family"], true);

    let text = t.to_string();
    let ia = a.node.identity();
    let ib = b.node.identity();
    let secrets = [
        "127.0.0.1".to_string(),
        format!(":{}", a.node.peer_port),
        format!(":{}", b.node.peer_port),
        a.token.clone(),
        a.id(),
        b.id(),
        ia.public_key,
        ib.public_key,
        ia.private_key_b64,
    ];
    for secret in &secrets {
        assert!(
            !text.contains(secret.as_str()),
            "в карте не должно быть «{secret}»: {text}"
        );
    }

    // B выключен: следующая синхронизация не удалась — ребро «failing», устройство не в сети.
    b.stop();
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.sync_all().await;
    let t = a.get("/api/network/topology").await;
    assert_eq!(edge(&t)["status"], "failing", "{t}");
    let dev_b = t["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "B")
        .unwrap();
    assert_eq!(dev_b["online"], false);
}

/// Устройство за CGNAT: до B не достучаться (его адрес никуда не ведёт), но B сам синхронизируется с A — на карте A
/// связь с B «ok» и B в сети, хотя исходящая синхронизация A к B не проходит.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn network_topology_counts_inbound_sync_from_unreachable_device() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    let b = TestNode::start("B").await;
    join_with_approval(&a, &b, &code).await;
    // B сообщает адрес, по которому его не достать (как за CGNAT): порт 9 на этом компьютере никто не слушает.
    b.node.set_advertise_url("http://127.0.0.1:9".into());
    let pulled = b.sync_all().await;
    assert_eq!(
        pulled["results"][0]["success"], true,
        "B сам синхронизируется с A: {pulled}"
    );
    let failed = a.sync_all().await;
    assert_eq!(
        failed["results"][0]["success"], false,
        "A до B не достучаться: {failed}"
    );

    let t = a.get("/api/network/topology").await;
    let dev_b = t["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "B")
        .expect("B на карте")
        .clone();
    let e = t["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["to"] == dev_b["id"])
        .unwrap()
        .clone();
    assert_eq!(
        e["status"], "ok",
        "входящая синхронизация — связь есть: {t}"
    );
    assert_eq!(dev_b["online"], true, "{t}");
    assert!(
        e["last_inbound_ago"]
            .as_i64()
            .is_some_and(|s| (0..60).contains(&s)),
        "{e}"
    );
    assert!(
        e["last_contact_ago"]
            .as_i64()
            .is_some_and(|s| (0..60).contains(&s)),
        "{e}"
    );
    assert!(!t.to_string().contains(":9\""), "без адресов: {t}");
}

/// Смена сети у узла с автоматическим адресом: новый адрес без перезапуска, семья узнаёт его при следующей
/// синхронизации; узел с адресом, заданным владельцем, свой адрес не меняет.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_advertise_change_reaches_family_on_next_sync() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    let b = TestNode::start("B").await;
    join_with_approval(&a, &b, &code).await;
    b.sync_all().await;
    let address_of_b = |devs: &Value| {
        devs["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["device_id"] == b.id().as_str())
            .unwrap()["address"]
            .clone()
    };
    assert_eq!(address_of_b(&a.get("/api/devices").await), b.peer);

    // Адрес B задан явно (как `--advertise-url`): смена сети его не трогает.
    let new_ip: std::net::IpAddr = "127.0.0.2".parse().unwrap();
    assert_eq!(
        dpp::reach::refresh_advertise_to(&b.node, Some(new_ip)),
        None
    );
    assert_eq!(b.node.advertise_url(), b.peer);

    // Тот же узел с автоматическим адресом: сеть сменилась.
    b.node
        .advertise_auto
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let moved = format!("http://127.0.0.2:{}", b.node.peer_port);
    assert_eq!(
        dpp::reach::refresh_advertise_to(&b.node, Some(new_ip)).as_deref(),
        Some(moved.as_str())
    );
    assert_eq!(b.node.advertise_url(), moved);
    assert_eq!(
        b.get("/api/status").await["node"]["peer_url"],
        moved.as_str()
    );
    b.sync_all().await;
    assert_eq!(
        address_of_b(&a.get("/api/devices").await),
        moved.as_str(),
        "семья узнала новый адрес"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn external_media_sources_crud() {
    let a = TestNode::start("A").await;
    create_network(&a).await;

    let v = a
        .post(
            "/api/media",
            json!({"url": "https://example.com/video/clip.mp4"}),
        )
        .await;
    assert_eq!(v["kind"], "video");
    assert_eq!(v["title"], "clip.mp4");
    let id_video = v["source_id"].as_str().unwrap().to_string();

    let v = a
        .post(
            "/api/media",
            json!({"url": "https://example.com/music/song.mp3", "title": "Мой трек"}),
        )
        .await;
    assert_eq!(v["kind"], "audio");
    assert_eq!(v["title"], "Мой трек");
    let id_audio = v["source_id"].as_str().unwrap().to_string();

    let v = a
        .post(
            "/api/media",
            json!({"url": "https://example.com/live/stream.m3u8"}),
        )
        .await;
    assert_eq!(v["kind"], "hls");

    let (status, _) = a
        .post_status("/api/media", json!({"url": "ftp://bad"}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let list = a.get("/api/media").await;
    assert_eq!(list["sources"].as_array().unwrap().len(), 3);

    for id in [&id_video, &id_audio] {
        let resp = a
            .client
            .delete(format!("{}/api/media/{}", a.local, id))
            .send()
            .await
            .unwrap();
        assert!(resp.status().is_success());
    }
    assert_eq!(
        a.get("/api/media").await["sources"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let resp = a
        .client
        .delete(format!("{}/api/media/{}", a.local, id_video))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn security_headers_and_login_attempts_log() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть аудита"}))
        .await;

    // Заголовки безопасности на локальном API.
    let resp = a.client.get(format!("{}/", a.local)).send().await.unwrap();
    let h = resp.headers();
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["x-frame-options"], "DENY");
    assert!(h["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("default-src 'self'"));

    // Неудачные попытки входа попадают в журнал.
    a.post(
        "/api/security/password",
        json!({"new_password": "надёжный-пароль-1"}),
    )
    .await;
    let (status, _) = a
        .post_status("/api/security/unlock", json!({"password": "неверный"}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let _ = a
        .post(
            "/api/security/unlock",
            json!({"password": "надёжный-пароль-1"}),
        )
        .await;

    let log = a.get("/api/security/attempts").await;
    let attempts = log["attempts"].as_array().unwrap();
    assert!(
        attempts.len() >= 2,
        "expected failed and successful attempts, got {log}"
    );
    assert_eq!(attempts[0]["success"], true);
    assert!(attempts.iter().any(|x| x["success"] == false));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dos_rate_limit_and_ip_block_after_auth_failures() {
    // 1. Перебор неавторизованных запросов к peer-API приводит к блокировке IP.
    let a = TestNode::start("A").await;
    let mut saw_401 = false;
    let mut saw_block = false;
    for _ in 0..25 {
        let resp = a
            .client
            .post(format!("{}/api/peer/sync/pull", a.peer))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        match resp.status() {
            StatusCode::UNAUTHORIZED => saw_401 = true,
            StatusCode::TOO_MANY_REQUESTS => {
                saw_block = true;
                break;
            }
            other => panic!("unexpected status {other}"),
        }
    }
    assert!(
        saw_401 && saw_block,
        "expected 401 then 429 block (401={saw_401}, block={saw_block})"
    );

    // 2. Флуд запросами упирается в rate limit (отдельный узел, чистый счётчик).
    let b = TestNode::start("B").await;
    let mut limited = false;
    for _ in 0..140 {
        let resp = b
            .client
            .get(format!("{}/api/peer/health", b.peer))
            .send()
            .await
            .unwrap();
        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            assert!(resp.headers().contains_key("retry-after"));
            limited = true;
            break;
        }
    }
    assert!(limited, "expected peer rate limit to trigger after burst");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn message_read_receipts_and_transport_classification() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;

    // Классификация транспорта: адрес в частной сети (127.0.0.1 в тесте) → lan + calls.
    let addr = a
        .post(
            &format!("/api/devices/{}/address", b.id()),
            json!({"address": b.peer}),
        )
        .await;
    assert_eq!(addr["transport"], "lan");
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;
    let devices = b.get("/api/devices").await;
    let b_row = devices["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["device_id"] == b.id().as_str())
        .unwrap();
    assert_eq!(b_row["transport"], "lan");
    assert!(b_row["capabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("calls")));

    // Чат и сообщение с узла A.
    let chat = a
        .post(
            "/api/chats",
            json!({"title": "Общий", "member_ids": [b.id()]}),
        )
        .await;
    let chat_id = chat["conversation_id"].as_str().unwrap().to_string();
    a.post(
        &format!("/api/chats/{chat_id}/messages"),
        json!({"body": "привет"}),
    )
    .await;
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;

    let msgs = b.get(&format!("/api/chats/{chat_id}/messages")).await;
    let m = &msgs["messages"][0];
    assert_eq!(m["body"], "привет");
    assert_eq!(m["read"], false);
    let mid = m["message_id"].as_str().unwrap().to_string();

    let marked = b
        .post(&format!("/api/chats/{chat_id}/read"), json!({}))
        .await;
    assert_eq!(marked["marked"], 1);
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;

    let msgs_a = a.get(&format!("/api/chats/{chat_id}/messages")).await;
    let m_a = msgs_a["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["message_id"] == mid.as_str())
        .unwrap();
    assert_eq!(
        m_a["read"], true,
        "sender sees read receipt after sync: {msgs_a}"
    );
}

#[tokio::test]
async fn device_aliases_and_cross_family_grants() {
    let mut a = TestNode::start("Узел A").await;
    let mut b = TestNode::start("Узел B").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;

    // Псевдоним локальный: A называет B «ПК сына», у B своя таблица псевдонимов пуста.
    a.post(
        "/api/aliases",
        json!({ "device_id": b.id(), "alias": "ПК сына" }),
    )
    .await;
    let aliases_a = a.get("/api/aliases").await;
    assert_eq!(aliases_a["aliases"][0]["alias"], "ПК сына");
    assert_eq!(aliases_a["aliases"][0]["device_id"], b.id());
    let aliases_b = b.get("/api/aliases").await;
    assert!(
        aliases_b["aliases"].as_array().unwrap().is_empty(),
        "alias must stay local to A: {aliases_b}"
    );

    // Выдача доступа устройству из другой семьи: только владелец группы, только известная область.
    let (st, err) = b
        .post_status(
            "/api/grants",
            json!({
                "grantee_device": "ext-device-1", "scope": "messenger"
            }),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "non-owner must not grant: {err}");

    let (st, err) = a
        .post_status(
            "/api/grants",
            json!({
                "grantee_device": "ext-device-1", "scope": "root"
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "unknown scope must be rejected: {err}"
    );

    let created = a
        .post(
            "/api/grants",
            json!({
                "grantee_device": "ext-device-1", "scope": "disks", "perms": "list,read"
            }),
        )
        .await;
    let grant_id = created["grant_id"].as_str().unwrap().to_string();
    let list = a.get("/api/grants").await;
    let g = &list["grants"][0];
    assert_eq!(g["scope"], "disks");
    assert_eq!(g["perms"], "list,read");
    assert_eq!(g["status"], "active");
    assert_eq!(g["grantee_device"], "ext-device-1");

    // Участник группы по умолчанию имеет права, удалённое управление — нет.
    let net_id = a.get("/api/status").await["network"][0]
        .as_str()
        .unwrap()
        .to_string();
    {
        let conn = a.node.db.lock().unwrap();
        assert!(dpp::access::check_grant(
            &conn,
            &net_id,
            &b.id(),
            "disks",
            "read"
        ));
        assert!(!dpp::access::check_grant(
            &conn,
            &net_id,
            &b.id(),
            "remote_control",
            "control"
        ));
        assert!(dpp::access::check_grant(
            &conn,
            &net_id,
            "ext-device-1",
            "disks",
            "read"
        ));
        assert!(!dpp::access::check_grant(
            &conn,
            &net_id,
            "ext-device-1",
            "disks",
            "write"
        ));
        assert!(!dpp::access::check_grant(
            &conn,
            &net_id,
            "ext-device-2",
            "disks",
            "read"
        ));
    }

    a.post(&format!("/api/grants/{grant_id}/revoke"), json!({}))
        .await;
    let list = a.get("/api/grants").await;
    assert_eq!(list["grants"][0]["status"], "revoked");
    {
        let conn = a.node.db.lock().unwrap();
        assert!(
            !dpp::access::check_grant(&conn, &net_id, "ext-device-1", "disks", "read"),
            "revoked grant must not apply"
        );
    }

    a.stop();
    b.stop();
}

#[tokio::test]
async fn call_signals_are_delivered_over_sync() {
    let mut a = TestNode::start("Узел A").await;
    let mut b = TestNode::start("Узел B").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;

    let (st, err) = a
        .post_status(
            "/api/calls/signal",
            json!({
                "to_device": b.id(), "kind": "teleport", "data": {}
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "unknown kind must be rejected: {err}"
    );

    let (st, err) = a
        .post_status(
            "/api/calls/signal",
            json!({
                "to_device": "unknown-device", "kind": "ring", "data": {}
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::NOT_FOUND,
        "call to a stranger must be rejected: {err}"
    );

    let sent = a
        .post(
            "/api/calls/signal",
            json!({
                "to_device": b.id(), "kind": "ring", "data": { "sdp": "v=0" }
            }),
        )
        .await;
    let call_id = sent["call_id"].as_str().unwrap().to_string();
    a.post(
        "/api/calls/signal",
        json!({
            "to_device": b.id(), "call_id": call_id, "kind": "offer", "data": { "sdp": "v=0 offer" }
        }),
    )
    .await;

    a.sync_all().await;
    b.sync_all().await;
    a.sync_all().await;

    let signals_b = b.get("/api/calls/signals").await;
    let kinds: Vec<String> = signals_b["signals"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["call_id"] == call_id.as_str() && s["from_device"] == a.id().as_str())
        .map(|s| s["kind"].as_str().unwrap().to_string())
        .collect();
    assert!(
        kinds.contains(&"ring".to_string()),
        "ring must arrive on B: {signals_b}"
    );
    assert!(
        kinds.contains(&"offer".to_string()),
        "offer must arrive on B: {signals_b}"
    );

    // Ответ (answer) доходит обратно до A.
    b.post("/api/calls/signal", json!({
        "to_device": a.id(), "call_id": call_id, "kind": "answer", "data": { "sdp": "v=0 answer" }
    })).await;
    b.sync_all().await;
    a.sync_all().await;
    let signals_a = a.get("/api/calls/signals").await;
    assert!(
        signals_a["signals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["kind"] == "answer" && s["call_id"] == call_id.as_str()),
        "answer must arrive on A: {signals_a}"
    );

    a.stop();
    b.stop();
}

#[tokio::test]
async fn extras_proxy_calendar_projects_playlists_positions_and_bundle() {
    let mut a = TestNode::start("Узел A").await;
    create_network(&a).await;

    // Прокси: валидация схемы.
    let (st, err) = a
        .post_status("/api/proxy", json!({ "url": "ftp://x" }))
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "bad proxy scheme must be rejected: {err}"
    );
    a.post("/api/proxy", json!({ "url": "socks5://127.0.0.1:1080" }))
        .await;
    assert_eq!(
        a.get("/api/proxy").await["proxy_url"],
        "socks5://127.0.0.1:1080"
    );
    a.post("/api/proxy", json!({ "url": "" })).await;

    // Календарь: создание, отметка, удаление.
    let ev = a.post("/api/calendar", json!({
        "title": "Позвонить родителям", "starts_at": "2026-12-20T18:00", "remind_minutes": 30
    })).await;
    let ev_id = ev["event_id"].as_str().unwrap().to_string();
    assert_eq!(
        a.get("/api/calendar").await["events"][0]["title"],
        "Позвонить родителям"
    );
    a.patch(&format!("/api/calendar/{ev_id}"), json!({ "done": true }))
        .await;
    assert_eq!(a.get("/api/calendar").await["events"][0]["done"], true);
    let resp = a
        .client
        .delete(format!("{}/api/calendar/{ev_id}", a.local))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success());
    assert!(a.get("/api/calendar").await["events"]
        .as_array()
        .unwrap()
        .is_empty());

    // Проекты и документы.
    let prj = a
        .post(
            "/api/projects",
            json!({ "name": "Ремонт", "description": "дача" }),
        )
        .await;
    let prj_id = prj["project_id"].as_str().unwrap().to_string();
    a.post(
        &format!("/api/projects/{prj_id}/docs"),
        json!({ "title": "Смета", "body": "100 руб" }),
    )
    .await;
    let docs = a.get(&format!("/api/projects/{prj_id}/docs")).await;
    assert_eq!(docs["docs"][0]["title"], "Смета");
    let (st, _) = a
        .post_status("/api/projects/prj_missing/docs", json!({ "title": "x" }))
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Медиа: внешний источник, позиция, плейлист.
    let m = a
        .post(
            "/api/media",
            json!({ "url": "https://example.org/v.mp4", "title": "Фильм" }),
        )
        .await;
    let mid = m["source_id"].as_str().unwrap().to_string();
    a.post(
        &format!("/api/media/{mid}/position"),
        json!({ "position": 123.5 }),
    )
    .await;
    assert_eq!(
        a.get(&format!("/api/media/{mid}/position")).await["position"],
        123.5
    );
    let (st, _) = a
        .post_status(
            &format!("/api/media/{mid}/position"),
            json!({ "position": -1 }),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let pl = a.post("/api/playlists", json!({ "name": "Вечер" })).await;
    let pl_id = pl["playlist_id"].as_str().unwrap().to_string();
    a.post(
        &format!("/api/playlists/{pl_id}/items"),
        json!({ "media_id": mid }),
    )
    .await;
    let full = a.get(&format!("/api/playlists/{pl_id}")).await;
    assert_eq!(full["items"][0]["media_id"], mid);
    assert_eq!(full["items"][0]["title"], "Фильм");
    let resp = a
        .client
        .delete(format!("{}/api/playlists/{pl_id}/items/{mid}", a.local))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success());
    assert!(a.get(&format!("/api/playlists/{pl_id}")).await["items"]
        .as_array()
        .unwrap()
        .is_empty());

    // Расписание бэкапов.
    let (st, _) = a
        .post_status("/api/backups/schedule", json!({ "interval_hours": 99999 }))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    a.post("/api/backups/schedule", json!({ "interval_hours": 24 }))
        .await;
    assert_eq!(a.get("/api/backups/schedule").await["interval_hours"], 24);
    a.post("/api/backups/schedule", json!({ "interval_hours": 0 }))
        .await;

    // Пакетный перенос: экспорт и повторный импорт дают дубликаты, а не ошибки.
    a.post(
        "/api/notes",
        json!({ "title": "Заметка для пакета", "body": "текст" }),
    )
    .await;
    let bundle = a.get("/api/bundle/export").await;
    let events = bundle["events"].as_array().unwrap().clone();
    assert!(!events.is_empty(), "bundle must contain events");
    let imported = a
        .post("/api/bundle/import", json!({ "events": events }))
        .await;
    assert_eq!(
        imported["errors"].as_array().unwrap().len(),
        0,
        "re-import must not error: {imported}"
    );
    assert_eq!(imported["accepted"], 0);
    assert_eq!(
        imported["duplicates"].as_u64().unwrap() as usize,
        events.len()
    );

    // Вычищенное событие без подписи из файла не занимает номер чужого устройства.
    let mut forged = events
        .iter()
        .max_by_key(|e| e["seq"].as_u64())
        .unwrap()
        .clone();
    forged["event_id"] = json!("forged-redacted-event");
    forged["device_id"] = events[0]["device_id"].clone();
    forged["seq"] = json!(
        events
            .iter()
            .filter(|e| e["device_id"] == forged["device_id"])
            .filter_map(|e| e["seq"].as_u64())
            .max()
            .unwrap()
            + 1
    );
    forged["entity_type"] = json!("message");
    forged["op"] = json!("create");
    forged["redacted"] = json!(true);
    forged["payload"] = json!({});
    forged["payload_hash"] = Value::Null;
    forged["sig2"] = Value::Null;
    let refused = a
        .post("/api/bundle/import", json!({ "events": [forged] }))
        .await;
    assert_eq!(refused["accepted"], 0, "{refused}");
    assert_eq!(refused["errors"].as_array().unwrap().len(), 1, "{refused}");

    // Поиск по сообщениям: пустой запрос — пустой результат, без ошибок.
    let found = a.get("/api/chats/search?q=").await;
    assert!(found["messages"].as_array().unwrap().is_empty());

    a.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn chunk_encryption_voice_attachments_notifications_policy_and_rate_limit() {
    let mut a = TestNode::start("Src").await;
    let b = TestNode::start("Dst").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;
    a.sync_all().await;
    b.sync_all().await;
    a.sync_all().await;

    // Чанки на диске зашифрованы сетевым ключом, а скачиваются открытым текстом.
    let bytes: Vec<u8> = (0..(CHUNK_SIZE + 777)).map(|i| (i % 199) as u8).collect();
    let uploaded: Value = a
        .client
        .post(format!(
            "{}/api/files?name=voice.webm&mime=audio/webm&share=true",
            a.local
        ))
        .body(bytes.clone())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let file_id = uploaded["file_id"].as_str().unwrap().to_string();
    let hash = uploaded["hash"].as_str().unwrap().to_string();
    let blob_dir = a.node.data_dir.join("blobs").join(&hash);
    assert!(
        blob_dir.join("enc").exists(),
        "encrypted marker must be written"
    );
    let raw_chunk = std::fs::read(blob_dir.join("0.chunk")).unwrap();
    assert_ne!(
        raw_chunk,
        bytes[..CHUNK_SIZE].to_vec(),
        "chunk on disk must not be plaintext"
    );
    assert_eq!(&raw_chunk[..4], b"FEN1", "chunk must carry FEN1 envelope");
    let downloaded = a
        .client
        .get(format!("{}/api/files/{file_id}/download", a.local))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(downloaded.as_ref(), bytes.as_slice());

    // Метаданные файла: теги, субтитры, постер.
    a.post(
        &format!("/api/files/{file_id}/meta"),
        json!({"tags": "голос,семья", "subtitles_url": "https://example.org/voice.vtt", "poster_url": "https://example.org/voice.jpg"}),
    )
    .await;
    let files = a.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .clone();
    let meta = files.iter().find(|f| f["file_id"] == file_id).unwrap();
    assert_eq!(meta["tags"], "голос,семья");
    assert_eq!(meta["subtitles_url"], "https://example.org/voice.vtt");
    assert_eq!(meta["poster_url"], "https://example.org/voice.jpg");
    assert_eq!(meta["storage"], "keep");

    // Копия на B, затем политика on_demand удаляет локальные чанки; файл снова дотягивается.
    a.sync_all().await;
    b.sync_all().await;
    let pull_path = format!("/api/files/{file_id}/pull");
    let pulled = b.post(&pull_path, json!({"peer_device_id": a.id()})).await;
    assert_eq!(pulled["complete"], true);
    let policy = b
        .post(
            &format!("/api/files/{file_id}/policy"),
            json!({"storage": "on_demand"}),
        )
        .await;
    assert_eq!(policy["dropped_chunks"], 2);
    let on_b = b.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .clone();
    let fb = on_b.iter().find(|f| f["file_id"] == file_id).unwrap();
    assert_eq!(fb["local_chunks"], 0);
    assert_eq!(fb["storage"], "on_demand");
    let (st, _) = b
        .post_status(
            &format!("/api/files/{file_id}/policy"),
            json!({"storage": "bogus"}),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let repulled = b.post(&pull_path, json!({"peer_device_id": a.id()})).await;
    assert_eq!(repulled["complete"], true);
    let again = b
        .client
        .get(format!("{}/api/files/{file_id}/download", b.local))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(again.as_ref(), bytes.as_slice());

    // Голосовое сообщение с вложением и attachment_kind.
    let chat = a.post("/api/chats", json!({"title": "Семья"})).await;
    let chat_id = chat["conversation_id"].as_str().unwrap().to_string();
    a.sync_all().await;
    a.post(
        &format!("/api/chats/{chat_id}/messages"),
        json!({"body": "", "attachment_hash": hash, "attachment_kind": "voice"}),
    )
    .await;
    a.sync_all().await;
    b.sync_all().await;
    let messages = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["attachment_kind"], "voice");
    assert_eq!(messages[0]["attachment_hash"], hash);

    // Входящее сообщение с другого устройства создаёт уведомление, которое можно прочитать.
    let notifs = b.get("/api/notifications").await;
    assert_eq!(notifs["unread"], 1);
    let first = &notifs["notifications"][0];
    assert_eq!(first["kind"], "message");
    assert_eq!(first["title"], "Src");
    assert_eq!(first["entity_id"], chat_id);
    let nid = first["notification_id"].as_str().unwrap().to_string();
    b.post(&format!("/api/notifications/{nid}/read"), json!({}))
        .await;
    assert_eq!(b.get("/api/notifications").await["unread"], 0);

    // Лимит скорости хранится в настройках.
    assert_eq!(a.get("/api/transfer/settings").await["rate_limit_kbps"], 0);
    a.post("/api/transfer/settings", json!({"rate_limit_kbps": 512}))
        .await;
    assert_eq!(
        a.get("/api/transfer/settings").await["rate_limit_kbps"],
        512
    );
    a.post("/api/transfer/settings", json!({"rate_limit_kbps": 0}))
        .await;
    assert_eq!(a.get("/api/transfer/settings").await["rate_limit_kbps"], 0);

    a.stop();
}

#[tokio::test]
async fn integrations_flags_entitlements_and_core_independence() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    let st = a.get("/api/integrations").await;
    assert_eq!(st["flags"]["ads"], false);
    assert_eq!(st["flags"]["analytics"], false);
    assert_eq!(st["flags"]["ai"], false);
    assert_eq!(st["ad_provider"], "none");
    assert_eq!(st["core_independent"], true);

    let on = a
        .post(
            "/api/integrations",
            json!({ "flag": "analytics", "enabled": true }),
        )
        .await;
    assert_eq!(on["flags"]["analytics"], true);
    assert_eq!(on["flags"]["ads"], false);

    let (st, _) = a
        .post_status(
            "/api/integrations",
            json!({ "flag": "unknown", "enabled": true }),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    a.post(
        "/api/entitlements",
        json!({ "subject": "acc_main", "kind": "ads_disabled" }),
    )
    .await;
    let list = a.get("/api/entitlements").await;
    assert_eq!(list["entitlements"][0]["subject"], "acc_main");
    assert_eq!(list["entitlements"][0]["kind"], "ads_disabled");
    assert_eq!(
        a.get("/api/integrations").await["entitlements"][0]["kind"],
        "ads_disabled"
    );
}

#[tokio::test]
async fn admin_panel_overview_ads_feedback_analytics_audit_and_roles() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    let ov = a.get("/api/admin/overview").await;
    assert_eq!(ov["role"], "owner");
    assert_eq!(ov["ads"]["global_enabled"], false);

    let r = a
        .post("/api/admin/ads/global", json!({ "enabled": true }))
        .await;
    assert_eq!(r["global_enabled"], true);
    assert_eq!(
        a.get("/api/admin/overview").await["ads"]["global_enabled"],
        true
    );

    a.post(
        "/api/admin/ads/exempt",
        json!({ "subject": "dev_x", "disabled": true }),
    )
    .await;
    assert_eq!(a.get("/api/admin/overview").await["ads"]["exemptions"], 1);

    let fb = a
        .post(
            "/api/feedback",
            json!({ "category": "bug", "body": "Не открывается фото" }),
        )
        .await;
    let id = fb["id"].as_str().unwrap().to_string();
    let list = a.get("/api/admin/feedback").await;
    assert_eq!(list["feedback"][0]["status"], "new");
    a.post(
        "/api/admin/feedback",
        json!({ "id": id, "reply": "Исправлено" }),
    )
    .await;
    let list = a.get("/api/admin/feedback").await;
    assert_eq!(list["feedback"][0]["status"], "answered");
    assert_eq!(list["feedback"][0]["reply"], "Исправлено");

    a.post("/api/analytics/events", json!({ "events": [ { "module": "chats" }, { "module": "secret" }, { "module": "files", "kind": "open" } ] })).await;
    assert_eq!(
        a.get("/api/admin/overview").await["analytics"]["events_total"],
        2
    );
    assert_eq!(a.get("/api/admin/analytics").await["suppressed"], true);

    let g = a
        .post("/api/admin/groups", json!({ "name": "Семья" }))
        .await;
    assert!(g["group_id"].as_str().unwrap().starts_with("grp_"));

    let audit = a.get("/api/admin/audit").await;
    assert!(audit["audit"].as_array().unwrap().len() >= 3);

    // Support: просмотр и обращения можно, реклама и настройки — нельзя.
    a.post(
        "/api/admin/settings",
        json!({ "role": "support", "maintenance_message": "Работы" }),
    )
    .await;
    assert_eq!(a.get("/api/admin/settings").await["role"], "support");
    assert_eq!(
        a.get("/api/admin/settings").await["maintenance_message"],
        "Работы"
    );
    let (st, _) = a
        .post_status("/api/admin/ads/global", json!({ "enabled": false }))
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    a.post(
        "/api/admin/feedback",
        json!({ "id": id, "status": "closed" }),
    )
    .await;
    assert_eq!(
        a.get("/api/admin/feedback").await["feedback"][0]["status"],
        "closed"
    );
}

#[tokio::test]
async fn analytics_regions_families_and_ad_stats() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    let r = a
        .post(
            "/api/analytics/region",
            json!({ "country": "ru", "region": "Крым" }),
        )
        .await;
    assert_eq!(r["country"], "RU");
    assert_eq!(a.get("/api/analytics/region").await["region"], "Крым");
    let (st, _) = a
        .post_status("/api/analytics/region", json!({ "country": "RUS" }))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let g = a
        .post("/api/admin/groups", json!({ "name": "Семья" }))
        .await;
    assert!(g["group_id"].as_str().unwrap().starts_with("grp_"));

    a.post(
        "/api/ads/events",
        json!({ "campaign_id": "cmp1", "kind": "impression" }),
    )
    .await;
    a.post(
        "/api/ads/events",
        json!({ "campaign_id": "cmp1", "kind": "impression" }),
    )
    .await;
    a.post(
        "/api/ads/events",
        json!({ "campaign_id": "cmp1", "kind": "click" }),
    )
    .await;
    let (st, _) = a
        .post_status(
            "/api/ads/events",
            json!({ "campaign_id": "cmp1", "kind": "other" }),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Порог приватности: при малом числе устройств срезы скрыты, группы видны.
    let an = a.get("/api/admin/analytics").await;
    assert_eq!(an["suppressed"], true);
    assert_eq!(an["regions"].as_array().unwrap().len(), 0);
    assert_eq!(an["ads"], serde_json::Value::Null);
    assert_eq!(an["families"]["groups_total"], 1);
    assert_eq!(an["families"]["groups"][0]["name"], "Семья");
    assert!(an["families"]["devices_total"].as_i64().unwrap() >= 1);
}

#[tokio::test]
async fn plugin_registry_resolve_install_remove() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    // Каталог отдаёт костяк плагинов, все без опубликованного файла — «запланированы».
    let list = a.get("/api/plugins").await;
    let items = list["plugins"].as_array().unwrap();
    assert!(items.len() >= 3);
    let ffmpeg = items
        .iter()
        .find(|p| p["id"] == "codec-ffmpeg")
        .unwrap()
        .clone();
    assert_eq!(ffmpeg["status"], "planned");
    assert!(ffmpeg["exts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "mkv"));

    // Установка без опубликованного файла запрещена.
    let (st, _) = a
        .post_status("/api/plugins/install", json!({ "id": "codec-ffmpeg" }))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // resolve: нативные форматы — без плагина, mkv/heic — указывают на компонент.
    let native = a.get("/api/plugins/resolve?name=video.mp4").await;
    assert_eq!(native["native"], true);
    assert_eq!(native["plugin"], serde_json::Value::Null);
    let mkv = a.get("/api/plugins/resolve?name=film.mkv").await;
    assert_eq!(mkv["native"], false);
    assert_eq!(mkv["plugin"]["id"], "codec-ffmpeg");
    assert_eq!(mkv["plugin"]["status"], "planned");
    let heic = a.get("/api/plugins/resolve?ext=heic").await;
    assert_eq!(heic["plugin"]["id"], "photo-heic");

    // Поддельный id и невалидный id отклоняются одинаково.
    let (st, _) = a
        .post_status("/api/plugins/install", json!({ "id": "../etc" }))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = a
        .post_status("/api/plugins/install", json!({ "id": "no-such" }))
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Удаление неустановленного компонента — ок (идемпотентно).
    a.delete("/api/plugins/codec-ffmpeg").await;
}

#[tokio::test]
async fn local_media_without_absolute_paths_supports_range_and_cleanup() {
    let a = TestNode::start("A").await;
    let media_dir = tempfile::tempdir().unwrap();
    let clip = media_dir.path().join("Клип 01.mp4");
    let bytes: Vec<u8> = (0..3000usize).map(|i| (i % 251) as u8).collect();
    std::fs::write(&clip, &bytes).unwrap();
    let missing = media_dir.path().join("gone.mp3");

    let clip_path = clip.to_string_lossy().to_string();
    let missing_path = missing.to_string_lossy().to_string();
    let clip_id = format!("lm-{}", &crypto::sha256_hex(clip_path.as_bytes())[..16]);
    let missing_id = format!("lm-{}", &crypto::sha256_hex(missing_path.as_bytes())[..16]);
    {
        let conn = a.node.db.lock().unwrap();
        for (id, title, path, kind) in [
            (&clip_id, "Клип 01.mp4", &clip_path, "video"),
            (&missing_id, "gone.mp3", &missing_path, "audio"),
        ] {
            conn.execute(
                "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, ?2, ?3, ?4, ?5, 0, '2026-12-19T00:00:00Z')",
                rusqlite::params![id, title, path, kind, bytes.len() as i64],
            )
            .unwrap();
        }
    }

    // Список не раскрывает абсолютные пути, но отдаёт ссылки на поток и скачивание.
    let list = a.get("/api/media/local").await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.get("path").is_none()));
    assert!(items.iter().all(|i| i["stream_url"]
        .as_str()
        .unwrap()
        .starts_with("/api/media/local/lm-")));

    // Фоновый скан по умолчанию не запущен.
    let status = a.get("/api/media/local/scan/status").await;
    assert_eq!(status["running"], false);
    assert_eq!(status["phase"], "idle");

    // Поток с Range: 206, длина куска и Content-Disposition в UTF-8 без падений парсинга заголовка.
    let stream_url = format!("{}/api/media/local/{clip_id}/stream", a.local);
    let full = a.client.get(&stream_url).send().await.unwrap();
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(full.headers()["content-type"], "video/mp4");
    assert_eq!(full.headers()["accept-ranges"], "bytes");
    let disposition = full.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        disposition.contains("filename*=UTF-8''%D0%9A%D0%BB%D0%B8%D0%BF%2001.mp4"),
        "{disposition}"
    );
    assert_eq!(full.bytes().await.unwrap().len(), 3000);

    let part = a
        .client
        .get(&stream_url)
        .header("range", "bytes=100-109")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], "bytes 100-109/3000");
    assert_eq!(part.bytes().await.unwrap().as_ref(), &bytes[100..110]);

    let bad = a
        .client
        .get(&stream_url)
        .header("range", "bytes=9000-9100")
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(bad.headers()["content-range"], "bytes */3000");

    // Запись без файла на диске — 404.
    let dead = a
        .client
        .get(format!("{}/api/media/local/{missing_id}/stream", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(dead.status(), StatusCode::NOT_FOUND);

    // «Очистить недоступные» удаляет только мёртвую запись.
    let cleaned = a.post("/api/media/local/cleanup", json!({})).await;
    assert_eq!(cleaned["checked"], 2);
    assert_eq!(cleaned["removed"], 1);
    let left = a.get("/api/media/local").await;
    let left_items = left["items"].as_array().unwrap();
    assert_eq!(left_items.len(), 1);
    assert_eq!(left_items[0]["id"], clip_id);
}

#[tokio::test]
async fn platform_endpoint_reports_capabilities() {
    let a = TestNode::start("A").await;
    let info = a.get("/api/platform").await;
    assert!(info["os"].is_string());
    assert!(info["arch"].is_string());
    assert_eq!(info["capabilities"]["fs_provider"], true);
    assert_eq!(info["capabilities"]["media_index"], true);
    assert_eq!(info["capabilities"]["local_media_stream"], true);
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn role_policy_signed_and_block_log() {
    let a = TestNode::start("A").await;
    // Пока политики нет — устройство взрослое без ограничений (решение владельца).
    let initial = a.get("/api/roles/policy").await;
    assert_eq!(initial["state"], "not_configured");
    assert_eq!(initial["configured"], false);
    assert_eq!(initial["policy"]["role"], "adult");
    // Новое устройство видит экраны положения и помощи с ОС без ошибок доступа.
    assert!(a.get("/api/location").await["items"].is_array());

    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    let saved = a
        .put(
            "/api/roles/policy",
            json!({"role": "child", "restrictions": {"allow_settings": false, "blocked_paths": ["D:/Games"]}}),
        )
        .await;
    assert_eq!(saved["state"], "policy_ok");
    assert_eq!(saved["policy"]["role"], "child");
    assert_eq!(saved["policy"]["restrictions"]["allow_settings"], false);
    assert!(!saved["signature"].as_str().unwrap().is_empty());

    let loaded = a.get("/api/roles/policy").await;
    assert_eq!(loaded["configured"], true);
    assert_eq!(loaded["valid"], true);

    let bad = a
        .client
        .put(format!("{}/api/roles/policy", a.local))
        .header("x-dpp-token", &a.token)
        .json(&json!({"role": "admin"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    // Блокировка по пути уважает канонизацию и симлинки на уровне модуля roles.
    let logged = a
        .post(
            "/api/roles/blocks",
            json!({"actor": "child", "action": "open", "target": "D:/Games", "reason": "policy"}),
        )
        .await;
    assert_eq!(logged["logged"], true);
    let blocks = a.get("/api/roles/blocks").await;
    let items = blocks["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["actor"], "child");
    assert_eq!(items[0]["action"], "open");

    // Подмена подписи в базе переводит узел в режим «политика не получена».
    a.node
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE role_policy SET signature = 'tampered' WHERE id = 1",
            [],
        )
        .unwrap();
    let tampered = a.get("/api/roles/policy").await;
    assert_eq!(tampered["valid"], false);
    assert_eq!(tampered["state"], "policy_not_received");
    assert_eq!(tampered["policy"]["role"], "child");
}

#[tokio::test]
async fn backup_diagnostics_verified_backup_and_transfer_guide() {
    let a = TestNode::start("A").await;
    let diag = a.get("/api/backups/diagnostics").await;
    assert_eq!(diag["healthy"], true);
    assert_eq!(diag["integrity"], "ok");
    assert!(diag["files"].is_number());

    // Ручная копия создаётся и сразу проверяется.
    let created = a
        .client
        .post(format!("{}/api/backups", a.local))
        .header("x-dpp-token", &a.token)
        .body("")
        .send()
        .await
        .unwrap();
    assert!(created.status().is_success());
    let created: Value = created.json().await.unwrap();
    let backup_id = created["backup_id"].as_str().unwrap().to_string();
    let verified = a
        .post(&format!("/api/backups/{backup_id}/verify"), json!({}))
        .await;
    assert!(verified["ok"].as_bool().unwrap_or(true));

    // Здоровая база: ремонт не требуется.
    let repair = a.post("/api/backups/repair", json!({})).await;
    assert_eq!(repair["repaired"], false);
    assert_eq!(repair["healthy"], true);

    // Мастер переноса экспортирует проверенную копию и отдаёт шаги.
    let guide = a.post("/api/transfer/guide", json!({})).await;
    let steps = guide["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 5);
    assert_eq!(steps[0], "export");
    assert_eq!(steps[4], "verify");
    let export_id = guide["backup_id"].as_str().unwrap().to_string();
    let after = a.get("/api/backups/diagnostics").await;
    assert!(after["backups"].as_i64().unwrap() >= 2);
    assert_eq!(after["latest_backup"]["note"], "transfer");
    assert!(!export_id.is_empty());
}

#[tokio::test]
async fn notification_rules_and_dashboard_layouts() {
    let a = TestNode::start("A").await;
    let rules = a.get("/api/notifications/rules").await;
    assert_eq!(rules["mode"], "all");

    // Режим «без звука» подавляет доставку.
    let saved = a
        .put("/api/notifications/rules", json!({"mode": "silent"}))
        .await;
    assert_eq!(saved["mode"], "silent");
    let suppressed = a
        .post(
            "/api/notifications/emit",
            json!({"kind": "messages", "title": "Привет"}),
        )
        .await;
    assert_eq!(suppressed["delivered"], false);

    // В режиме «важные» сообщения доставляются, файлы — нет.
    a.put("/api/notifications/rules", json!({"mode": "important"}))
        .await;
    let msg = a
        .post(
            "/api/notifications/emit",
            json!({"kind": "messages", "title": "Привет", "body": "Текст"}),
        )
        .await;
    assert_eq!(msg["delivered"], true);
    let file = a
        .post(
            "/api/notifications/emit",
            json!({"kind": "files", "title": "Файл"}),
        )
        .await;
    assert_eq!(file["delivered"], false);
    let list = a.get("/api/notifications").await;
    assert_eq!(list["unread"], 1);
    assert_eq!(list["notifications"][0]["title"], "Привет");

    // Неверный режим — 400.
    let bad = a
        .client
        .put(format!("{}/api/notifications/rules", a.local))
        .header("x-dpp-token", &a.token)
        .json(&json!({"mode": "loud"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    // Каталог виджетов и раскладка по устройству/роли.
    let layouts = a.get("/api/dashboard/layouts").await;
    assert!(!layouts["catalog"].as_array().unwrap().is_empty());
    assert_eq!(layouts["layouts"].as_array().unwrap().len(), 0);
    let saved = a
        .put(
            "/api/dashboard/layouts",
            json!({"scope": "device-xyz", "role": "child", "widgets": [{"id": "messages", "col": 0, "row": 0, "w": 6, "h": 3}]}),
        )
        .await;
    assert_eq!(saved["scope"], "device-xyz");
    let after = a.get("/api/dashboard/layouts").await;
    assert_eq!(after["layouts"].as_array().unwrap().len(), 1);
    assert_eq!(after["layouts"][0]["layout"]["widgets"][0]["w"], 6);

    let bad_layout = a
        .client
        .put(format!("{}/api/dashboard/layouts", a.local))
        .header("x-dpp-token", &a.token)
        .json(&json!({"widgets": [{"id": "messages", "w": 1, "h": 1}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_layout.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn knock_limit_autoblocks_and_manual_unblock() {
    let a = TestNode::start("A").await;
    let limit = a.get("/api/security/knock-limit").await;
    assert_eq!(limit["max_knock_attempts"], 5);
    let saved = a
        .put(
            "/api/security/knock-limit",
            json!({"max_knock_attempts": 3}),
        )
        .await;
    assert_eq!(saved["max_knock_attempts"], 3);
    let bad_limit = a
        .client
        .put(format!("{}/api/security/knock-limit", a.local))
        .header("x-dpp-token", &a.token)
        .json(&json!({"max_knock_attempts": 0}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_limit.status(), StatusCode::BAD_REQUEST);

    // Первые две попытки разрешены, третья блокирует источник.
    for expected_attempt in 1..=2 {
        let r = a
            .post(
                "/api/security/knocks",
                json!({"source": "192.168.0.50", "action": "connect"}),
            )
            .await;
        assert_eq!(r["blocked"], false);
        assert_eq!(r["attempts"], expected_attempt);
    }
    let third = a
        .post(
            "/api/security/knocks",
            json!({"source": "192.168.0.50", "action": "connect"}),
        )
        .await;
    assert_eq!(third["blocked"], true);
    let fourth = a
        .post(
            "/api/security/knocks",
            json!({"source": "192.168.0.50", "action": "connect"}),
        )
        .await;
    assert_eq!(fourth["blacklisted"], true);

    let list = a.get("/api/security/blacklist").await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["source"], "192.168.0.50");
    assert!(items[0]["reason"].as_str().unwrap().contains("knock limit"));
    let knocks = a.get("/api/security/knocks").await;
    assert_eq!(knocks["items"].as_array().unwrap().len(), 3);

    // Ручное снятие блока.
    let removed = a.delete("/api/security/blacklist/192.168.0.50").await;
    assert_eq!(removed["removed"], true);
    let after = a.get("/api/security/blacklist").await;
    assert_eq!(after["items"].as_array().unwrap().len(), 0);

    // Ручное добавление с причиной и отказ на пустой источник.
    a.post(
        "/api/security/blacklist",
        json!({"source": "spammer", "reason": "Отклонить запрос"}),
    )
    .await;
    let manual = a.get("/api/security/blacklist").await;
    assert_eq!(manual["items"][0]["source"], "spammer");
    assert_eq!(manual["items"][0]["reason"], "Отклонить запрос");
    let empty = a
        .client
        .post(format!("{}/api/security/knocks", a.local))
        .header("x-dpp-token", &a.token)
        .json(&json!({"source": "  "}))
        .send()
        .await
        .unwrap();
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn tls_self_signed_cert_persists_and_handshake_works() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let a = TestNode::start("A").await;
    let status = a.get("/api/security/tls").await;
    assert_eq!(status["enabled"], true);
    let (code, _) = a
        .post_status("/api/security/tls", json!({"enabled": false}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "TLS cannot be turned off");
    let fingerprint = status["fingerprint"].as_str().unwrap().to_string();
    assert!(fingerprint.len() >= 32);
    assert!(status["cert_pem"]
        .as_str()
        .unwrap()
        .contains("BEGIN CERTIFICATE"));
    assert!(!status.to_string().contains("PRIVATE KEY"));

    // Включение сохраняет тот же сертификат (ключи на диске переиспользуются).
    let enabled = a.post("/api/security/tls", json!({"enabled": true})).await;
    assert_eq!(enabled["enabled"], true);
    assert_eq!(enabled["fingerprint"], fingerprint);
    let again = a.get("/api/security/tls").await;
    assert_eq!(again["fingerprint"], fingerprint);

    // Реальное TLS-рукопожатие: сервер узла и клиентский конфиг приложения.
    let server_cfg = dpp::tls::server_config(&a.node).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(server_cfg);
        let mut tls = acceptor.accept(stream).await.unwrap();
        let mut buf = [0u8; 5];
        tls.read_exact(&mut buf).await.unwrap();
        tls.write_all(b"pong!").await.unwrap();
        tls.flush().await.unwrap();
    });
    let stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let connector = tokio_rustls::TlsConnector::from(dpp::tls::client_config().unwrap());
    let server_name =
        rustls::pki_types::ServerName::try_from("multistation.test".to_string()).unwrap();
    let mut client = connector.connect(server_name, stream).await.unwrap();
    client.write_all(b"ping!").await.unwrap();
    let mut reply = [0u8; 5];
    client.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"pong!");
    server.await.unwrap();
}

#[tokio::test]
async fn location_sharing_consent_history_places_and_find() {
    let a = TestNode::start("A").await;
    let device_id = a.node.identity().device_id.clone();

    // Устройство, которому родитель назначил детскую роль: нужно согласие родителя, просмотр закрыт.
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    let status = a.get("/api/location/share").await;
    assert_eq!(status["role"], "child");
    assert_eq!(status["enabled"], false);
    let (code, _) = a
        .post_status(
            "/api/location/share",
            json!({"enabled": true, "consent": true}),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN, "child needs guardian consent");
    let child_list = a
        .client
        .get(format!("{}/api/location", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(
        child_list.status(),
        StatusCode::FORBIDDEN,
        "child cannot view location"
    );

    // Взрослая роль: без TLS включить передачу нельзя.
    a.put("/api/roles/policy", json!({"role": "adult"})).await;
    let (code, _) = a
        .post_status("/api/location/share", json!({"enabled": true}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "owner consent is required");

    let share = a
        .post(
            "/api/location/share",
            json!({"enabled": true, "consent": true}),
        )
        .await;
    assert_eq!(share["enabled"], true);
    assert_eq!(share["consent_by"], "owner");

    // История по умолчанию выключена: хранится только последняя точка.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let first = a
        .post(
            "/api/location/report",
            json!({"lat": 50.4547, "lon": 30.5234, "accuracy_m": 12.0, "recorded_at": now - 4000}),
        )
        .await;
    assert_eq!(first["stored"], true);
    assert_eq!(first["cell"], "50.45,30.52");
    assert_eq!(first["history"], "off");
    let second = a
        .post(
            "/api/location/report",
            json!({"lat": 50.4549, "lon": 30.5236}),
        )
        .await;
    assert_eq!(second["stored"], true);
    let hist = a
        .get(&format!("/api/location/history?device_id={device_id}"))
        .await;
    assert_eq!(hist["history"], "off");
    assert!(
        hist["items"].as_array().unwrap().is_empty(),
        "history is off"
    );

    // Включаем историю за неделю: две точки, возврат в ту же ячейку — второе посещение.
    let set = a
        .put("/api/location/settings", json!({"history": "week"}))
        .await;
    assert_eq!(set["history"], "week");
    a.post(
        "/api/location/report",
        json!({"lat": 50.4547, "lon": 30.5234, "recorded_at": now - 4000}),
    )
    .await;
    a.post(
        "/api/location/report",
        json!({"lat": 50.4549, "lon": 30.5236}),
    )
    .await;
    let hist = a
        .get(&format!("/api/location/history?device_id={device_id}"))
        .await;
    assert_eq!(hist["history"], "week");
    assert_eq!(
        hist["items"].as_array().unwrap().len(),
        3,
        "latest kept while history was off plus two new"
    );
    let places = a
        .get(&format!("/api/location/places?device_id={device_id}"))
        .await;
    let items = places["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["visits"], 2, "second visit after gap");

    // Найти устройство: запрос отмечается, приходит последняя точка, следующий отчёт снимает запрос.
    let found = a
        .post("/api/location/find", json!({"device_id": device_id}))
        .await;
    assert_eq!(found["requested"], true);
    assert_eq!(found["point"]["lat"], 50.4549);
    let latest = a.get("/api/location").await;
    assert_eq!(latest["items"][0]["device_id"], device_id);
    assert_eq!(latest["items"][0]["find_requested"], true);
    a.post(
        "/api/location/report",
        json!({"lat": 50.4548, "lon": 30.5235}),
    )
    .await;
    let latest = a.get("/api/location").await;
    assert_eq!(latest["items"][0]["find_requested"], false);

    // Координаты не попадают в журнал событий.
    let events = a.get("/api/events").await;
    let events_text = events.to_string();
    assert!(
        !events_text.contains("50.45"),
        "coordinates must not be written to events"
    );

    // Выключение передачи удаляет точки.
    let off = a
        .post("/api/location/share", json!({"enabled": false}))
        .await;
    assert_eq!(off["enabled"], false);
    let latest = a.get("/api/location").await;
    assert!(latest["items"].as_array().unwrap().is_empty());
    let hist = a
        .get(&format!("/api/location/history?device_id={device_id}"))
        .await;
    assert!(hist["items"].as_array().unwrap().is_empty());

    // Ошибки валидации.
    a.post(
        "/api/location/share",
        json!({"enabled": true, "consent": true}),
    )
    .await;
    let (code, _) = a
        .post_status("/api/location/report", json!({"lat": 120.0, "lon": 30.0}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (code, _) = a
        .post_status("/api/location/find", json!({"device_id": "unknown"}))
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    let (code, _) = a.post_status("/api/location/settings", json!({})).await;
    assert_eq!(code, StatusCode::METHOD_NOT_ALLOWED);
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => format!("%{:02X}", c as u32),
        })
        .collect()
}

struct FakeOps {
    regs: std::sync::Mutex<
        std::collections::HashMap<(String, String, String), dpp::syshelp::RegValue>,
    >,
    cmds: std::sync::Mutex<Vec<String>>,
    power: std::sync::Mutex<dpp::syshelp::PowerReading>,
    elevated: std::sync::atomic::AtomicBool,
    writes: std::sync::atomic::AtomicUsize,
    /// Имена значений реестра, чтение которых «падает» (нет доступа).
    fail_read: std::sync::Mutex<Vec<String>>,
    /// Имена значений реестра, запись которых «падает».
    fail_write: std::sync::Mutex<Vec<String>>,
    services: std::sync::Mutex<std::collections::HashMap<String, dpp::syshelp::ServiceInfo>>,
    hibernate: std::sync::Mutex<bool>,
}

impl FakeOps {
    fn new(power: dpp::syshelp::PowerReading) -> Self {
        Self {
            regs: std::sync::Mutex::new(std::collections::HashMap::new()),
            cmds: std::sync::Mutex::new(Vec::new()),
            power: std::sync::Mutex::new(power),
            elevated: std::sync::atomic::AtomicBool::new(true),
            writes: std::sync::atomic::AtomicUsize::new(0),
            fail_read: std::sync::Mutex::new(Vec::new()),
            fail_write: std::sync::Mutex::new(Vec::new()),
            services: std::sync::Mutex::new(std::collections::HashMap::new()),
            hibernate: std::sync::Mutex::new(true),
        }
    }
    fn set_elevated(&self, v: bool) {
        self.elevated.store(v, std::sync::atomic::Ordering::SeqCst);
    }
    fn set_reg(&self, hive: &str, path: &str, name: &str, value: &str) {
        self.set_reg_typed(
            hive,
            path,
            name,
            dpp::syshelp::RegValue::new(dpp::syshelp::RegKind::Dword, value),
        );
    }
    fn set_reg_typed(&self, hive: &str, path: &str, name: &str, value: dpp::syshelp::RegValue) {
        self.regs.lock().unwrap().insert(
            (hive.to_string(), path.to_string(), name.to_string()),
            value,
        );
    }
    fn reg_value(&self, hive: &str, path: &str, name: &str) -> Option<dpp::syshelp::RegValue> {
        self.regs
            .lock()
            .unwrap()
            .get(&(hive.to_string(), path.to_string(), name.to_string()))
            .cloned()
    }
    fn reg(&self, hive: &str, path: &str, name: &str) -> Option<String> {
        self.reg_value(hive, path, name).map(|v| v.data)
    }
    fn set_service(&self, name: &str, start: dpp::syshelp::ServiceStart, running: bool) {
        self.services.lock().unwrap().insert(
            name.to_string(),
            dpp::syshelp::ServiceInfo { start, running },
        );
    }
    fn service(&self, name: &str) -> dpp::syshelp::ServiceInfo {
        *self.services.lock().unwrap().get(name).expect("service")
    }
}

impl dpp::syshelp::SystemOps for FakeOps {
    fn is_windows(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        self.elevated.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn read_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<dpp::syshelp::RegValue>, String> {
        if self.fail_read.lock().unwrap().iter().any(|n| n == name) {
            return Err(format!("нет доступа к {name}"));
        }
        Ok(self.reg_value(hive, path, name))
    }
    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&dpp::syshelp::RegValue>,
    ) -> Result<(), String> {
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.fail_write.lock().unwrap().iter().any(|n| n == name) {
            return Err(format!("запись {name} не удалась"));
        }
        let key = (hive.to_string(), path.to_string(), name.to_string());
        let mut regs = self.regs.lock().unwrap();
        match value {
            Some(v) => {
                regs.insert(key, v.clone());
            }
            None => {
                regs.remove(&key);
            }
        }
        Ok(())
    }
    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        self.cmds.lock().unwrap().push(argv.join(" "));
        let mut services = self.services.lock().unwrap();
        match argv {
            ["sc.exe", "config", name, "start=", mode] => {
                let svc = services.get_mut(*name).ok_or("service not found")?;
                svc.start = match *mode {
                    "auto" => dpp::syshelp::ServiceStart::Auto,
                    "delayed-auto" => dpp::syshelp::ServiceStart::AutoDelayed,
                    "demand" => dpp::syshelp::ServiceStart::Demand,
                    "disabled" => dpp::syshelp::ServiceStart::Disabled,
                    other => return Err(format!("bad start type {other}")),
                };
            }
            ["sc.exe", "stop", name] => {
                services.get_mut(*name).ok_or("service not found")?.running = false
            }
            ["sc.exe", "start", name] => {
                services.get_mut(*name).ok_or("service not found")?.running = true
            }
            ["powercfg.exe", "/h", mode] => *self.hibernate.lock().unwrap() = *mode == "on",
            _ => {}
        }
        Ok(())
    }
    fn service_info(&self, name: &str) -> Result<dpp::syshelp::ServiceInfo, String> {
        self.services
            .lock()
            .unwrap()
            .get(name)
            .copied()
            .ok_or_else(|| format!("служба {name} не найдена"))
    }
    fn hibernate_enabled(&self) -> Result<bool, String> {
        Ok(*self.hibernate.lock().unwrap())
    }
    fn battery(&self) -> dpp::syshelp::PowerReading {
        self.power.lock().unwrap().clone()
    }
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        Ok(vec![(
            "Видеоадаптер".to_string(),
            "PCI\\VEN_1234".to_string(),
            "Error".to_string(),
        )])
    }
}

#[tokio::test]
async fn syshelp_tweaks_power_journal_rollback_and_disk() {
    use dpp::syshelp::{self, PowerReading, Risk};

    let a = TestNode::start("A").await;
    // Свежий узел без политики — взрослый: раздел открыт.
    let open = a
        .client
        .get(format!("{}/api/syshelp/catalog", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(open.status(), StatusCode::OK);
    // Раздел закрыт в детском профиле.
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    let resp = a
        .client
        .get(format!("{}/api/syshelp/catalog", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    a.put("/api/roles/policy", json!({"role": "adult"})).await;

    let catalog = a.get("/api/syshelp/catalog").await;
    let tweaks = catalog["tweaks"].as_array().unwrap();
    assert!(tweaks.len() >= 8);
    assert!(tweaks
        .iter()
        .all(|t| t["reversible"] == true && t["risk_note"].as_str().unwrap().len() > 5));
    assert!(!catalog["package_privacy"].as_array().unwrap().is_empty());

    // Произвольная команда вместо id каталога отклоняется.
    let (code, _) = a
        .post_status("/api/syshelp/tweaks/apply", json!({"id": "del /f /q C:\\"}))
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    let ac = PowerReading {
        source: "ac".to_string(),
        percent: Some(80.0),
        health_percent: Some(100.0),
        ..Default::default()
    };
    let ops = FakeOps::new(ac);
    ops.set_reg(
        "HKCU",
        r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "ContentDeliveryAllowed",
        "1",
    );

    // Применение сохраняет прежнее значение в журнале, откат его возвращает.
    let applied =
        syshelp::apply_tweak(&a.node, &ops, "disable_consumer_features", false, None).unwrap();
    assert_eq!(applied["applied"], true);
    assert_eq!(
        ops.reg(
            "HKCU",
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "ContentDeliveryAllowed"
        )
        .as_deref(),
        Some("0")
    );
    let journal = a.get("/api/syshelp/journal").await;
    assert_eq!(journal["items"][0]["action"], "apply");
    assert_eq!(journal["items"][0]["before_value"], "dword:1");
    assert_eq!(journal["applied"].as_array().unwrap().len(), 1);

    let rolled =
        syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap();
    assert_eq!(rolled["rolled_back"], true);
    assert_eq!(
        ops.reg(
            "HKCU",
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "ContentDeliveryAllowed"
        )
        .as_deref(),
        Some("1")
    );
    // Повторный откат неприменённого твика — ошибка 400.
    let err =
        syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);

    // Значения не было до применения — откат удаляет его.
    let _ = syshelp::apply_tweak(&a.node, &ops, "disable_ads_id", false, None).unwrap();
    let _ = syshelp::rollback_tweak(&a.node, &ops, "disable_ads_id", false).unwrap();
    assert_eq!(
        ops.reg(
            "HKCU",
            r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            "Enabled"
        ),
        None
    );

    // Высокий риск на батарее: блок, пока нет подтверждения.
    *ops.power.lock().unwrap() = PowerReading {
        source: "battery".to_string(),
        percent: Some(95.0),
        health_percent: Some(100.0),
        ..Default::default()
    };
    let err = syshelp::apply_tweak(&a.node, &ops, "disable_hibernation", false, None).unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(
        ops.cmds.lock().unwrap().is_empty(),
        "command must not run when blocked"
    );
    let ok = syshelp::apply_tweak(&a.node, &ops, "disable_hibernation", true, None).unwrap();
    assert_eq!(ok["applied"], true);
    assert!(ops
        .cmds
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.contains("powercfg.exe /h off")));
    let _ = syshelp::rollback_tweak(&a.node, &ops, "disable_hibernation", true).unwrap();
    assert!(ops
        .cmds
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.contains("powercfg.exe /h on")));

    // Изношенная батарея (>40%): даже средний риск блокируется без подтверждения.
    *ops.power.lock().unwrap() = PowerReading {
        source: "battery".to_string(),
        percent: Some(90.0),
        health_percent: Some(50.0),
        ..Default::default()
    };
    let err =
        syshelp::apply_tweak(&a.node, &ops, "disable_telemetry_policy", false, None).unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    let ok = syshelp::apply_tweak(&a.node, &ops, "disable_telemetry_policy", true, None).unwrap();
    assert_eq!(ok["applied"], true);
    let _ = syshelp::rollback_tweak(&a.node, &ops, "disable_telemetry_policy", true).unwrap();

    // Пакет «слабый ПК» на батарее требует подтверждения; на сети применяется и откатывается одной сессией.
    let err = syshelp::apply_package(&a.node, &ops, false).unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    *ops.power.lock().unwrap() = PowerReading {
        source: "ac".to_string(),
        percent: Some(80.0),
        health_percent: Some(100.0),
        ..Default::default()
    };
    let pkg = syshelp::apply_package(&a.node, &ops, false).unwrap();
    let session = pkg["session_id"].as_str().unwrap().to_string();
    assert_eq!(
        pkg["applied"].as_array().unwrap().len(),
        syshelp::privacy_package().len()
    );
    let back = syshelp::rollback_session(&a.node, &ops, &session, false).unwrap();
    assert_eq!(
        back["rolled_back"].as_array().unwrap().len(),
        syshelp::privacy_package().len()
    );
    assert_eq!(
        ops.reg(
            "HKCU",
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "ContentDeliveryAllowed"
        )
        .as_deref(),
        Some("1"),
        "rollback restores original values after package"
    );

    // Правила фоновых задач и предупреждение на батарее.
    let low = PowerReading {
        source: "battery".to_string(),
        percent: Some(28.0),
        health_percent: Some(100.0),
        ..Default::default()
    };
    assert!(!syshelp::background_allowed(&low, 30));
    assert!(syshelp::background_allowed(&low, 20));
    assert!(matches!(
        syshelp::check_power(Risk::Medium, 60, &low, false),
        syshelp::PowerDecision::Warn(_)
    ));

    // Настройки порога батареи через API.
    let s = a
        .put("/api/syshelp/settings", json!({"battery_threshold": 45}))
        .await;
    assert_eq!(s["battery_threshold"], 45);
    let (code, _) = a.post_status("/api/syshelp/settings", json!({})).await;
    assert_eq!(code, StatusCode::METHOD_NOT_ALLOWED);

    // Снимок на батарее ниже порога не запускается без force.
    *ops.power.lock().unwrap() = low.clone();
    let tmp = std::env::temp_dir().join(format!("dpp-syshelp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let err = syshelp::snapshot_with_battery_check(&a.node, &ops, &tmp, false).unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    let snap = syshelp::snapshot_with_battery_check(&a.node, &ops, &tmp, true).unwrap();
    assert_eq!(snap["files"], 0);

    // Анализ диска: крупные файлы и дубли (только карточки, файлы не трогаются).
    std::fs::write(tmp.join("big.bin"), vec![7u8; 4096]).unwrap();
    std::fs::write(tmp.join("dup1.bin"), vec![1u8; 2048]).unwrap();
    std::fs::write(tmp.join("dup2.bin"), vec![1u8; 2048]).unwrap();
    std::fs::write(tmp.join("small.txt"), b"hi").unwrap();
    let entries = syshelp::scan_disk(&tmp, 100).unwrap();
    assert_eq!(entries.len(), 4);
    let dups = syshelp::duplicates(&entries, 1024, 10);
    assert_eq!(dups.len(), 1);
    assert_eq!(dups[0]["wasted"], 2048);
    assert_eq!(dups[0]["files"].as_array().unwrap().len(), 2);
    let recs = syshelp::recommendations(&entries, 1024, 10);
    assert!(recs.iter().any(|r| r["action"] == "deduplicate"));
    assert!(recs.iter().any(|r| r["action"] == "move_or_delete"));

    // Вкладки «Новые» и «Выросли»: старый снимок неделю назад, новый сейчас.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let old_dir = tmp.join("old");
    std::fs::create_dir_all(&old_dir).unwrap();
    std::fs::write(old_dir.join("grown.bin"), vec![1u8; 100]).unwrap();
    std::fs::write(old_dir.join("gone.bin"), vec![1u8; 50]).unwrap();
    syshelp::save_snapshot_at(&a.node, &tmp, now - 8 * 86400).unwrap();
    std::fs::write(old_dir.join("grown.bin"), vec![1u8; 400]).unwrap();
    std::fs::remove_file(old_dir.join("gone.bin")).unwrap();
    std::fs::write(tmp.join("newfile.bin"), vec![2u8; 3000]).unwrap();
    syshelp::save_snapshot_at(&a.node, &tmp, now).unwrap();
    let root = urlencode(&tmp.to_string_lossy());
    let changes = a
        .get(&format!(
            "/api/syshelp/disk/changes?root={root}&period=week"
        ))
        .await;
    let fresh: Vec<&str> = changes["new"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["path"].as_str())
        .collect();
    assert_eq!(
        fresh.len(),
        1,
        "only the file added after the old snapshot is new: {changes}"
    );
    assert!(fresh[0].ends_with("newfile.bin"));
    let grown = changes["grown"].as_array().unwrap();
    assert_eq!(grown.len(), 1);
    assert_eq!(grown[0]["delta"], 300);
    assert_eq!(changes["removed_count"], 1);
    let bad_period = a
        .client
        .get(format!(
            "{}/api/syshelp/disk/changes?root={root}&period=day",
            a.local
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_period.status(), StatusCode::BAD_REQUEST);
    let _ = std::fs::remove_dir_all(&tmp);

    // Драйверы: только рекомендации, без установки.
    let drivers = syshelp::driver_recommendations(&ops).unwrap();
    assert_eq!(drivers["items"].as_array().unwrap().len(), 1);
    assert!(drivers["items"][0]["recommendation"]
        .as_str()
        .unwrap()
        .contains("не устанавливаются"));

    // «Состояние компьютера».
    let status = syshelp::computer_status(&a.node, &ops).unwrap();
    assert_eq!(status["is_windows"], true);
    assert_eq!(status["tweaks_applied"], 0);
    assert!(status["journal_entries"].as_i64().unwrap() >= 4);
    assert_eq!(status["snapshots"], 3);
}

fn syshelp_ac() -> dpp::syshelp::PowerReading {
    dpp::syshelp::PowerReading {
        source: "ac".to_string(),
        percent: Some(80.0),
        health_percent: Some(100.0),
        ..Default::default()
    }
}

const SYSHELP_CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const SYSHELP_DO: &str = r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization";
const SYSHELP_TELEMETRY: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";

#[tokio::test]
async fn syshelp_without_admin_applies_only_user_tweaks_and_reports_needs_admin() {
    use dpp::syshelp;

    let a = TestNode::start("A").await;
    let ops = FakeOps::new(syshelp_ac());
    ops.set_elevated(false);
    ops.set_reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed", "1");

    // Каталог сообщает, каким твикам нужны права.
    let catalog = a.get("/api/syshelp/catalog").await;
    let tweaks = catalog["tweaks"].as_array().unwrap();
    let flag = |id: &str| {
        tweaks.iter().find(|t| t["id"] == id).unwrap()["needs_admin"]
            .as_bool()
            .unwrap()
    };
    assert!(
        flag("disable_telemetry_policy")
            && flag("disable_diagtrack")
            && flag("disable_hibernation")
    );
    assert!(!flag("disable_consumer_features") && !flag("disable_game_bar"));
    // Тексты: телеметрия названа верно, оговорки на месте, есть английский.
    let diag = tweaks
        .iter()
        .find(|t| t["id"] == "disable_diagtrack")
        .unwrap();
    assert!(diag["title"]
        .as_str()
        .unwrap()
        .contains("Connected User Experiences and Telemetry"));
    assert!(!diag["title"]
        .as_str()
        .unwrap()
        .contains("Совместимость приложений"));
    let telemetry = tweaks
        .iter()
        .find(|t| t["id"] == "disable_telemetry_policy")
        .unwrap();
    assert!(telemetry["caveat"]
        .as_str()
        .unwrap()
        .contains("Enterprise/Education"));
    assert!(telemetry["caveat_en"]
        .as_str()
        .unwrap()
        .contains("Home/Pro"));
    let cortana = tweaks
        .iter()
        .find(|t| t["id"] == "disable_cortana_policy")
        .unwrap();
    assert!(cortana["caveat"].as_str().unwrap().contains("Windows 11"));
    assert!(tweaks
        .iter()
        .all(|t| !t["title_en"].as_str().unwrap().is_empty()));

    // Одиночные твики, которым нужны права: статус needs_admin, система не тронута.
    for id in [
        "disable_telemetry_policy",
        "disable_diagtrack",
        "disable_hibernation",
    ] {
        let r = syshelp::apply_tweak(&a.node, &ops, id, false, None).unwrap();
        assert_eq!(r["status"], "needs_admin", "{id}: {r}");
        assert_eq!(r["needs_admin"], true);
        assert_eq!(r["applied"], false);
        assert!(r["message"]
            .as_str()
            .unwrap()
            .contains("от имени администратора"));
        assert!(r["message_en"]
            .as_str()
            .unwrap()
            .contains("as administrator"));
    }
    assert!(ops.cmds.lock().unwrap().is_empty());
    assert_eq!(ops.writes.load(std::sync::atomic::Ordering::SeqCst), 0);

    // Пакет: HKCU-твики применяются первыми, остальные получают needs_admin, сессия сохраняется.
    let pkg = syshelp::apply_package(&a.node, &ops, false).unwrap();
    let session = pkg["session_id"].as_str().unwrap().to_string();
    assert_eq!(pkg["status"], "partial");
    assert_eq!(pkg["needs_admin"], true);
    let applied: Vec<&str> = pkg["applied"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["tweak_id"].as_str().unwrap())
        .collect();
    assert_eq!(applied.len(), 5, "{pkg}");
    assert_eq!(
        applied[0], "disable_consumer_features",
        "user (HKCU) tweaks go first"
    );
    let failed = pkg["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 3);
    assert!(failed
        .iter()
        .all(|f| f["status"] == "needs_admin" && f["needs_admin"] == true));
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("0")
    );
    assert_eq!(ops.reg("HKLM", SYSHELP_TELEMETRY, "AllowTelemetry"), None);

    // Повторное применение безопасно и не затирает прежнее значение в журнале.
    let again =
        syshelp::apply_tweak(&a.node, &ops, "disable_consumer_features", false, None).unwrap();
    assert_eq!(again["status"], "already_applied");
    assert_eq!(again["before"], "1");

    // Откат сессии идёт без прав (все применённые шаги в HKCU).
    let back = syshelp::rollback_session(&a.node, &ops, &session, false).unwrap();
    assert_eq!(back["rolled_back"].as_array().unwrap().len(), 5);
    assert!(back["failed"].as_array().unwrap().is_empty());
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );

    // Откат HKLM-твика без прав: needs_admin, состояние в журнале сохраняется.
    ops.set_elevated(true);
    syshelp::apply_tweak(&a.node, &ops, "disable_delivery_optimization", false, None).unwrap();
    ops.set_elevated(false);
    let r = syshelp::rollback_tweak(&a.node, &ops, "disable_delivery_optimization", false).unwrap();
    assert_eq!(r["status"], "needs_admin");
    assert_eq!(
        ops.reg("HKLM", SYSHELP_DO, "DODownloadMode").as_deref(),
        Some("1")
    );
    ops.set_elevated(true);
    syshelp::rollback_tweak(&a.node, &ops, "disable_delivery_optimization", false).unwrap();
    assert_eq!(ops.reg("HKLM", SYSHELP_DO, "DODownloadMode"), None);
}

#[tokio::test]
async fn syshelp_rollback_restores_real_previous_state() {
    use dpp::syshelp::{self, RegKind, RegValue, ServiceStart};

    let a = TestNode::start("A").await;
    let ops = FakeOps::new(syshelp_ac());

    // Служба возвращается к исходному типу запуска (а не всегда к demand).
    for (start, running) in [
        (ServiceStart::Auto, true),
        (ServiceStart::Demand, false),
        (ServiceStart::AutoDelayed, true),
        (ServiceStart::Disabled, false),
    ] {
        ops.set_service("DiagTrack", start, running);
        ops.cmds.lock().unwrap().clear();
        syshelp::apply_tweak(&a.node, &ops, "disable_diagtrack", false, None).unwrap();
        let info = ops.service("DiagTrack");
        assert_eq!((info.start, info.running), (ServiceStart::Disabled, false));
        syshelp::rollback_tweak(&a.node, &ops, "disable_diagtrack", false).unwrap();
        let info = ops.service("DiagTrack");
        assert_eq!(
            (info.start, info.running),
            (start, running),
            "service state is restored exactly"
        );
        let started = ops
            .cmds
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "sc.exe start DiagTrack");
        assert_eq!(
            started, running,
            "service is started only if it was running"
        );
    }

    // Гибернация: откат возвращает прежнее состояние.
    *ops.hibernate.lock().unwrap() = true;
    syshelp::apply_tweak(&a.node, &ops, "disable_hibernation", false, None).unwrap();
    assert!(!*ops.hibernate.lock().unwrap());
    syshelp::rollback_tweak(&a.node, &ops, "disable_hibernation", false).unwrap();
    assert!(*ops.hibernate.lock().unwrap());
    // Если гибернация уже была выключена, откат не включает её.
    *ops.hibernate.lock().unwrap() = false;
    ops.cmds.lock().unwrap().clear();
    syshelp::apply_tweak(&a.node, &ops, "disable_hibernation", false, None).unwrap();
    syshelp::rollback_tweak(&a.node, &ops, "disable_hibernation", false).unwrap();
    assert!(
        !*ops.hibernate.lock().unwrap(),
        "hibernation stays off as it was"
    );
    assert!(
        ops.cmds.lock().unwrap().is_empty(),
        "no powercfg calls for a no-op"
    );

    // Тип значения реестра сохраняется при откате (было строкой, станет числом, вернётся строкой).
    ops.set_reg_typed(
        "HKCU",
        SYSHELP_CDM,
        "ContentDeliveryAllowed",
        RegValue::new(RegKind::Sz, "1  two spaces"),
    );
    syshelp::apply_tweak(&a.node, &ops, "disable_consumer_features", false, None).unwrap();
    assert_eq!(
        ops.reg_value("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed"),
        Some(RegValue::dword(0))
    );
    syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap();
    assert_eq!(
        ops.reg_value("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed"),
        Some(RegValue::new(RegKind::Sz, "1  two spaces"))
    );

    // Прежнее состояние неизвестно (запись старой версии без «до» у службы): откат отказывает, ничего не угадывая.
    ops.set_service("DiagTrack", ServiceStart::Auto, true);
    {
        let conn = a.node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO syshelp_journal(tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back)
             VALUES('disable_diagtrack', 'legacy', 'apply', 'high', NULL, 'enabled', 1, 0)",
            [],
        )
        .unwrap();
        let jid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO syshelp_tweaks_state(tweak_id, enabled, journal_id, updated_at) VALUES('disable_diagtrack', 1, ?1, 1)
             ON CONFLICT(tweak_id) DO UPDATE SET enabled = 1, journal_id = excluded.journal_id",
            rusqlite::params![jid],
        )
        .unwrap();
    }
    ops.cmds.lock().unwrap().clear();
    let err = syshelp::rollback_tweak(&a.node, &ops, "disable_diagtrack", false).unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(err.message.contains("прежнее состояние"), "{}", err.message);
    assert!(
        ops.cmds.lock().unwrap().is_empty(),
        "nothing is run when the previous state is unknown"
    );
}

#[tokio::test]
async fn syshelp_read_error_changes_nothing_and_partial_failure_keeps_session() {
    use dpp::syshelp;

    let a = TestNode::start("A").await;
    let ops = FakeOps::new(syshelp_ac());

    // Ошибка чтения «до»: твик не применяется, значение не меняется и не удаляется.
    ops.set_reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed", "1");
    ops.fail_read
        .lock()
        .unwrap()
        .push("ContentDeliveryAllowed".to_string());
    let err =
        syshelp::apply_tweak(&a.node, &ops, "disable_consumer_features", false, None).unwrap_err();
    assert_eq!(err.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        err.message.contains("ничего не изменено"),
        "{}",
        err.message
    );
    assert_eq!(
        ops.writes.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no write after a failed read"
    );
    let err =
        syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap_err();
    assert_eq!(
        err.status,
        StatusCode::BAD_REQUEST,
        "nothing was applied, so nothing to roll back"
    );
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );
    ops.fail_read.lock().unwrap().clear();

    // Частичный сбой пакета: ответ содержит session_id, applied и failed; применённое откатывается.
    ops.set_reg("HKCU", SYSHELP_CDM, "SubscribedContent-338389Enabled", "1");
    ops.fail_write
        .lock()
        .unwrap()
        .push("AllowTelemetry".to_string());
    let pkg = syshelp::apply_package(&a.node, &ops, false).unwrap();
    let session = pkg["session_id"].as_str().unwrap().to_string();
    assert_eq!(pkg["status"], "partial");
    assert_eq!(pkg["applied"].as_array().unwrap().len(), 7, "{pkg}");
    let failed = pkg["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["tweak_id"], "disable_telemetry_policy");
    assert_eq!(failed[0]["reason"], "error");
    assert_eq!(failed[0]["needs_admin"], false);
    assert!(failed[0]["message"]
        .as_str()
        .unwrap()
        .contains("AllowTelemetry"));
    assert_eq!(pkg["can_rollback"], true);
    assert_eq!(
        ops.reg("HKLM", SYSHELP_TELEMETRY, "AllowTelemetry"),
        None,
        "failed step leaves no trace"
    );
    // Упавший шаг не числится применённым.
    let journal = syshelp::journal(&a.node, 50).unwrap();
    assert!(journal["applied"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["tweak_id"] != "disable_telemetry_policy"));
    // Откат применённых шагов по номеру сессии.
    let back = syshelp::rollback_session(&a.node, &ops, &session, false).unwrap();
    assert_eq!(back["rolled_back"].as_array().unwrap().len(), 7);
    assert!(back["failed"].as_array().unwrap().is_empty());
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "SubscribedContent-338389Enabled")
            .as_deref(),
        Some("1")
    );
    assert_eq!(ops.reg("HKLM", SYSHELP_DO, "DODownloadMode"), None);
    let status = syshelp::computer_status(&a.node, &ops).unwrap();
    assert_eq!(status["tweaks_applied"], 0);
    assert_eq!(status["elevated"], true);

    // Службы нет в системе: прежнее состояние не прочитать, ничего не меняется.
    ops.services.lock().unwrap().remove("DiagTrack");
    ops.cmds.lock().unwrap().clear();
    let err = syshelp::apply_tweak(&a.node, &ops, "disable_diagtrack", false, None).unwrap_err();
    assert_eq!(err.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(err.message.contains("не найдена"), "{}", err.message);
    assert!(ops.cmds.lock().unwrap().is_empty());
}

#[tokio::test]
async fn syshelp_dry_run_writes_nothing_and_child_is_forbidden() {
    use dpp::syshelp;

    let a = TestNode::start("A").await;
    let ops = FakeOps::new(syshelp_ac());
    ops.set_reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed", "1");
    ops.set_service("DiagTrack", syshelp::ServiceStart::Auto, true);
    ops.set_elevated(false);

    let one = syshelp::preview_tweak(&a.node, &ops, "disable_consumer_features").unwrap();
    assert_eq!(one["dry_run"], true);
    assert_eq!(one["before"], "1");
    assert_eq!(one["after"], "0");
    assert_eq!(one["would_change"], true);
    assert_eq!(one["needs_admin"], false);
    assert_eq!(one["can_apply"], true);
    assert_eq!(one["risk"], "medium");

    let diag = syshelp::preview_tweak(&a.node, &ops, "disable_diagtrack").unwrap();
    assert_eq!(diag["status"], "needs_admin");
    assert_eq!(diag["needs_admin"], true);
    assert_eq!(diag["can_apply"], false);
    assert_eq!(diag["before"], "auto, running");
    assert_eq!(diag["after"], "disabled, stopped");
    assert_eq!(diag["risk"], "high");

    let missing = syshelp::preview_tweak(&a.node, &ops, "disable_ads_id").unwrap();
    assert_eq!(missing["before"], serde_json::Value::Null);
    assert_eq!(missing["before_missing"], true);

    let pkg = syshelp::preview_package(&a.node, &ops).unwrap();
    assert_eq!(pkg["dry_run"], true);
    assert_eq!(
        pkg["items"].as_array().unwrap().len(),
        syshelp::privacy_package().len()
    );
    assert_eq!(pkg["needs_admin_count"], 3);
    assert!(pkg["session_id"].is_null());

    // Ничего не записано и не запущено, журнал пуст.
    assert_eq!(ops.writes.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(ops.cmds.lock().unwrap().is_empty());
    assert_eq!(
        ops.reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );
    let journal = syshelp::journal(&a.node, 50).unwrap();
    assert!(journal["items"].as_array().unwrap().is_empty());

    // Неизвестный id и детский профиль.
    let err = syshelp::preview_tweak(&a.node, &ops, "format_c").unwrap_err();
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    let (code, _) = a
        .post_status(
            "/api/syshelp/tweaks/apply",
            json!({"id": "disable_game_bar", "dry_run": true}),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, _) = a
        .post_status(
            "/api/syshelp/tweaks/package/apply",
            json!({"dry_run": true}),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(
        syshelp::preview_tweak(&a.node, &ops, "disable_game_bar")
            .unwrap_err()
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        syshelp::preview_package(&a.node, &ops).unwrap_err().status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        syshelp::apply_tweak(&a.node, &ops, "disable_game_bar", false, None)
            .unwrap_err()
            .status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn analytics_monthly_rotation_consent_and_aggregates() {
    use dpp::analytics;

    let a = TestNode::start("Admin").await;
    let b = TestNode::start("Client").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let month = analytics::current_month(now);

    // Первый запуск: уведомление обязательно, отправка включена по умолчанию.
    let st = b.get("/api/analytics/telemetry").await;
    assert_eq!(st["enabled"], true);
    assert_eq!(st["notice_required"], true);
    assert!(!st["notice_text"].as_str().unwrap().is_empty());
    assert_eq!(st["month"], month);
    let install_id = st["install_id"].as_str().unwrap().to_string();
    assert_eq!(install_id.len(), 32);
    assert_eq!(st["family_id"].as_str().unwrap().len(), 32);
    assert_eq!(install_id, analytics::install_id(&b.node, &month).unwrap());
    let marked = b.post("/api/analytics/telemetry/notice", json!({})).await;
    assert_eq!(marked["notice_required"], false);

    // Вращение: в следующем месяце идентификаторы другие.
    let next_month = analytics::current_month(now + 31 * 86400);
    assert_ne!(next_month, month);
    let payload_now = analytics::build_payload(&b.node, now).unwrap();
    let payload_next = analytics::build_payload(&b.node, now + 31 * 86400).unwrap();
    assert_ne!(payload_now["install_id"], payload_next["install_id"]);
    assert_ne!(payload_now["family_id"], payload_next["family_id"]);
    assert_ne!(payload_now["install_id"], payload_now["family_id"]);

    // В пакете только разрешённые поля (нет имён, текстов, путей, координат).
    let mut keys: Vec<&str> = payload_now
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "country",
            "devices",
            "family_id",
            "install_id",
            "members",
            "month",
            "os",
            "version"
        ]
    );
    assert_eq!(payload_now["devices"], 1);
    assert_eq!(payload_now["members"], 1);
    assert_eq!(payload_now["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(payload_now["month"], month);

    // Переключатель: выключено — ничего не отправляется.
    let off = b
        .post("/api/analytics/telemetry", json!({"enabled": false}))
        .await;
    assert_eq!(off["enabled"], false);
    assert_eq!(
        analytics::send_monthly(&b.node, false).await.unwrap()["reason"],
        "disabled"
    );
    b.post("/api/analytics/telemetry", json!({"enabled": true}))
        .await;

    // Без адреса сервера отправки нет.
    assert_eq!(
        analytics::send_monthly(&b.node, false).await.unwrap()["reason"],
        "no_endpoint"
    );

    // Адрес принимающей стороны — peer-порт узла A.
    let endpoint = format!("{}/api/analytics/monthly", a.peer);
    let ep = b
        .post(
            "/api/analytics/telemetry/endpoint",
            json!({"endpoint": endpoint}),
        )
        .await;
    assert_eq!(ep["endpoint_configured"], true);
    let (code, _) = b
        .post_status(
            "/api/analytics/telemetry/endpoint",
            json!({"endpoint": "ftp://bad"}),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Отправка раз в месяц: первая проходит, повторная в том же месяце — нет.
    let sent = b.post("/api/analytics/telemetry/send", json!({})).await;
    assert_eq!(sent["sent"], true, "send result: {sent}");
    assert_eq!(sent["month"], month);
    let again = analytics::send_monthly(&b.node, false).await.unwrap();
    assert_eq!(again["sent"], false);
    assert_eq!(again["reason"], "already_sent_this_month");

    // Админка: одна установка — меньше порога, срезы скрыты.
    let summary = a.get("/api/admin/analytics").await;
    assert_eq!(summary["monthly"]["installations"], 1);
    assert_eq!(summary["monthly"]["suppressed"], true);
    assert!(summary["monthly"]["by_region"]
        .as_array()
        .unwrap()
        .is_empty());

    // Приём: заведомо неверные пакеты отклоняются.
    let post_monthly = |body: Value, country: Option<&'static str>| {
        let client = a.client.clone();
        let url = format!("{}/api/analytics/monthly", a.local);
        async move {
            let mut req = client.post(url).json(&body);
            if let Some(c) = country {
                req = req.header("x-country-code", c);
            }
            req.send().await.unwrap()
        }
    };
    let fake = |i: u32, family: &str| {
        json!({
            "month": month, "install_id": format!("{:032x}", 1000 + i), "family_id": family,
            "devices": 1, "members": 1, "version": env!("CARGO_PKG_VERSION"), "os": "windows", "country": "ua"
        })
    };
    assert_eq!(
        post_monthly(json!({"month": "1999-01"}), None)
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(post_monthly(json!({"month": month, "install_id": "x", "family_id": "y", "devices": 1, "members": 1, "version": "1", "os": "windows"}), None).await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(post_monthly(json!({"month": month, "install_id": format!("{:032x}", 9), "family_id": format!("{:032x}", 9), "devices": 0, "members": 1, "version": "1", "os": "windows"}), None).await.status(), StatusCode::BAD_REQUEST);

    // Четыре установки страны UA (из подсказки клиента) + пять из PL (страна по заголовку сервера).
    for i in 0..4u32 {
        assert_eq!(
            post_monthly(fake(i, &format!("{:032x}", 2000 + i)), None)
                .await
                .status(),
            StatusCode::OK
        );
    }
    for i in 10..15u32 {
        let r = post_monthly(fake(i, &format!("{:032x}", 3000 + i)), Some("PL")).await;
        assert_eq!(r.status(), StatusCode::OK);
    }
    // Повторная отправка той же установки не удваивает счётчики.
    assert_eq!(
        post_monthly(fake(10, &format!("{:032x}", 3010)), Some("PL"))
            .await
            .status(),
        StatusCode::OK
    );

    let summary = a.get("/api/admin/analytics").await;
    let monthly = &summary["monthly"];
    assert_eq!(monthly["installations"], 10);
    assert_eq!(monthly["families"], 10);
    assert_eq!(monthly["suppressed"], false);
    let regions = monthly["by_region"].as_array().unwrap();
    let pl = regions
        .iter()
        .find(|r| r["country"] == "PL")
        .expect("PL region visible (5 installs)");
    assert_eq!(pl["installs"], 5);
    let other = regions
        .iter()
        .find(|r| r["country"] == "other")
        .expect("small regions combined");
    assert_eq!(other["installs"], 5);
    assert_eq!(other["combined"], true);
    assert!(
        regions.iter().all(|r| r["country"] != "UA"),
        "UA has 4 installs, below threshold"
    );
    assert_eq!(
        monthly["by_version"][0]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(monthly["by_os"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["os"] == "windows"));

    // Страна из заголовка сохранена как серверная; IP-колонки в таблице нет.
    let conn = a.node.db.lock().unwrap();
    let source: String = conn
        .query_row(
            "SELECT region_source FROM analytics_monthly WHERE country = 'PL' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(source, "server");
    let mut stmt = conn
        .prepare("PRAGMA table_info(analytics_monthly)")
        .unwrap();
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert!(
        cols.iter().all(|c| !c.to_lowercase().contains("ip")),
        "no IP stored: {cols:?}"
    );
}

#[tokio::test]
async fn parent_password_gates_roles_and_survives_wrong_attempts() {
    let a = TestNode::start("A").await;
    // Пароль не задан: ограниченную роль назначить нельзя.
    let (code, _) = a
        .put_status("/api/roles/policy", json!({"role": "child"}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let st = a.get("/api/parent").await;
    assert_eq!(st["has_password"], false);

    // Короткий пароль отклоняется; нормальный задаётся и сразу открывает сессию.
    let (code, _) = a
        .post_status("/api/parent/password", json!({"password": "123"}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let set = a
        .post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    assert_eq!(set["has_password"], true);
    assert_eq!(set["unlocked"], true);
    a.put("/api/roles/policy", json!({"role": "child"})).await;

    // Ребёнок не запускает восстановление и перенос.
    let (code, _) = a.post_status("/api/backups/repair", json!({})).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, _) = a.post_status("/api/transfer/guide", json!({})).await;
    assert_eq!(code, StatusCode::FORBIDDEN);

    // Пароль лежит не в базе, а в отдельном файле, и не в открытом виде.
    let vault = std::fs::read_to_string(a.node.data_dir.join("vault.json")).unwrap();
    assert!(vault.contains("hash") && !vault.contains("parent-pass"));

    // После выхода менять роль нельзя; неверный пароль отклоняется; верный открывает.
    let locked = a.post("/api/parent/lock", json!({})).await;
    assert_eq!(locked["unlocked"], false);
    let (code, _) = a
        .put_status("/api/roles/policy", json!({"role": "adult"}))
        .await;
    assert_eq!(
        code,
        StatusCode::FORBIDDEN,
        "child device cannot make itself adult"
    );
    let (code, _) = a
        .post_status("/api/parent/unlock", json!({"password": "wrong-pass"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    a.post("/api/parent/unlock", json!({"password": "parent-pass"}))
        .await;
    let back = a.put("/api/roles/policy", json!({"role": "adult"})).await;
    assert_eq!(back["policy"]["role"], "adult");

    // Смена пароля без входа требует старый пароль.
    a.post("/api/parent/lock", json!({})).await;
    let (code, _) = a
        .post_status("/api/parent/password", json!({"password": "new-pass-1"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let changed = a
        .post(
            "/api/parent/password",
            json!({"password": "new-pass-1", "old_password": "parent-pass"}),
        )
        .await;
    assert_eq!(changed["unlocked"], true);

    // Пять неверных попыток подряд — пауза даже для верного пароля.
    a.post("/api/parent/lock", json!({})).await;
    for _ in 0..5 {
        a.post_status("/api/parent/unlock", json!({"password": "nope-nope"}))
            .await;
    }
    let (code, _) = a
        .post_status("/api/parent/unlock", json!({"password": "new-pass-1"}))
        .await;
    assert_eq!(code, StatusCode::TOO_MANY_REQUESTS);

    // Файл хранилища пропал: роль не поменять и пароль не сбросить без восстановления.
    std::fs::remove_file(a.node.data_dir.join("vault.json")).unwrap();
    let st = a.get("/api/parent").await;
    assert_eq!(st["vault_missing"], true);
    let (code, _) = a
        .put_status("/api/roles/policy", json!({"role": "adult"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn app_log_keeps_important_longer_than_temporary() {
    let a = TestNode::start("A").await;
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.post("/api/parent/lock", json!({})).await;
    let (code, _) = a
        .post_status("/api/parent/unlock", json!({"password": "wrong-pass"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    a.post(
        "/api/notifications/emit",
        json!({"kind": "messages", "title": "Привет", "body": "тест"}),
    )
    .await;

    let all = a.get("/api/applog").await;
    let entries = all["entries"].as_array().unwrap();
    assert!(entries
        .iter()
        .any(|e| e["message"] == "Неверный пароль родителя"
            && e["important"] == true
            && e["level"] == "warn"));
    assert!(entries
        .iter()
        .any(|e| e["category"] == "notification" && e["important"] == false));
    // Пароль не попадает в журнал.
    assert!(!all.to_string().contains("wrong-pass") && !all.to_string().contains("parent-pass"));
    // Фильтр «только важные» скрывает временные записи.
    let imp = a.get("/api/applog?important=1").await;
    assert!(imp["entries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["important"] == true));

    // Просроченные записи удаляются по своим срокам: временные через часы, важные через дни.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    {
        let conn = a.node.db.lock().unwrap();
        for (ts, important, msg) in [
            (now - 7 * 3600, 0, "old-temp"),
            (now - 2 * 3600, 0, "fresh-temp"),
            (now - 31 * 86400, 1, "old-important"),
            (now - 5 * 86400, 1, "fresh-important"),
        ] {
            conn.execute(
                "INSERT INTO app_log(ts, level, category, message, details, important) VALUES(?1,'info','test',?2,'',?3)",
                rusqlite::params![ts, msg, important],
            ).unwrap();
        }
    }
    dpp::applog::prune(&a.node).unwrap();
    let after = a.get("/api/applog?category=test").await.to_string();
    assert!(after.contains("fresh-temp") && after.contains("fresh-important"));
    assert!(!after.contains("old-temp") && !after.contains("old-important"));

    // Сроки настраиваются и проверяются.
    let (code, _) = a
        .put_status("/api/applog/settings", json!({"temp_hours": 0}))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let st = a
        .put(
            "/api/applog/settings",
            json!({"temp_hours": 1, "important_days": 60}),
        )
        .await;
    assert_eq!(st["temp_hours"], 1);
    assert_eq!(st["important_days"], 60);
}

#[tokio::test]
async fn parent_password_uses_argon2id_and_upgrades_legacy_hash() {
    let a = TestNode::start("A").await;
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    let path = a.node.data_dir.join("vault.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["parent"]["algo"], "argon2id");

    // Старый формат (PBKDF2) продолжает работать и заменяется при входе.
    let salt = b"legacy-salt-0123";
    let mut out = vec![0u8; 32];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(210_000).unwrap(),
        salt,
        b"legacy-pass",
        &mut out,
    );
    let legacy = json!({"parent": {
        "salt": dpp::crypto::b64_encode(salt),
        "iterations": 210000,
        "hash": dpp::crypto::b64_encode(&out),
    }});
    std::fs::write(&path, legacy.to_string()).unwrap();
    a.post("/api/parent/lock", json!({})).await;
    let (code, _) = a
        .post_status("/api/parent/unlock", json!({"password": "parent-pass"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let ok = a
        .post("/api/parent/unlock", json!({"password": "legacy-pass"}))
        .await;
    assert_eq!(ok["unlocked"], true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["parent"]["algo"], "argon2id");
    // После обновления хэша тот же пароль по-прежнему подходит.
    a.post("/api/parent/lock", json!({})).await;
    let again = a
        .post("/api/parent/unlock", json!({"password": "legacy-pass"}))
        .await;
    assert_eq!(again["unlocked"], true);
}

async fn first_contact(n: &TestNode) -> String {
    n.get("/api/contacts").await["contacts"][0]["contact_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Две семьи из одного устройства каждая; гость уже отправил запрос по коду хозяина.
async fn host_and_guest_with_request(intro: &str) -> (TestNode, TestNode, String, String) {
    let host = TestNode::start("Host").await;
    let guest = TestNode::start("Guest").await;
    create_network(&host).await;
    create_network(&guest).await;
    let code = host.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": intro}),
        )
        .await;
    let gid = first_contact(&host).await;
    let hid = first_contact(&guest).await;
    (host, guest, gid, hid)
}

#[tokio::test]
async fn contacts_need_a_family_network() {
    let lone = TestNode::start("Lone").await;
    let (c, _) = lone.get_status("/api/contacts/code").await;
    assert_eq!(c, StatusCode::CONFLICT);
}

#[tokio::test]
async fn contacts_guest_trial_friend_flow() {
    let host = TestNode::start("Host").await;
    let guest = TestNode::start("Guest").await;
    create_network(&host).await;
    create_network(&guest).await;
    let code = host.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();

    // Пустое представление и неверный код отклоняются.
    let (c, _) = guest
        .post_status("/api/contacts/request", json!({"code": code, "intro": ""}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    let (c, _) = guest
        .post_status(
            "/api/contacts/request",
            json!({"code": "garbage", "intro": "hi"}),
        )
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    let (c, _) = host
        .post_status(
            "/api/contacts/request",
            json!({"code": code, "intro": "сам себе"}),
        )
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);

    // Запрос гостя: у хозяина появляется «гость», сообщений пока нельзя.
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": "Я Иван, сосед сверху, прошу принять"}),
        )
        .await;
    let list = host.get("/api/contacts").await;
    let g = &list["contacts"][0];
    assert_eq!(g["status"], "guest");
    assert_eq!(g["intro"], "Я Иван, сосед сверху, прошу принять");
    assert_eq!(g["can_message"], false);
    let gid = g["contact_id"].as_str().unwrap().to_string();
    let hid = first_contact(&guest).await;
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "привет"}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    // Перевод в друзья без принятия невозможен.
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/promote"),
            json!({"relation": "friend"}),
        )
        .await;
    assert_eq!(c, StatusCode::CONFLICT);

    // Принятие: испытательный срок, гость узнаёт о решении, сообщения идут в обе стороны.
    let acc = host
        .post(
            &format!("/api/contacts/{gid}/accept"),
            json!({"trial_days": 7}),
        )
        .await;
    assert_eq!(acc["status"], "trial");
    let seen = guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    assert_eq!(seen["status"], "trial");
    let sent = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "Добро пожаловать"}),
        )
        .await;
    assert_eq!(sent["delivered"], true);
    let back = guest
        .post(
            &format!("/api/contacts/{hid}/messages"),
            json!({"body": "Спасибо"}),
        )
        .await;
    assert_eq!(back["delivered"], true);
    let at_guest = guest
        .get(&format!("/api/contacts/{hid}/messages"))
        .await
        .to_string();
    assert!(at_guest.contains("Добро пожаловать") && at_guest.contains("Спасибо"));
    let at_host = host
        .get(&format!("/api/contacts/{gid}/messages"))
        .await
        .to_string();
    assert!(at_host.contains("Спасибо"));

    // Срок истёк: без решения взрослого сообщения закрыты.
    host.node
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE family_contacts SET trial_until = 1 WHERE contact_id = ?1",
            rusqlite::params![gid],
        )
        .unwrap();
    assert_eq!(
        host.get("/api/contacts").await["contacts"][0]["status"],
        "trial_expired"
    );
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "ещё"}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);

    // Ускоренный или итоговый перевод в друзья возвращает общение.
    host.post(
        &format!("/api/contacts/{gid}/promote"),
        json!({"relation": "friend"}),
    )
    .await;
    let ok = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "ещё"}),
        )
        .await;
    assert_eq!(ok["delivered"], true);
    assert_eq!(
        host.get("/api/contacts").await["contacts"][0]["status"],
        "friend"
    );
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/promote"),
            json!({"relation": "stranger"}),
        )
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);

    // Блокировка закрывает канал.
    host.post(
        &format!("/api/contacts/{gid}/reject"),
        json!({"block": true}),
    )
    .await;
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "?"}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = guest
        .post_status(
            "/api/contacts/request",
            json!({"code": code, "intro": "ещё раз"}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn contacts_are_adult_only_and_code_rotation_invalidates_old_code() {
    let host = TestNode::start("Host").await;
    let guest = TestNode::start("Guest").await;
    create_network(&host).await;
    create_network(&guest).await;
    let old = host.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    host.post("/api/contacts/code/rotate", json!({})).await;
    let (c, _) = guest
        .post_status(
            "/api/contacts/request",
            json!({"code": old, "intro": "привет"}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);

    // Детское устройство не принимает гостей и не видит код.
    let code = host.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": "привет"}),
        )
        .await;
    let gid = first_contact(&host).await;
    host.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    host.put("/api/roles/policy", json!({"role": "child"}))
        .await;
    let (c, _) = host
        .post_status(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = host.get_status("/api/contacts/code").await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = host.get_status("/api/contacts").await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn contacts_share_files_only_with_friends_and_only_what_is_opened() {
    let (host, guest, gid, hid) = host_and_guest_with_request("Я Мария из соседнего дома").await;
    host.post(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;

    let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
    let opened = dpp::files::store_file(
        &host.node,
        "photo.bin",
        "application/octet-stream",
        &data,
        false,
    )
    .unwrap();
    let hidden =
        dpp::files::store_file(&host.node, "private.txt", "text/plain", b"secret", false).unwrap();

    // На испытательном сроке файлы открыть нельзя.
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/shares"),
            json!({"file_id": opened.file_id}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    let (c, _) = guest
        .get_status(&format!("/api/contacts/{hid}/shared"))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);

    // Друг: открытый файл виден и скачивается целиком, закрытый нет.
    host.post(
        &format!("/api/contacts/{gid}/promote"),
        json!({"relation": "friend"}),
    )
    .await;
    host.post(
        &format!("/api/contacts/{gid}/shares"),
        json!({"file_id": opened.file_id}),
    )
    .await;
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/shares"),
            json!({"file_id": "no-such"}),
        )
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);
    let shared = guest.get(&format!("/api/contacts/{hid}/shared")).await;
    let names: Vec<&str> = shared["shares"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["photo.bin"]);
    let got = guest
        .client
        .get(format!(
            "{}/api/contacts/{hid}/shared/{}/download",
            guest.local, opened.file_id
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), StatusCode::OK);
    assert_eq!(got.bytes().await.unwrap().to_vec(), data);
    let denied = guest
        .client
        .get(format!(
            "{}/api/contacts/{hid}/shared/{}/download",
            guest.local, hidden.file_id
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);

    // Закрыть файл или заблокировать контакт: доступ пропадает сразу.
    host.client
        .delete(format!(
            "{}/api/contacts/{gid}/shares/{}",
            host.local, opened.file_id
        ))
        .send()
        .await
        .unwrap();
    let after = guest.get(&format!("/api/contacts/{hid}/shared")).await;
    assert!(after["shares"].as_array().unwrap().is_empty());
    host.post(
        &format!("/api/contacts/{gid}/shares"),
        json!({"file_id": opened.file_id}),
    )
    .await;
    host.post(
        &format!("/api/contacts/{gid}/reject"),
        json!({"block": true}),
    )
    .await;
    let (c, _) = guest
        .get_status(&format!("/api/contacts/{hid}/shared"))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

/// Семья из двух устройств: контакты, сообщения и ключ общие, любое устройство отвечает контакту.
async fn two_device_family() -> (TestNode, TestNode, TestNode) {
    let a1 = TestNode::start("A1").await;
    let a2 = TestNode::start("A2").await;
    let guest = TestNode::start("Guest").await;
    create_network(&a1).await;
    let code = invite_code(&a1).await;
    join_with_approval(&a1, &a2, &code).await;
    a2.sync_all().await;
    a1.sync_all().await;
    create_network(&guest).await;
    (a1, a2, guest)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn family_contacts_are_shared_between_family_devices() {
    let (a1, a2, guest) = two_device_family().await;
    let code = a1.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": "Мы с соседней улицы"}),
        )
        .await;
    let hid = first_contact(&guest).await;

    // Запрос принят первым устройством; второе видит его после синхронизации и ведёт тот же контакт.
    let gid = first_contact(&a1).await;
    a2.sync_all().await;
    assert_eq!(
        a2.get("/api/contacts").await["contacts"][0]["status"],
        "guest"
    );
    let decode = |c: &str| -> Value {
        serde_json::from_slice(&dpp::crypto::b64_decode(c.strip_prefix("dppc2.").unwrap()).unwrap())
            .unwrap()
    };
    let (c1, c2) = (
        decode(&code),
        decode(a2.get("/api/contacts/code").await["code"].as_str().unwrap()),
    );
    assert_eq!(
        c1["public_key"], c2["public_key"],
        "один ключ контактов на всю семью"
    );
    assert_eq!(c1["secret"], c2["secret"]);
    assert_eq!(
        c2["addresses"].as_array().unwrap().len(),
        2,
        "в коде адреса обоих устройств"
    );
    a2.post(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;
    assert_eq!(
        guest
            .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
            .await["status"],
        "trial"
    );

    // Сообщения: исходящее со второго устройства, входящее на любое, история у обоих.
    let sent = a2
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "Привет со второго"}),
        )
        .await;
    assert_eq!(sent["delivered"], true);
    let back = guest
        .post(
            &format!("/api/contacts/{hid}/messages"),
            json!({"body": "Ответ семье"}),
        )
        .await;
    assert_eq!(back["delivered"], true);
    a1.sync_all().await;
    a2.sync_all().await;
    for n in [&a1, &a2] {
        let m = n
            .get(&format!("/api/contacts/{gid}/messages"))
            .await
            .to_string();
        assert!(
            m.contains("Привет со второго") && m.contains("Ответ семье"),
            "{m}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoking_a_family_device_rotates_the_contact_key() {
    let (a1, a2, guest) = two_device_family().await;
    let code = a1.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": "Мы с соседней улицы"}),
        )
        .await;
    let hid = first_contact(&guest).await;
    let gid = first_contact(&a1).await;
    a1.post(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    a2.sync_all().await;
    let active = |n: &TestNode| -> String {
        n.node.db.lock().unwrap().query_row(
            "SELECT public_key FROM family_contact_keys WHERE retired=0 ORDER BY created_at DESC, public_key DESC LIMIT 1", [], |r| r.get(0)).unwrap()
    };
    let before = active(&a1);
    assert_eq!(
        before,
        active(&a2),
        "ключ контактов одинаков на устройствах семьи"
    );

    // Владелец отключает второе устройство: ключ меняется, контакт уведомлён, закрытый старый ключ стёрт.
    a1.post(&format!("/api/devices/{}/revoke", a2.id()), json!({}))
        .await;
    let after = active(&a1);
    assert_ne!(before, after);
    let leftover: i64 = a1
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM family_contact_keys WHERE retired=1 AND private_key<>''",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leftover, 0, "старый закрытый ключ больше не хранится");
    let c = a1.get("/api/contacts").await;
    assert_eq!(c["contacts"][0]["rotation_pending"], false);

    // Оставшееся устройство по-прежнему общается с контактом, и контакт с ним.
    let ok = a1
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "после смены ключа"}),
        )
        .await;
    assert_eq!(ok["delivered"], true);
    let reply = guest
        .post(
            &format!("/api/contacts/{hid}/messages"),
            json!({"body": "слышу"}),
        )
        .await;
    assert_eq!(reply["delivered"], true);

    // Отключённое устройство со старым ключом контакту писать больше не может.
    let (code, v) = a2
        .post_status(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "я всё ещё свой"}),
        )
        .await;
    assert!(code.is_success(), "{v}");
    assert_eq!(
        v["delivered"], false,
        "контакт отклонил подпись старого ключа"
    );
    let seen = guest
        .get(&format!("/api/contacts/{hid}/messages"))
        .await
        .to_string();
    assert!(!seen.contains("я всё ещё свой"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn device_join_request_and_approval_reach_notifications_and_log() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;

    let n = a.get("/api/notifications").await.to_string();
    assert!(
        n.contains("Запрос на подключение устройства"),
        "owner is notified about the join request: {n}"
    );
    let log = a.get("/api/applog?important=1").await.to_string();
    assert!(log.contains("Новое устройство просит подключиться"));
    assert!(log.contains("Устройство подключено к сети"));
}

#[tokio::test]
async fn staged_update_rejects_foreign_files_and_children() {
    let a = TestNode::start("A").await;
    let post_raw = |kind: &str, body: Vec<u8>| {
        let url = format!("{}/api/update/stage?kind={kind}", a.local);
        let client = a.client.clone();
        async move { client.post(url).body(body).send().await.unwrap().status() }
    };
    // Нельзя проверять, пока файлы не загружены; неизвестный тип файла отклоняется.
    let (c, _) = a.post_status("/api/update/verify-staged", json!({})).await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    assert_eq!(
        post_raw("other", b"x".to_vec()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(post_raw("asset", Vec::new()).await, StatusCode::BAD_REQUEST);

    // Файлы без подписи владельца (подпись чужая) не проходят проверку и не устанавливаются.
    assert!(post_raw("asset", b"program".to_vec()).await.is_success());
    assert!(
        post_raw("manifest", br#"{"version":"99.0.0","assets":{}}"#.to_vec())
            .await
            .is_success()
    );
    assert!(post_raw("signature", br#"{"signatures":[]}"#.to_vec())
        .await
        .is_success());
    let (c, v) = a.post_status("/api/update/verify-staged", json!({})).await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{v}");
    let (c, _) = a.post_status("/api/update/install-staged", json!({})).await;
    assert_eq!(c, install_refusal());
    let log = a.get("/api/applog?important=1").await.to_string();
    assert!(log.contains("Файл обновления не прошёл проверку"));

    // Детское устройство обновления не ставит.
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    assert_eq!(
        post_raw("asset", b"x".to_vec()).await,
        StatusCode::FORBIDDEN
    );
    let (c, _) = a.post_status("/api/update/install-staged", json!({})).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

/// Подписанный тестовым ключом «релиз» 9.9.9, который узел кладёт у себя как проверенный.
async fn stage_signed_release(n: &TestNode, version: &str) {
    let sk = dpp::crypto::generate_signing_key();
    dpp::update_share::add_test_trusted_key(&dpp::crypto::public_key_b64(&sk));
    let asset = format!("program {version}").into_bytes();
    let manifest = serde_json::to_vec(&json!({
        "version": version,
        "assets": { "dpp-windows-x64.exe": dpp::crypto::sha256_hex(&asset) },
    }))
    .unwrap();
    let sig =
        dpp::release::sign_manifest(&manifest, &dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
    let sigs = serde_json::to_vec(&json!({ "signatures": [sig] })).unwrap();
    for (kind, body) in [
        ("asset", asset),
        ("manifest", manifest),
        ("signature", sigs),
    ] {
        let r = n
            .client
            .post(format!("{}/api/update/stage?kind={kind}", n.local))
            .body(body)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn update_is_shared_between_family_devices_and_verified_by_receiver() {
    let (a1, a2, _guest) = two_device_family().await;
    // У второго устройства нет релиза: предложений нет.
    assert!(
        a2.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    stage_signed_release(&a1, "9.9.9").await;
    let found = a2.post("/api/update/peers/check", json!({})).await;
    let offer = &found["offers"][0];
    assert_eq!(offer["version"], "9.9.9");
    assert_eq!(offer["kind"], "device");
    let got = a2
        .post(
            "/api/update/peers/fetch",
            json!({"kind": "device", "id": offer["id"]}),
        )
        .await;
    assert_eq!(got["ok"], true);
    assert_eq!(got["version"], "9.9.9");
    // Полученный релиз проходит ту же проверку, что и загруженный вручную.
    assert_eq!(
        a2.post("/api/update/verify-staged", json!({})).await["version"],
        "9.9.9"
    );

    // Источник может отказаться раздавать; получатель ничего не получает.
    a1.put("/api/update/share-settings", json!({"family": false}))
        .await;
    assert!(
        a2.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let (c, _) = a2
        .post_status(
            "/api/update/peers/fetch",
            json!({"kind": "device", "id": offer["id"]}),
        )
        .await;
    assert!(c.is_client_error() || c.is_server_error());
    // Неудачная загрузка не оставляет файлов для установки.
    let (c, _) = a2.post_status("/api/update/verify-staged", json!({})).await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn update_is_shared_with_friends_but_not_guests_or_when_disabled() {
    let (host, guest, gid, _hid) =
        host_and_guest_with_request("Родственник из другой страны").await;
    stage_signed_release(&host, "9.9.9").await;
    host.post(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;
    let hid = first_contact(&guest).await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;

    // На испытательном сроке обновление не раздаётся.
    assert!(
        guest.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    host.post(
        &format!("/api/contacts/{gid}/promote"),
        json!({"relation": "friend"}),
    )
    .await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    let found = guest.post("/api/update/peers/check", json!({})).await;
    assert_eq!(found["offers"][0]["kind"], "contact");
    assert_eq!(found["offers"][0]["version"], "9.9.9");
    let got = guest
        .post(
            "/api/update/peers/fetch",
            json!({"kind": "contact", "id": hid}),
        )
        .await;
    assert_eq!(got["version"], "9.9.9");

    // Хозяин выключил раздачу контактам: предложений нет.
    host.put("/api/update/share-settings", json!({"contacts": false}))
        .await;
    assert!(
        guest.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

/// Зеркало обновлений: простой веб-сервер, который отдаёт файлы по имени.
async fn serve_mirror(files: Vec<(&'static str, Vec<u8>)>) -> String {
    use axum::response::IntoResponse;
    let map: std::sync::Arc<std::collections::HashMap<String, Vec<u8>>> =
        std::sync::Arc::new(files.into_iter().map(|(n, b)| (n.to_string(), b)).collect());
    let app = axum::Router::new().route(
        "/{*path}",
        axum::routing::get(move |axum::extract::Path(p): axum::extract::Path<String>| {
            let m = map.clone();
            async move {
                match m.get(&p) {
                    Some(b) => (axum::http::StatusCode::OK, b.clone()).into_response(),
                    None => axum::http::StatusCode::NOT_FOUND.into_response(),
                }
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://127.0.0.1:{port}")
}

/// Файлы релиза, подписанные ключом `sk` (доверенным в тесте); возвращает (программа, манифест, подпись).
fn signed_release_files(
    sk: &ed25519_dalek::SigningKey,
    version: &str,
    asset: &[u8],
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let manifest = serde_json::to_vec(&json!({
        "version": version,
        "assets": { "dpp-windows-x64.exe": dpp::crypto::sha256_hex(asset) },
    }))
    .unwrap();
    let sig =
        dpp::release::sign_manifest(&manifest, &dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
    (
        asset.to_vec(),
        manifest,
        serde_json::to_vec(&json!({ "signatures": [sig] })).unwrap(),
    )
}

#[tokio::test]
async fn update_from_mirrors_checks_every_source_and_trusts_only_the_signature() {
    let sk = dpp::crypto::generate_signing_key();
    dpp::update_share::add_test_trusted_key(&dpp::crypto::public_key_b64(&sk));
    let asset = b"program 9.9.9".to_vec();
    let (a, m, s) = signed_release_files(&sk, "9.9.9", &asset);
    let good = serve_mirror(vec![
        ("dpp-windows-x64.exe", a.clone()),
        ("release-manifest.json", m.clone()),
        ("release-manifest.sig.json", s.clone()),
    ])
    .await;
    // Зеркало с подписью чужого ключа.
    let stranger = dpp::crypto::generate_signing_key();
    let (a2, m2, s2) = signed_release_files(&stranger, "9.9.9", &asset);
    let forged = serve_mirror(vec![
        ("dpp-windows-x64.exe", a2),
        ("release-manifest.json", m2),
        ("release-manifest.sig.json", s2),
    ])
    .await;
    // Зеркало с верным манифестом, но подменённой программой.
    let tampered = serve_mirror(vec![
        ("dpp-windows-x64.exe", b"evil".to_vec()),
        ("release-manifest.json", m),
        ("release-manifest.sig.json", s),
    ])
    .await;
    let dead = "http://127.0.0.1:1".to_string();

    let n = TestNode::start("N").await;
    // Адреса проверяются: чужие схемы и логины отклоняются.
    let (c, _) = n
        .put_status("/api/update/mirrors", json!({"custom": ["ftp://x.org"]}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    let (c, _) = n
        .put_status(
            "/api/update/mirrors",
            json!({"custom": ["https://u:p@x.org"]}),
        )
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    let saved = n
        .put(
            "/api/update/mirrors",
            json!({"custom": [dead, forged, tampered, good, format!("{good}/")]}),
        )
        .await;
    assert_eq!(
        saved["custom"].as_array().unwrap().len(),
        4,
        "повторы убираются"
    );

    let found = n.post("/api/update/mirrors/check", json!({})).await;
    let st = |src: &str| -> String {
        found["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["source"] == src)
            .unwrap()["status"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(st(&dead), "unavailable");
    assert_eq!(st(&forged), "invalid_signature");
    assert_eq!(st(&good), "ok");
    assert_eq!(found["best"]["version"], "9.9.9");

    // Неизвестный источник не принимается.
    let (c, _) = n
        .post_status(
            "/api/update/mirrors/fetch",
            json!({"source": "http://127.0.0.1:2"}),
        )
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    // Подменённая программа отклоняется по хэшу из подписанного манифеста, файлов для установки не остаётся.
    let (c, _) = n
        .post_status("/api/update/mirrors/fetch", json!({"source": tampered}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = n.post_status("/api/update/verify-staged", json!({})).await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    // Настоящий релиз скачивается и проходит проверку.
    let ok = n
        .post("/api/update/mirrors/fetch", json!({"source": good}))
        .await;
    assert_eq!(ok["version"], "9.9.9");
    assert_eq!(
        n.post("/api/update/verify-staged", json!({})).await["version"],
        "9.9.9"
    );

    // Детское устройство список зеркал не меняет и обновлений не получает.
    n.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    n.put("/api/roles/policy", json!({"role": "child"})).await;
    let (c, _) = n
        .put_status("/api/update/mirrors", json!({"custom": []}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = n
        .post_status("/api/update/mirrors/fetch", json!({"source": good}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn mirrors_from_a_signed_manifest_are_learned_and_unsigned_ones_ignored() {
    let sk = dpp::crypto::generate_signing_key();
    dpp::update_share::add_test_trusted_key(&dpp::crypto::public_key_b64(&sk));
    let n = TestNode::start("N").await;
    let dir = n.node.data_dir.join("update").join("trusted");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = serde_json::to_vec(&json!({
        "version": "9.9.9", "assets": {},
        "mirrors": ["https://mirror.example/dpp/", "ftp://bad.example", "https://u:p@x.org"],
    }))
    .unwrap();
    let sig =
        dpp::release::sign_manifest(&manifest, &dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
    std::fs::write(dir.join("release-manifest.json"), &manifest).unwrap();
    std::fs::write(
        dir.join("release-manifest.sig.json"),
        serde_json::to_vec(&json!({"signatures": [sig]})).unwrap(),
    )
    .unwrap();
    let m = n.get("/api/update/mirrors").await;
    assert_eq!(
        m["from_manifest"],
        json!(["https://mirror.example/dpp"]),
        "только корректные адреса из подписанного манифеста"
    );

    // Манифест без верной подписи зеркал не добавляет.
    std::fs::write(
        dir.join("release-manifest.sig.json"),
        br#"{"signatures":[]}"#,
    )
    .unwrap();
    assert!(n.get("/api/update/mirrors").await["from_manifest"]
        .as_array()
        .unwrap()
        .is_empty());
}

/// Подписанный статус релизов (`release-status.json` + подпись) ключом `sk`; возвращает пару файлов.
fn signed_status_files(
    sk: &ed25519_dalek::SigningKey,
    latest: &str,
    revoked: &[&str],
    issued_offset: i64,
) -> Vec<(&'static str, Vec<u8>)> {
    let dir = std::env::temp_dir().join(format!("dpp-status-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = dir.join("k");
    std::fs::write(&key, dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
    let list: Vec<String> = revoked.iter().map(|s| s.to_string()).collect();
    dpp::status::sign_status(latest, &list, 30, "тест", &key, &dir).unwrap();
    let mut body: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("release-status.json")).unwrap()).unwrap();
    if issued_offset != 0 {
        // Пересобираем с другим временем выпуска и заново подписываем.
        body["issued_at"] = json!(body["issued_at"].as_i64().unwrap() + issued_offset);
        let bytes = serde_json::to_vec(&body).unwrap();
        let sig =
            dpp::release::sign_manifest(&bytes, &dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
        std::fs::write(dir.join("release-status.json"), &bytes).unwrap();
        std::fs::write(
            dir.join("release-status.sig.json"),
            serde_json::to_vec(&json!({"signatures": [sig]})).unwrap(),
        )
        .unwrap();
    }
    let out = vec![
        (
            "release-status.json",
            std::fs::read(dir.join("release-status.json")).unwrap(),
        ),
        (
            "release-status.sig.json",
            std::fs::read(dir.join("release-status.sig.json")).unwrap(),
        ),
    ];
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn release_status_revokes_versions_and_spreads_through_the_family() {
    let sk = dpp::crypto::generate_signing_key();
    dpp::update_share::add_test_trusted_key(&dpp::crypto::public_key_b64(&sk));
    let (a1, a2, _g) = two_device_family().await;
    assert_eq!(a1.get("/api/update/status").await["state"], "unknown");

    // Чужая подпись: статус не принимается, состояние остаётся неизвестным.
    let stranger = dpp::crypto::generate_signing_key();
    let forged = serve_mirror(signed_status_files(
        &stranger,
        "9.9.9",
        &[dpp::update::CURRENT_VERSION],
        0,
    ))
    .await;
    a1.put("/api/update/mirrors", json!({"custom": [forged]}))
        .await;
    let r = a1.post("/api/update/status/refresh", json!({})).await;
    assert_eq!(r["adopted"], 0);
    assert_eq!(r["state"], "unknown");

    // Настоящий статус: текущая версия отозвана.
    let real = serve_mirror(signed_status_files(
        &sk,
        "9.9.9",
        &[dpp::update::CURRENT_VERSION, "v9.9.8"],
        0,
    ))
    .await;
    a1.put("/api/update/mirrors", json!({"custom": [real.clone()]}))
        .await;
    let r = a1.post("/api/update/status/refresh", json!({})).await;
    assert_eq!(r["state"], "revoked");
    assert_eq!(r["latest"], "9.9.9");
    assert_eq!(r["update_available"], true);

    // Второе устройство семьи без своих зеркал получает статус от первого.
    let r2 = a2.post("/api/update/status/refresh", json!({})).await;
    assert_eq!(
        r2["state"], "revoked",
        "статус дошёл через устройство семьи: {r2}"
    );
    assert!(r2["source"].as_str().unwrap().starts_with("device:"));

    // Более старый статус не откатывает новый.
    let old = serve_mirror(signed_status_files(&sk, "0.2.3", &[], -5000)).await;
    a1.put("/api/update/mirrors", json!({"custom": [old]}))
        .await;
    assert_eq!(
        a1.post("/api/update/status/refresh", json!({})).await["state"],
        "revoked"
    );

    // Отозванная версия не проходит проверку установки, даже с верной подписью.
    stage_signed_release(&a1, "9.9.8").await;
    let (c, _) = a1.post_status("/api/update/verify-staged", json!({})).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = a1
        .post_status("/api/update/install-staged", json!({}))
        .await;
    assert_eq!(c, install_refusal());
}

#[tokio::test]
async fn desktop_shortcut_finds_the_running_node_and_stale_sessions_are_ignored() {
    let n = TestNode::start("N").await;
    let dir = n.node.data_dir.clone();
    // Нет файла сеанса: узла нет.
    assert!(dpp::desktop::running_url(&dir).await.is_none());
    // Файл сеанса работающего узла: адрес окна с токеном.
    let port: u16 = n.local.rsplit(':').next().unwrap().parse().unwrap();
    dpp::desktop::write_session(&dir, port, &n.node.local_token);
    let url = dpp::desktop::running_url(&dir)
        .await
        .expect("работающий узел найден");
    assert!(url.contains(&format!("127.0.0.1:{port}")) && url.contains(&n.node.local_token));
    // Устаревший файл (узел остановлен или токен другой) не принимается.
    dpp::desktop::write_session(&dir, port, "wrong-token");
    assert!(dpp::desktop::running_url(&dir).await.is_none());
    dpp::desktop::write_session(&dir, 1, &n.node.local_token);
    assert!(dpp::desktop::running_url(&dir).await.is_none());
    dpp::desktop::remove_session(&dir);
    assert!(dpp::desktop::running_url(&dir).await.is_none());
}

#[tokio::test]
async fn local_media_list_shows_the_folder_and_reveal_checks_the_file() {
    let n = TestNode::start("N").await;
    let dir = std::env::temp_dir().join(format!("dpp-media-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.mp3");
    std::fs::write(&file, b"x").unwrap();
    {
        let conn = n.node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES('lm-1','song.mp3',?1,'audio',1,0,'now')",
            rusqlite::params![file.display().to_string()],
        ).unwrap();
        conn.execute(
            "INSERT INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES('lm-2','gone.mp3',?1,'audio',1,0,'now')",
            rusqlite::params![dir.join("gone.mp3").display().to_string()],
        ).unwrap();
    }
    let list = n.get("/api/media/local").await;
    let items = list["items"].as_array().unwrap();
    let first = items.iter().find(|i| i["id"] == "lm-1").unwrap();
    assert_eq!(first["folder"], dir.display().to_string());
    let (c, _) = n
        .post_status("/api/media/local/lm-2/reveal", json!({}))
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND, "файл удалён с диска");
    let (c, _) = n
        .post_status("/api/media/local/nope/reveal", json!({}))
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn background_mode_follows_tray_support_by_default_and_is_switchable() {
    let n = TestNode::start("N").await;
    assert_eq!(
        n.get("/api/app/background").await["background"],
        dpp::tray::supported(),
        "по умолчанию крестик оставляет узел в трее там, где значок есть"
    );
    assert_eq!(
        n.put("/api/app/background", json!({"background": true}))
            .await["background"],
        true
    );
    assert!(dpp::desktop::background_enabled(&n.node));
    assert_eq!(
        n.put("/api/app/background", json!({"background": false}))
            .await["background"],
        false
    );
    assert!(!dpp::desktop::background_enabled(&n.node));
    assert_eq!(
        n.post(
            "/api/app/keep-running",
            json!({"keep_running_on_close": true})
        )
        .await["keep_running_on_close"],
        true
    );
    assert!(
        dpp::desktop::background_enabled(&n.node),
        "явный выбор пользователя сохраняется"
    );
    let (c, _) = n
        .put_status("/api/app/background", json!({"background": "yes"}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);

    // Прежний ключ `desktop_background` читается, если новой настройки ещё нет.
    let fresh = TestNode::start("N").await;
    fresh
        .node
        .set_setting(dpp::desktop::KEEP_RUNNING_SETTING, "")
        .ok();
    let conn = fresh.node.db.lock().unwrap();
    let _ = conn.execute(
        "DELETE FROM settings WHERE key = ?1",
        rusqlite::params![dpp::desktop::KEEP_RUNNING_SETTING],
    );
    drop(conn);
    fresh
        .node
        .set_setting(dpp::desktop::BACKGROUND_SETTING, "false")
        .ok();
    assert!(!dpp::desktop::background_enabled(&fresh.node));
    fresh
        .node
        .set_setting(dpp::desktop::BACKGROUND_SETTING, "true")
        .ok();
    assert!(
        dpp::desktop::background_enabled(&fresh.node),
        "прежнее имя настройки учитывается"
    );
}

/// `DPP_TRASH_DIR` общий для процесса: тесты корзины выполняются по очереди.
static TRASH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn local_media_can_be_trashed_in_groups_and_imported_for_sharing() {
    let _trash_guard = TRASH_LOCK.lock().await;
    let trash =
        std::env::temp_dir().join(format!("dpp-trash-test-{}", dpp::crypto::random_token()));
    std::env::set_var("DPP_TRASH_DIR", &trash);
    let n = TestNode::start("N").await;
    let dir = std::env::temp_dir().join(format!("dpp-media-t-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ids = Vec::new();
    for (i, name) in ["a.mp3", "b.mp3"].iter().enumerate() {
        let f = dir.join(name);
        std::fs::write(&f, format!("music {i}")).unwrap();
        let id = format!("t-{i}");
        n.node.db.lock().unwrap().execute(
            "INSERT INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES(?1,?2,?3,'audio',8,0,'now')",
            rusqlite::params![id, name, f.display().to_string()],
        ).unwrap();
        ids.push(id);
    }
    // Передача в хранилище файлов: файл читается с диска, попадает в список файлов.
    let imp = n
        .post(
            &format!("/api/media/local/{}/import", ids[0]),
            json!({"share": false}),
        )
        .await;
    assert_eq!(imp["name"], "a.mp3");
    assert!(imp["file_id"].as_str().unwrap().len() > 8);
    let files = n.get("/api/files").await;
    assert!(files.to_string().contains("a.mp3"));
    let (c, _) = n
        .post_status("/api/media/local/nope/import", json!({}))
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);

    // Групповое удаление в корзину: оба файла исчезают с диска и из библиотеки; несуществующий id не мешает.
    let mut all = ids.clone();
    all.push("nope".to_string());
    let r = n.post("/api/media/local/trash", json!({"ids": all})).await;
    assert_eq!(r["trashed"], 2);
    assert!(!dir.join("a.mp3").exists() && !dir.join("b.mp3").exists());
    assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 2);
    let list = n.get("/api/media/local").await;
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["id"] != "t-0" && i["id"] != "t-1"));
    let (c, _) = n
        .post_status("/api/media/local/trash", json!({"ids": []}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);

    // Детское устройство ничего не удаляет и не отправляет.
    n.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    n.put("/api/roles/policy", json!({"role": "child"})).await;
    let (c, _) = n
        .post_status("/api/media/local/trash", json!({"ids": ["t-0"]}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = n
        .post_status("/api/media/local/t-0/import", json!({}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    std::env::remove_var("DPP_TRASH_DIR");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&trash);
}

/// Теги аудио (исполнитель, альбом, обложка, длительность) разбираются в фоне и попадают в список.
#[tokio::test]
async fn local_media_audio_tags_and_cover_are_indexed_in_background() {
    let n = TestNode::start("N").await;
    let dir = std::env::temp_dir().join(format!("dpp-tags-t-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    fn frame(id: &str, payload: &[u8]) -> Vec<u8> {
        let l = payload.len() as u32;
        let mut v = id.as_bytes().to_vec();
        v.extend_from_slice(&[
            ((l >> 21) & 0x7F) as u8,
            ((l >> 14) & 0x7F) as u8,
            ((l >> 7) & 0x7F) as u8,
            (l & 0x7F) as u8,
            0,
            0,
        ]);
        v.extend_from_slice(payload);
        v
    }
    let text = |id: &str, s: &str| {
        let mut p = vec![3u8];
        p.extend_from_slice(s.as_bytes());
        frame(id, &p)
    };
    let png = [0x89u8, b'P', b'N', b'G', 9, 9, 9, 9];
    let mut apic = vec![0u8];
    apic.extend_from_slice(b"image/png\0");
    apic.push(3);
    apic.push(0);
    apic.extend_from_slice(&png);
    let mut frames = Vec::new();
    frames.extend(text("TIT2", "Утренний свет"));
    frames.extend(text("TPE1", "Тихий Дом"));
    frames.extend(text("TALB", "Каменные тени"));
    frames.extend(frame("APIC", &apic));
    let l = frames.len() as u32;
    let mut file = b"ID3\x04\x00\x00".to_vec();
    file.extend_from_slice(&[
        ((l >> 21) & 0x7F) as u8,
        ((l >> 14) & 0x7F) as u8,
        ((l >> 7) & 0x7F) as u8,
        (l & 0x7F) as u8,
    ]);
    file.extend(frames);
    file.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    file.extend(vec![0u8; 16_000]);
    let tagged = dir.join("track.mp3");
    std::fs::write(&tagged, &file).unwrap();
    let plain = dir.join("plain.mp3");
    std::fs::write(&plain, b"not really an mp3").unwrap();
    for (id, f) in [("tg-1", &tagged), ("tg-2", &plain)] {
        n.node.db.lock().unwrap().execute(
            "INSERT INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES(?1,?2,?3,'audio',100,0,'now')",
            rusqlite::params![id, f.file_name().unwrap().to_string_lossy().to_string(), f.display().to_string()],
        ).unwrap();
    }
    // Первый запрос запускает разбор; ждём, пока он закончится.
    let mut items = Value::Null;
    for _ in 0..50 {
        let r = n.get("/api/media/local").await;
        if r["tags_pending"] == 0 {
            items = r["items"].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let find = |id: &str| {
        items
            .as_array()
            .expect("tags indexed in time")
            .iter()
            .find(|i| i["id"] == id)
            .unwrap()
            .clone()
    };
    let t = find("tg-1");
    assert_eq!(t["tag_title"], "Утренний свет");
    assert_eq!(t["artist"], "Тихий Дом");
    assert_eq!(t["album"], "Каменные тени");
    assert!(t["duration"].as_f64().unwrap() > 0.0);
    assert_eq!(t["cover_url"], "/api/media/local/tg-1/cover");
    // Файл без тегов остаётся в списке с пустыми полями, обложки нет.
    let p = find("tg-2");
    assert_eq!(p["artist"], "");
    assert!(p["cover_url"].is_null());
    // Обложка отдаётся как картинка.
    let resp = n
        .client
        .get(format!("{}/api/media/local/tg-1/cover", n.local))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "image/png");
    assert_eq!(resp.bytes().await.unwrap().as_ref(), &png);
    let (c, _) = n.get_status("/api/media/local/tg-2/cover").await;
    assert_eq!(c, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Фото из папок фоторамки можно отправить в корзину и в «Поделиться»; чужие пути не принимаются.
#[tokio::test]
async fn photos_can_be_trashed_and_imported_only_inside_photo_folders() {
    let _trash_guard = TRASH_LOCK.lock().await;
    let trash =
        std::env::temp_dir().join(format!("dpp-ptrash-test-{}", dpp::crypto::random_token()));
    std::env::set_var("DPP_TRASH_DIR", &trash);
    let n = TestNode::start("N").await;
    let dir = std::env::temp_dir().join(format!("dpp-photos-t-{}", dpp::crypto::random_token()));
    let outside =
        std::env::temp_dir().join(format!("dpp-photos-out-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let inside_file = dir.join("a.jpg");
    let outside_file = outside.join("b.jpg");
    std::fs::write(&inside_file, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
    std::fs::write(&outside_file, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
    n.post(
        "/api/photos/folders",
        json!({"folders": [dir.display().to_string()]}),
    )
    .await;
    let frame = n.get("/api/photos/frame").await;
    let first = &frame["photos"][0];
    assert_eq!(first["size"], 7);
    assert!(first["mtime"].as_u64().unwrap() > 0);

    let imp = n
        .post(
            "/api/photos/import",
            json!({"path": inside_file.display().to_string(), "share": false}),
        )
        .await;
    assert_eq!(imp["name"], "a.jpg");
    let (c, _) = n
        .post_status(
            "/api/photos/import",
            json!({"path": outside_file.display().to_string()}),
        )
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);

    let r = n.post("/api/photos/trash", json!({"paths": [inside_file.display().to_string(), outside_file.display().to_string()]})).await;
    assert_eq!(r["trashed"], 1);
    assert!(!inside_file.exists());
    assert!(
        outside_file.exists(),
        "файл вне папок фоторамки не трогается"
    );
    std::env::remove_var("DPP_TRASH_DIR");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
    let _ = std::fs::remove_dir_all(&trash);
}

#[tokio::test]
async fn reach_is_opt_in_and_upnp_mapping_feeds_contact_addresses() {
    use axum::{
        routing::{get, post},
        Router,
    };

    let a = TestNode::start("A").await;
    let st = a.get("/api/reach").await;
    assert_eq!(st["enabled"], false);
    assert_eq!(st["addresses"].as_array().unwrap().len(), 0);

    // Поддельный роутер: описание устройства и управление службой.
    let desc = "<root><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl</controlURL></service></root>";
    let app = Router::new()
        .route("/desc.xml", get(move || async move { desc }))
        .route(
            "/ctl",
            post(|headers: axum::http::HeaderMap| async move {
                let action = headers
                    .get("soapaction")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                if action.contains("GetExternalIPAddress") {
                    "<NewExternalIPAddress>8.8.4.4</NewExternalIPAddress>".to_string()
                } else {
                    "<ok/>".to_string()
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // Пока владелец не включил, адреса не добавляются даже при найденном роутере.
    dpp::reach::apply_gateway(
        &a.node,
        &format!("http://127.0.0.1:{port}/desc.xml"),
        "192.168.1.50",
    )
    .await;
    assert_eq!(
        a.get("/api/reach").await["addresses"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    a.node.set_setting("reach_enabled", "1").unwrap();
    let st = a.get("/api/reach").await;
    assert_eq!(st["upnp"]["state"], "mapped");
    let addr = st["addresses"][0].as_str().unwrap();
    assert!(addr.starts_with("http://8.8.4.4:"), "{addr}");
    assert_eq!(
        st["upnp"]["external"].as_str().unwrap(),
        addr.trim_start_matches("http://")
    );
}

#[tokio::test]
async fn family_relay_forwards_contact_requests_to_device_behind_nat() {
    let h = TestNode::start("Hub").await;
    let mut b = TestNode::start("Behind").await;
    let guest = TestNode::start("Guest").await;
    create_network(&h).await;
    let code = invite_code(&h).await;
    join_with_approval(&h, &b, &code).await;

    // По умолчанию всё выключено: хаб не отвечает на /t/.
    let raw = reqwest::Client::new();
    let off = raw
        .post(format!("{}/t/{}/api/peer/contact/status", h.peer, b.id()))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(off.status(), StatusCode::NOT_FOUND);

    h.post("/api/tunnel", json!({"hub": true})).await;
    b.post("/api/tunnel", json!({"client": true})).await;
    let mut connected = false;
    for _ in 0..50 {
        if b.get("/api/tunnel").await["connected_hubs"]
            .as_array()
            .unwrap()
            .len()
            == 1
        {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected, "device must connect to the family relay");
    assert_eq!(
        h.get("/api/tunnel").await["hub_devices"][0]["device_id"],
        b.id().as_str()
    );

    // Через хаб идут только пути контактов.
    let blocked = raw
        .post(format!("{}/t/{}/api/peer/sync/pull", h.peer, b.id()))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
    // Ответ устройства (здесь — отказ без подписи) возвращается через хаб как есть.
    let unsigned = raw
        .post(format!("{}/t/{}/api/peer/contact/status", h.peer, b.id()))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);

    // Код контакта устройства за NAT теперь содержит адрес через хаб.
    let contact_code = b.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    // Настоящий peer-порт устройства закрываем: напрямую до него не достучаться.
    b.handles[1].abort();
    tokio::time::sleep(Duration::from_millis(200)).await;

    create_network(&guest).await;
    guest
        .post(
            "/api/contacts/request",
            json!({"code": contact_code, "intro": "Привет через хаб"}),
        )
        .await;
    let list = b.get("/api/contacts").await;
    assert_eq!(list["contacts"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list["contacts"][0]["intro"], "Привет через хаб");
    b.stop();
}

#[tokio::test]
async fn friend_relay_forwards_contact_requests_to_neighbor_behind_nat() {
    let hub = TestNode::start("Neighbor").await; // сосед с доступным адресом
    let mut a = TestNode::start("Behind").await; // мы за роутером
    let stranger = TestNode::start("Stranger").await;
    create_network(&hub).await;
    create_network(&a).await;
    create_network(&stranger).await;

    // Мы познакомились с соседом, он принял нас и перевёл в друзья.
    let hub_code = hub.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    a.post(
        "/api/contacts/request",
        json!({"code": hub_code, "intro": "Мы из соседнего дома"}),
    )
    .await;
    let aid = first_contact(&hub).await;
    let hid = first_contact(&a).await;
    hub.post(
        &format!("/api/contacts/{aid}/accept"),
        json!({"trial_days": 7}),
    )
    .await;
    hub.post(
        &format!("/api/contacts/{aid}/promote"),
        json!({"relation": "friend"}),
    )
    .await;
    a.post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    assert_eq!(
        a.get("/api/contacts").await["contacts"][0]["status"],
        "friend"
    );

    // Без согласия соседа его устройство не работает посредником.
    a.post("/api/tunnel", json!({"client": true})).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(
        a.get("/api/tunnel").await["connected_contact_hubs"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    hub.post("/api/tunnel", json!({"hub_contacts": true})).await;
    // Подключение повторяется раз в минуту; здесь запускаем проверку сразу.
    dpp::tunnel::maintenance(&a.node).await;
    let mut connected = false;
    for _ in 0..50 {
        if a.get("/api/tunnel").await["connected_contact_hubs"]
            .as_array()
            .unwrap()
            .len()
            == 1
        {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected, "device must connect to the neighbor's relay");

    // Посторонний стучится на наш адрес; напрямую до нас не достучаться, запрос идёт через соседа.
    let contact_code = a.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    a.handles[1].abort();
    tokio::time::sleep(Duration::from_millis(200)).await;
    stranger
        .post(
            "/api/contacts/request",
            json!({"code": contact_code, "intro": "Привет через соседа"}),
        )
        .await;
    let list = a.get("/api/contacts").await;
    let intros: Vec<String> = list["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["intro"].as_str().unwrap_or("").to_string())
        .collect();
    assert!(intros.iter().any(|i| i == "Привет через соседа"), "{list}");
    a.stop();
}

#[tokio::test]
async fn contact_requests_are_encrypted_and_plaintext_is_refused_afterwards() {
    let (host, guest, gid, hid) = host_and_guest_with_request("Привет, это Иван").await;
    host.post(
        &format!("/api/contacts/{gid}/accept"),
        json!({"trial_days": 7}),
    )
    .await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    let sent = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "секретный текст"}),
        )
        .await;
    assert_eq!(sent["delivered"], true);
    assert!(guest
        .get(&format!("/api/contacts/{hid}/messages"))
        .await
        .to_string()
        .contains("секретный текст"));

    // После первого шифрованного обмена хозяин помнит: гость умеет шифровать. Открытый запрос от гостя отклоняется.
    let guest_key: String = guest
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT public_key FROM family_contact_keys WHERE retired=0 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(dpp::contact_enc::peer_supports(&host.node, &guest_key));
    let raw = reqwest::Client::new();
    let plain = raw
        .post(format!("{}/api/peer/contact/message", host.peer))
        .header("x-dpp-device-id", &guest_key)
        .header("content-type", "application/json")
        .body(r#"{"body":"открытым текстом"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(plain.status(), StatusCode::BAD_REQUEST);
    assert!(plain
        .text()
        .await
        .unwrap()
        .contains("encryption is required"));
    // Чужой шифртекст (мусор) тоже не проходит и ничего не раскрывает.
    let junk = raw
        .post(format!("{}/api/peer/contact/message", host.peer))
        .header("x-dpp-device-id", &guest_key)
        .header("x-dpp-enc", "1")
        .header("x-dpp-recipient", "unknown")
        .body(vec![1u8; 64])
        .send()
        .await
        .unwrap();
    assert_eq!(junk.status(), StatusCode::BAD_REQUEST);
}

/// Фото можно отправить в «Документы» (копия в файлы с меткой) и вернуть обратно; в списке фото оно помечено.
#[tokio::test]
async fn photo_can_be_sent_to_documents_and_marked_in_the_photo_list() {
    let n = TestNode::start("N").await;
    let dir = std::env::temp_dir().join(format!("dpp-photos-doc-{}", dpp::crypto::random_token()));
    let outside =
        std::env::temp_dir().join(format!("dpp-photos-docout-{}", dpp::crypto::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let scan = dir.join("passport-scan.jpg");
    let holiday = dir.join("holiday.jpg");
    let stranger = outside.join("x.jpg");
    for f in [&scan, &holiday, &stranger] {
        std::fs::write(
            f,
            [
                0xFF,
                0xD8,
                0xFF,
                0xE0,
                9,
                9,
                9,
                f.display().to_string().len() as u8,
            ],
        )
        .unwrap();
    }
    n.post(
        "/api/photos/folders",
        json!({"folders": [dir.display().to_string()]}),
    )
    .await;
    let is_doc = |frame: &Value, name: &str| {
        frame["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()["document"]
            .as_bool()
            .unwrap()
    };
    let frame = n.get("/api/photos/frame").await;
    assert!(!is_doc(&frame, "passport-scan.jpg"));

    let r = n.post("/api/photos/documents", json!({"paths": [scan.display().to_string(), stranger.display().to_string()], "on": true})).await;
    assert_eq!(r["done"], 1);
    assert_eq!(
        r["failed"].as_array().unwrap().len(),
        1,
        "фото вне папок фоторамки не принимается"
    );
    let frame = n.get("/api/photos/frame").await;
    assert!(is_doc(&frame, "passport-scan.jpg"));
    assert!(!is_doc(&frame, "holiday.jpg"));
    assert!(scan.exists(), "оригинал остаётся на месте");
    let files = n.get("/api/files").await;
    let copy = files["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "passport-scan.jpg")
        .expect("копия в файлах");
    assert!(copy["tags"]
        .as_str()
        .unwrap()
        .split(',')
        .any(|t| t == "document"));

    // Повторная отправка ничего не дублирует.
    n.post(
        "/api/photos/documents",
        json!({"paths": [scan.display().to_string()]}),
    )
    .await;
    let files = n.get("/api/files").await;
    assert_eq!(
        files["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["name"] == "passport-scan.jpg")
            .count(),
        1
    );

    // Возврат: метка снимается и с фото, и с файла; сам файл остаётся в хранилище.
    n.post(
        "/api/photos/documents",
        json!({"paths": [scan.display().to_string()], "on": false}),
    )
    .await;
    assert!(!is_doc(
        &n.get("/api/photos/frame").await,
        "passport-scan.jpg"
    ));
    let files = n.get("/api/files").await;
    let copy = files["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "passport-scan.jpg")
        .unwrap();
    assert!(!copy["tags"]
        .as_str()
        .unwrap_or("")
        .split(',')
        .any(|t| t == "document"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

// ---------- Всегда на связи: очередь сообщений, фоновая синхронизация, автозапуск ----------

/// Две семьи в испытательном сроке: хозяин принял гостя, гость узнал о решении.
async fn trial_pair() -> (TestNode, TestNode, String, String) {
    let (host, guest, gid, hid) = host_and_guest_with_request("привет").await;
    host.post(
        &format!("/api/contacts/{gid}/accept"),
        json!({"trial_days": 7}),
    )
    .await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    (host, guest, gid, hid)
}

/// Получатель «выключен»: peer-порт закрыт (локальный интерфейс остаётся, чтобы читать его сообщения).
async fn stop_peer(n: &TestNode) {
    n.handles[1].abort();
    tokio::time::sleep(Duration::from_millis(200)).await;
}

/// Получатель снова включён на том же peer-порту.
async fn start_peer(n: &mut TestNode) {
    let port: u16 = n.peer.rsplit(':').next().unwrap().parse().unwrap();
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("rebind peer port");
    let node = Arc::clone(&n.node);
    n.handles[1] = tokio::spawn(async move {
        dpp::server::serve_peer(node, listener).await;
    });
}

fn now_secs() -> i64 {
    dpp::crypto::now_unix()
}

async fn messages_of(n: &TestNode, contact: &str) -> Vec<Value> {
    n.get(&format!("/api/contacts/{contact}/messages")).await["messages"]
        .as_array()
        .unwrap()
        .clone()
}

fn count_text(msgs: &[Value], text: &str) -> usize {
    msgs.iter().filter(|m| m["body"] == text).count()
}

#[tokio::test]
async fn queued_contact_message_is_delivered_exactly_once_after_the_receiver_returns() {
    let (host, mut guest, gid, hid) = trial_pair().await;
    stop_peer(&guest).await;
    let sent = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "Ждём ответа"}),
        )
        .await;
    assert_eq!(sent["delivered"], false);
    assert_eq!(sent["status"], "queued");
    let mid = sent["id"].as_str().unwrap().to_string();
    let msgs = messages_of(&host, &gid).await;
    let m = msgs.iter().find(|m| m["id"] == mid.as_str()).unwrap();
    assert_eq!(
        (m["status"].as_str(), m["attempts"].as_i64()),
        (Some("queued"), Some(1))
    );
    assert!(
        m["last_error"].as_str().unwrap().len() > 3,
        "причина ошибки сохранена: {m}"
    );
    assert!(
        m["next_retry_at"].as_i64().unwrap() > now_secs(),
        "следующий повтор в будущем"
    );

    // Рано: срок повтора (1 минута) не подошёл, попытки нет.
    dpp::contacts::process_queue(&host.node, now_secs()).await;
    let m = &messages_of(&host, &gid).await[0];
    assert_eq!(
        (m["status"].as_str(), m["attempts"].as_i64()),
        (Some("queued"), Some(1))
    );

    // Получатель снова в сети: через минуту проход очереди доставляет сообщение.
    start_peer(&mut guest).await;
    dpp::contacts::process_queue(&host.node, now_secs() + 61).await;
    let m = messages_of(&host, &gid)
        .await
        .into_iter()
        .find(|m| m["id"] == mid.as_str())
        .unwrap();
    assert_eq!(
        (
            m["status"].as_str(),
            m["delivered"].as_bool(),
            m["attempts"].as_i64()
        ),
        (Some("delivered"), Some(true), Some(2))
    );
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Ждём ответа"),
        1
    );

    // Дальше сообщение не переотправляется.
    dpp::contacts::process_queue(&host.node, now_secs() + 4000).await;
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Ждём ответа"),
        1
    );

    // Повтор того же сообщения (ответ не дошёл до отправителя) получатель отбрасывает по идентификатору.
    host.node
        .db
        .lock()
        .unwrap()
        .execute("UPDATE family_contact_messages SET status='queued', delivered=0, next_retry_at=0 WHERE message_id=?1", rusqlite::params![mid])
        .unwrap();
    dpp::contacts::process_queue(&host.node, now_secs() + 10).await;
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Ждём ответа"),
        1,
        "дубликат отброшен"
    );
    assert_eq!(
        messages_of(&host, &gid)
            .await
            .iter()
            .find(|m| m["id"] == mid.as_str())
            .unwrap()["status"],
        "delivered"
    );
}

#[tokio::test]
async fn manual_retry_resends_a_queued_message_once() {
    let (host, mut guest, gid, hid) = trial_pair().await;
    stop_peer(&guest).await;
    let sent = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "Повтори меня"}),
        )
        .await;
    let mid = sent["id"].as_str().unwrap().to_string();
    let url = format!("/api/contacts/{gid}/messages/{mid}/retry");

    // Получатель всё ещё недоступен: остаётся в очереди, счётчик растёт.
    let r = host.post(&url, json!({})).await;
    assert_eq!(
        (
            r["delivered"].as_bool(),
            r["status"].as_str(),
            r["attempts"].as_i64()
        ),
        (Some(false), Some("queued"), Some(2))
    );

    start_peer(&mut guest).await;
    let r = host.post(&url, json!({})).await;
    assert_eq!(
        (r["delivered"].as_bool(), r["status"].as_str()),
        (Some(true), Some("delivered"))
    );
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Повтори меня"),
        1
    );

    // Доставленное повторять нельзя, неизвестные сообщение и контакт не находятся.
    let (c, _) = host.post_status(&url, json!({})).await;
    assert_eq!(c, StatusCode::CONFLICT);
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/{gid}/messages/nope/retry"),
            json!({}),
        )
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);
    let (c, _) = host
        .post_status(
            &format!("/api/contacts/nope/messages/{mid}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(c, StatusCode::NOT_FOUND);

    // Детское устройство повторы не запускает.
    host.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    host.put("/api/roles/policy", json!({"role": "child"}))
        .await;
    let (c, _) = host.post_status(&url, json!({})).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn contact_message_fails_after_seven_days_and_can_be_retried_by_hand() {
    let (host, mut guest, gid, hid) = trial_pair().await;
    stop_peer(&guest).await;
    let mid = host
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "Долгое ожидание"}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Паузы растут: после второй неудачи следующий повтор не раньше чем через 2 минуты.
    let second = now_secs() + 61;
    dpp::contacts::process_queue(&host.node, second).await;
    let m = messages_of(&host, &gid)
        .await
        .into_iter()
        .find(|m| m["id"] == mid.as_str())
        .unwrap();
    assert_eq!(m["attempts"], 2);
    assert_eq!(m["next_retry_at"].as_i64().unwrap(), second + 120);

    // Через 7 дней: «не удалось», дальнейших попыток нет.
    let late = now_secs() + dpp::contacts::MESSAGE_TTL_SECS + 10;
    dpp::contacts::process_queue(&host.node, late).await;
    let m = messages_of(&host, &gid)
        .await
        .into_iter()
        .find(|m| m["id"] == mid.as_str())
        .unwrap();
    assert_eq!(
        (m["status"].as_str(), m["delivered"].as_bool()),
        (Some("failed"), Some(false))
    );
    start_peer(&mut guest).await;
    dpp::contacts::process_queue(&host.node, late + 4000).await;
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Долгое ожидание"),
        0,
        "после срока очередь молчит"
    );

    // Ручной повтор даёт новую неделю и доставляет.
    let r = host
        .post(
            &format!("/api/contacts/{gid}/messages/{mid}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(r["status"], "delivered");
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "Долгое ожидание"),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_sending_family_device_retries_and_delivery_state_reaches_the_other_one() {
    let (a1, a2, guest) = two_device_family().await;
    let code = a1.get("/api/contacts/code").await["code"]
        .as_str()
        .unwrap()
        .to_string();
    guest
        .post(
            "/api/contacts/request",
            json!({"code": code, "intro": "сосед"}),
        )
        .await;
    let hid = first_contact(&guest).await;
    let gid = first_contact(&a1).await;
    a1.post(&format!("/api/contacts/{gid}/accept"), json!({}))
        .await;
    guest
        .post(&format!("/api/contacts/{hid}/refresh"), json!({}))
        .await;
    let mut guest = guest;
    stop_peer(&guest).await;
    let mid = a1
        .post(
            &format!("/api/contacts/{gid}/messages"),
            json!({"body": "С первого устройства"}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    a2.sync_all().await;
    let seen = messages_of(&a2, &gid)
        .await
        .into_iter()
        .find(|m| m["id"] == mid.as_str())
        .unwrap();
    assert_eq!(
        seen["status"], "queued",
        "второе устройство видит сообщение в очереди"
    );

    start_peer(&mut guest).await;
    // Второе устройство чужую очередь не трогает.
    dpp::contacts::process_queue(&a2.node, now_secs() + 100).await;
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "С первого устройства"),
        0
    );
    dpp::contacts::process_queue(&a1.node, now_secs() + 100).await;
    assert_eq!(
        count_text(&messages_of(&guest, &hid).await, "С первого устройства"),
        1
    );
    a2.sync_all().await;
    let seen = messages_of(&a2, &gid)
        .await
        .into_iter()
        .find(|m| m["id"] == mid.as_str())
        .unwrap();
    assert_eq!(
        (seen["status"].as_str(), seen["delivered"].as_bool()),
        (Some("delivered"), Some(true))
    );
}

#[tokio::test]
async fn sync_interval_defaults_to_five_minutes_has_a_floor_and_zero_disables() {
    let n = TestNode::start("N").await;
    let v = n.get("/api/sync/settings").await;
    assert_eq!(
        (v["sync_interval_secs"].as_u64(), v["enabled"].as_bool()),
        (Some(300), Some(true))
    );
    assert_eq!(
        n.post("/api/sync/settings", json!({"sync_interval_secs": 5}))
            .await["sync_interval_secs"],
        30,
        "минимум 30 секунд"
    );
    assert_eq!(
        n.put("/api/sync/settings", json!({"sync_interval_secs": 600}))
            .await["sync_interval_secs"],
        600
    );
    assert!(dpp::sync::background_due(600, now_secs() - 601, now_secs()));
    assert!(!dpp::sync::background_due(
        600,
        now_secs() - 100,
        now_secs()
    ));
    let off = n
        .post("/api/sync/settings", json!({"sync_interval_secs": 0}))
        .await;
    assert_eq!(
        (off["sync_interval_secs"].as_u64(), off["enabled"].as_bool()),
        (Some(0), Some(false))
    );
    assert_eq!(dpp::sync::sync_interval_secs(&n.node), 0);
    assert!(
        !dpp::sync::background_due(0, 0, now_secs()),
        "ноль: фоновая синхронизация выключена"
    );
    assert_eq!(
        dpp::sync::background_sync_once(&n.node).await,
        dpp::sync::BgSyncOutcome::Disabled
    );
    let (c, _) = n
        .post_status("/api/sync/settings", json!({"sync_interval_secs": "часто"}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);
    // Детское устройство интервал не меняет.
    n.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    n.put("/api/roles/policy", json!({"role": "child"})).await;
    let (c, _) = n
        .post_status("/api/sync/settings", json!({"sync_interval_secs": 60}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn background_sync_pulls_family_changes_and_does_not_overlap_manual_runs() {
    let (a1, a2, _guest) = two_device_family().await;
    a1.post("/api/sync/settings", json!({"sync_interval_secs": 60}))
        .await;
    a1.post("/api/tasks", json!({"title": "Купить хлеб"})).await;
    let first = dpp::sync::background_sync_once(&a2.node).await;
    match first {
        dpp::sync::BgSyncOutcome::Done {
            peers,
            failed,
            pulled,
            ..
        } => {
            assert_eq!((peers, failed), (1, 0));
            assert!(pulled > 0, "фоновый проход подтянул изменения");
        }
        other => panic!("ожидался проход синхронизации: {other:?}"),
    }
    assert!(a2
        .get("/api/tasks")
        .await
        .to_string()
        .contains("Купить хлеб"));

    // Занятая метка (идёт ручной или другой фоновый проход): фоновый проход пропускается.
    let held = dpp::sync::BgSyncGuard::acquire(&a2.node.bg_sync).expect("метка свободна");
    assert_eq!(
        dpp::sync::background_sync_once(&a2.node).await,
        dpp::sync::BgSyncOutcome::Busy
    );
    // Ручной запуск при этом работает.
    let manual = a2.post("/api/sync/run", json!({})).await;
    assert!(manual["results"].is_array());
    drop(held);
    assert!(matches!(
        dpp::sync::background_sync_once(&a2.node).await,
        dpp::sync::BgSyncOutcome::Done { .. }
    ));
}

#[tokio::test]
async fn autostart_and_keep_running_are_adult_only_and_report_the_real_state() {
    let file = std::env::temp_dir().join(format!(
        "dpp-autostart-test-{}.txt",
        dpp::crypto::random_token()
    ));
    // Подмена реестра работает только в отладочной сборке или с `--features test-hooks`; реестр Windows тест не трогает.
    std::env::set_var("DPP_TEST_AUTOSTART_FILE", &file);
    if !dpp::platform::autostart_test_override_active() {
        // Например, `cargo test --release` без test-hooks: включение записало бы в настоящий HKCU\...\Run.
        std::env::remove_var("DPP_TEST_AUTOSTART_FILE");
        eprintln!("SKIP autostart test: registry override is not active in this build (use debug or --features test-hooks)");
        return;
    }
    let n = TestNode::start("N").await;
    let v = n.get("/api/autostart").await;
    assert_eq!(
        (
            v["supported"].as_bool(),
            v["enabled"].as_bool(),
            v["autostart_enabled"].as_bool()
        ),
        (Some(true), Some(false), Some(false))
    );
    let on = n.post("/api/autostart", json!({"enabled": true})).await;
    assert_eq!(
        (on["enabled"].as_bool(), on["autostart_enabled"].as_bool()),
        (Some(true), Some(true))
    );
    let cmd = std::fs::read_to_string(&file).unwrap();
    assert!(
        cmd.contains("ui --no-window") && cmd.contains("--data-dir"),
        "{cmd}"
    );
    // Статус отражает систему: запись исчезла — выключено, хотя настройка осталась.
    std::fs::remove_file(&file).unwrap();
    assert_eq!(n.get("/api/autostart").await["enabled"], false);
    assert_eq!(
        n.post("/api/autostart", json!({"enabled": false})).await["enabled"],
        false
    );
    let (c, _) = n
        .post_status("/api/autostart", json!({"enabled": "да"}))
        .await;
    assert_eq!(c, StatusCode::BAD_REQUEST);

    // Закрытие окна: по умолчанию узел остаётся в трее; настройка переключается, прежний путь работает.
    assert_eq!(
        n.get("/api/app/keep-running").await["keep_running_on_close"],
        dpp::tray::supported()
    );
    assert_eq!(
        n.post(
            "/api/app/keep-running",
            json!({"keep_running_on_close": false})
        )
        .await["keep_running_on_close"],
        false
    );
    assert_eq!(n.get("/api/app/background").await["background"], false);
    assert!(!dpp::desktop::background_enabled(&n.node));
    n.put("/api/app/background", json!({"background": true}))
        .await;
    assert!(dpp::desktop::background_enabled(&n.node));

    // Детское устройство ничего из этого не меняет и не смотрит.
    n.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    n.put("/api/roles/policy", json!({"role": "child"})).await;
    for path in ["/api/autostart", "/api/app/keep-running"] {
        let (c, _) = n.get_status(path).await;
        assert_eq!(c, StatusCode::FORBIDDEN, "GET {path}");
    }
    let (c, _) = n
        .post_status("/api/autostart", json!({"enabled": true}))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    assert!(!file.exists(), "детская роль автозапуск не включила");
    let (c, _) = n
        .post_status(
            "/api/app/keep-running",
            json!({"keep_running_on_close": false}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    std::env::remove_var("DPP_TEST_AUTOSTART_FILE");
}

/// Обёртка над FakeOps с задержкой чтения и записи реестра: окно гонки шире, чем в настоящей системе.
/// `mode`: 0 — как FakeOps; 1 — следующая запись кладёт неверное значение (проверка после записи падает),
/// затем режим 2 — все записи падают (вернуть прежнее не удаётся).
struct SlowOps {
    inner: FakeOps,
    mode: std::sync::atomic::AtomicU8,
}

impl dpp::syshelp::SystemOps for SlowOps {
    fn is_windows(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        self.inner.is_elevated()
    }
    fn read_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<dpp::syshelp::RegValue>, String> {
        std::thread::sleep(std::time::Duration::from_millis(15));
        self.inner.read_registry(hive, path, name)
    }
    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&dpp::syshelp::RegValue>,
    ) -> Result<(), String> {
        std::thread::sleep(std::time::Duration::from_millis(15));
        use std::sync::atomic::Ordering::SeqCst;
        match self.mode.load(SeqCst) {
            1 => {
                self.mode.store(2, SeqCst);
                let wrong = dpp::syshelp::RegValue::new(dpp::syshelp::RegKind::Dword, "5");
                self.inner.write_registry(hive, path, name, Some(&wrong))
            }
            2 => Err(format!("запись {name} не удалась")),
            _ => self.inner.write_registry(hive, path, name, value),
        }
    }
    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        self.inner.run_command(argv)
    }
    fn service_info(&self, name: &str) -> Result<dpp::syshelp::ServiceInfo, String> {
        self.inner.service_info(name)
    }
    fn hibernate_enabled(&self) -> Result<bool, String> {
        self.inner.hibernate_enabled()
    }
    fn battery(&self) -> dpp::syshelp::PowerReading {
        self.inner.battery()
    }
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        self.inner.problem_devices()
    }
}

#[tokio::test]
async fn syshelp_concurrent_apply_keeps_the_original_before_and_failed_restore_stays_in_journal() {
    use dpp::syshelp;

    let a = TestNode::start("A").await;
    let ops = SlowOps {
        inner: FakeOps::new(syshelp_ac()),
        mode: std::sync::atomic::AtomicU8::new(0),
    };
    ops.inner
        .set_reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed", "1");

    // Двойной клик и пакет одновременно: прежнее «до» (1) не теряется.
    std::thread::scope(|s| {
        for i in 0..6 {
            let (node, ops) = (&a.node, &ops);
            s.spawn(move || {
                if i == 0 {
                    syshelp::apply_package(node, ops, false).unwrap();
                } else {
                    syshelp::apply_tweak(node, ops, "disable_consumer_features", false, None)
                        .unwrap();
                }
            });
        }
    });
    let journal = a.get("/api/syshelp/journal").await;
    let applies: Vec<&Value> = journal["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["tweak_id"] == "disable_consumer_features" && i["action"] == "apply")
        .collect();
    assert_eq!(
        applies.len(),
        1,
        "одно применение, остальные — already_applied: {applies:?}"
    );
    assert_eq!(applies[0]["before_value"], "dword:1");
    syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap();
    assert_eq!(
        ops.inner
            .reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );

    // Применение изменило значение не так, а вернуть сразу не удалось: запись с «до» остаётся, откат доступен.
    ops.mode.store(1, std::sync::atomic::Ordering::SeqCst);
    let err =
        syshelp::apply_tweak(&a.node, &ops, "disable_consumer_features", false, None).unwrap_err();
    assert!(
        err.message.contains("откат можно повторить"),
        "{}",
        err.message
    );
    assert_eq!(
        ops.inner
            .reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("5")
    );
    let journal = a.get("/api/syshelp/journal").await;
    let last = &journal["items"][0];
    assert_eq!(
        (last["action"].as_str(), last["status"].as_str()),
        (Some("apply"), Some("failed_restore"))
    );
    assert_eq!(last["before_value"], "dword:1");
    assert!(journal["applied"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["tweak_id"] == "disable_consumer_features"));
    ops.mode.store(0, std::sync::atomic::Ordering::SeqCst);
    let rolled =
        syshelp::rollback_tweak(&a.node, &ops, "disable_consumer_features", false).unwrap();
    assert_eq!(rolled["rolled_back"], true);
    assert_eq!(
        ops.inner
            .reg("HKCU", SYSHELP_CDM, "ContentDeliveryAllowed")
            .as_deref(),
        Some("1")
    );
}

#[tokio::test]
async fn tray_shutdown_endpoints_and_clean_stop() {
    let n = TestNode::start("N").await;
    let tray = n.get("/api/app/tray").await;
    assert_eq!(
        tray["supported"],
        dpp::tray::supported(),
        "поддержка трея сообщается вебу"
    );
    assert_eq!(tray["in_tray"], false);
    assert_eq!(tray["keep_running_on_close"], dpp::tray::supported());

    // В cargo test значок отключён (не показывается разработчику, PowerShell не запускается): «Свернуть в трей» без
    // значка — спокойный отказ 409, окно не закрывается, сессионное решение не меняется.
    assert!(dpp::tray::disabled_for_tests(), "в тестах значок отключён");
    assert_eq!(tray["shown"], false);
    let (c, v) = n.post_status("/api/app/minimize-to-tray", json!({})).await;
    if dpp::tray::supported() {
        assert_eq!(c, StatusCode::CONFLICT, "{v}");
        assert_eq!(v["code"], "tray_unavailable");
        let text = v["error"].as_str().unwrap();
        assert!(
            !text.contains("error") && !text.contains("код"),
            "спокойный текст без технических деталей: {text}"
        );
        assert_eq!(
            n.get("/api/app/tray").await["in_tray"],
            false,
            "без значка узел не уходит в фон"
        );
        assert_eq!(
            n.get("/api/app/keep-running").await["keep_running_on_close"],
            true,
            "сессионное решение не меняет настройку"
        );
    } else {
        assert_eq!(c, StatusCode::BAD_REQUEST);
    }

    assert!(!n.node.shutdown_requested());
    let (c, v) = n.post_status("/api/app/shutdown", json!({})).await;
    assert_eq!(c, StatusCode::OK, "{v}");
    assert_eq!(v["ok"], true);
    assert!(
        n.node.shutdown_requested(),
        "маршрут просит узел остановиться"
    );
}

#[tokio::test]
async fn shutdown_endpoint_stops_running_node_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let running = dpp::server::start(dpp::server::ServeOptions {
        data_dir: dir.path().to_path_buf(),
        port: 0,
        peer_port: 0,
        name: Some("StopTest".into()),
        advertise_url: None,
        open_window: false,
    })
    .await
    .unwrap();
    let port = running.local_port;
    let token = running.token.clone();
    assert!(
        dir.path().join(dpp::desktop::SESSION_FILE).exists(),
        "файл сессии создан при запуске"
    );
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("http://127.0.0.1:{port}/api/app/shutdown"))
        .header("x-dpp-token", token.clone())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let waited = tokio::time::timeout(std::time::Duration::from_secs(15), running.wait())
        .await
        .expect("узел завершился после shutdown");
    waited.unwrap();
    assert!(
        !dir.path().join(dpp::desktop::SESSION_FILE).exists(),
        "файл сессии убран при остановке"
    );
    let again = client
        .get(format!("http://127.0.0.1:{port}/api/release/status"))
        .send()
        .await;
    assert!(
        again.is_err() || !again.unwrap().status().is_success(),
        "порт больше не отвечает"
    );
}

#[tokio::test]
async fn shutdown_with_a_hanging_request_finishes_within_the_grace_period() {
    use tokio::io::AsyncWriteExt;
    let dir = tempfile::tempdir().unwrap();
    let running = dpp::server::start(dpp::server::ServeOptions {
        data_dir: dir.path().to_path_buf(),
        port: 0,
        peer_port: 0,
        name: Some("HangTest".into()),
        advertise_url: None,
        open_window: false,
    })
    .await
    .unwrap();
    let port = running.local_port;
    let token = running.token.clone();
    // Висящий запрос: заголовки с токеном и длиной тела, а тело так и не приходит — обработчик ждёт его бесконечно,
    // и штатная остановка без срока ждала бы это соединение вечно.
    let mut hanging = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let head = format!(
        "POST /api/app/keep-running HTTP/1.1\r\nHost: 127.0.0.1\r\nx-dpp-token: {token}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{{\"keep"
    );
    hanging.write_all(head.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let resp = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/api/app/shutdown"))
        .header("x-dpp-token", token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let started = std::time::Instant::now();
    let limit = dpp::server::SHUTDOWN_GRACE + Duration::from_secs(7);
    tokio::time::timeout(limit, running.wait())
        .await
        .expect("остановка с висящим запросом укладывается в срок")
        .unwrap();
    let took = started.elapsed();
    assert!(
        took >= dpp::server::SHUTDOWN_GRACE - Duration::from_millis(500),
        "висящему запросу дан срок: {took:?}"
    );
    assert!(
        !dir.path().join(dpp::desktop::SESSION_FILE).exists(),
        "файл сессии убран"
    );
    drop(hanging);
}

#[tokio::test]
async fn network_firewall_helper_rejects_unknown_rule_and_child() {
    // Живой помощник здесь не запускается (это окно UAC): проверяем только отказы до него.
    let a = TestNode::start("A").await;
    let (code, v) = a
        .post_status(
            "/api/network/firewall/helper",
            json!({"rule": "everything"}),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
    assert!(
        v["error"]
            .as_str()
            .unwrap_or("")
            .contains("lan or external"),
        "{v}"
    );
    // Лишнее поле из запроса (например, путь программы) отклоняется разбором тела.
    let (code, _) = a
        .post_status(
            "/api/network/firewall/helper",
            json!({"rule": "lan", "program": "C:\\evil.exe"}),
        )
        .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    // Запуск с правами администратора: те же отказы до окна UAC (до запуска эти запросы не доходят).
    let (code, v) = a
        .post_status(
            "/api/network/firewall/elevated",
            json!({"rule": "everything"}),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
    let (code, _) = a
        .post_status(
            "/api/network/firewall/elevated",
            json!({"rule": "lan", "command": "calc"}),
        )
        .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    // Ребёнку — 403 на любое правило, до помощника.
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    for body in [
        json!({"rule": "lan"}),
        json!({"rule": "external", "enabled": false}),
    ] {
        let (code, _) = a.post_status("/api/network/firewall/elevated", body).await;
        assert_eq!(code, StatusCode::FORBIDDEN);
    }
    let (code, _) = a
        .post_status("/api/network/firewall/helper", json!({"rule": "lan"}))
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, _) = a
        .post_status(
            "/api/network/firewall/helper",
            json!({"rule": "external", "enabled": false}),
        )
        .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
}

/// Детский профиль: закрытые маршруты отвечают 403 `child_forbidden` и записываются в журнал отказов, даже если
/// запрос идёт в обход интерфейса; открытые ребёнку (чтение, синхронизация) работают.
#[tokio::test]
async fn child_profile_closes_adult_routes_on_the_server() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    a.post("/api/parent/lock", json!({})).await;

    let closed: &[(&str, &str, Value)] = &[
        ("POST", "/api/network/join", json!({"invite_code": "x"})),
        ("POST", "/api/network/invite", json!({})),
        ("POST", "/api/network/create", json!({"name": "Другая"})),
        ("POST", "/api/backups", json!({})),
        ("POST", "/api/backups/b1/restore", json!({})),
        ("POST", "/api/update/apply", json!({})),
        (
            "POST",
            "/api/security/password",
            json!({"password": "123456"}),
        ),
        ("POST", "/api/security/tls", json!({"enabled": false})),
        ("POST", "/api/media/local/scan", json!({})),
        ("POST", "/api/photos/folders", json!({"folders": []})),
        ("POST", "/api/proxy", json!({"url": ""})),
        ("PUT", "/api/sync/settings", json!({})),
        ("POST", "/api/media/local/cleanup", json!({})),
        ("GET", "/api/photos/scan-suggest", Value::Null),
    ];
    for (method, path, body) in closed {
        let mut req = a
            .client
            .request(method.parse().unwrap(), format!("{}{}", a.local, path));
        if !body.is_null() {
            req = req.json(body);
        }
        let resp = req.send().await.unwrap();
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {v}");
        assert_eq!(v["code"], "child_forbidden", "{method} {path}: {v}");
    }
    // Обработчик обновления закрыт и сам по себе, до скачивания (на случай, если маршрут переедет).
    let err = dpp::update::apply_update(axum::extract::State(Arc::clone(&a.node)))
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::FORBIDDEN);

    // Открытое ребёнку работает.
    a.get("/api/chats").await;
    a.sync_all().await;
    let blocks = a.get("/api/roles/blocks").await.to_string();
    assert!(blocks.contains("/api/update/apply"), "{blocks}");

    // Родитель разрешил подключать устройства: приглашение открывается, удаление файлов — нет.
    a.post("/api/parent/unlock", json!({"password": "parent-pass"}))
        .await;
    a.put(
        "/api/roles/policy",
        json!({"role": "child", "restrictions": {"allow_new_devices": true}}),
    )
    .await;
    let (c, v) = a.post_status("/api/network/invite", json!({})).await;
    assert!(c.is_success(), "{c} {v}");
    let (c, _) = a.post_status("/api/media/local/cleanup", json!({})).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
}

/// Закрытые родителем папки: файлы оттуда не показываются в списках и не открываются по прямой ссылке.
#[tokio::test]
async fn child_profile_hides_files_from_blocked_folders() {
    let a = TestNode::start("A").await;
    let root = tempfile::tempdir().unwrap();
    let open_dir = root.path().join("Open");
    let closed_dir = root.path().join("Closed");
    let near_dir = root.path().join("Closed2");
    for d in [&open_dir, &closed_dir, &near_dir] {
        std::fs::create_dir_all(d).unwrap();
    }
    let ok_file = open_dir.join("song.mp3");
    let bad_file = closed_dir.join("secret.mp3");
    let near_file = near_dir.join("song2.mp3");
    let ok_photo = open_dir.join("a.jpg");
    let bad_photo = closed_dir.join("b.jpg");
    for f in [&ok_file, &bad_file, &near_file, &ok_photo, &bad_photo] {
        std::fs::write(f, b"data").unwrap();
    }
    {
        let conn = a.node.db.lock().unwrap();
        for (id, f) in [("ok", &ok_file), ("bad", &bad_file), ("near", &near_file)] {
            conn.execute(
                "INSERT INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES(?1,?1,?2,'audio',4,0,'now')",
                rusqlite::params![id, f.display().to_string()],
            )
            .unwrap();
        }
    }
    a.post(
        "/api/photos/folders",
        json!({"folders": [root.path().display().to_string()]}),
    )
    .await;
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put(
        "/api/roles/policy",
        json!({"role": "child", "restrictions": {"blocked_paths": [format!("{}/", closed_dir.display())]}}),
    )
    .await;

    let list = a.get("/api/media/local").await;
    let ids: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["id"].as_str())
        .collect();
    assert!(ids.contains(&"ok") && ids.contains(&"near"), "{ids:?}");
    assert!(!ids.contains(&"bad"), "{ids:?}");

    let (c, v) = a.get_status("/api/media/local/bad/stream").await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["code"], "child_forbidden");
    let (c, _) = a.get_status("/api/media/local/bad/download").await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    // id в пути, записанный через %XX, обработчик получает раскодированным: проверка ищет файл так же.
    let (c, _) = a.get_status("/api/media/local/%62ad/download").await;
    assert_eq!(c, StatusCode::FORBIDDEN, "%-кодированный id");
    // HEAD выполняет обработчик GET: проверяется так же.
    let head = a
        .client
        .head(format!("{}/api/media/local/bad/download", a.local))
        .send()
        .await
        .unwrap();
    assert_eq!(head.status(), StatusCode::FORBIDDEN, "HEAD");
    let (c, _) = a.get_status("/api/media/local/ok/stream").await;
    assert!(c.is_success(), "{c}");

    // Много отказов подряд не должно запирать локальный интерфейс (раньше после 30-го приходил 429).
    for _ in 0..40 {
        let (c, _) = a.get_status("/api/media/local/bad/download").await;
        assert_eq!(c, StatusCode::FORBIDDEN);
    }
    let (c, v) = a.get_status("/api/status").await;
    assert_eq!(c, StatusCode::OK, "{v}");

    let frame = a.get("/api/photos/frame").await.to_string();
    assert!(
        frame.contains("a.jpg") && !frame.contains("b.jpg"),
        "{frame}"
    );
    let raw = |p: &std::path::Path| {
        format!(
            "/api/photos/raw?path={}",
            p.display()
                .to_string()
                .bytes()
                .map(|b| if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                })
                .collect::<String>()
        )
    };
    let (c, _) = a.get_status(&raw(&bad_photo)).await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    // Обход через «..» из открытой папки тоже закрыт.
    let (c, _) = a
        .get_status(&raw(&open_dir.join("..").join("Closed").join("b.jpg")))
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN);
    let (c, _) = a.get_status(&raw(&ok_photo)).await;
    assert!(c.is_success(), "{c}");
}

/// Согласие опекуна на передачу положения — это вход родителя на устройстве, а не флажок в запросе.
#[tokio::test]
async fn child_location_consent_needs_the_parent_signed_in() {
    let a = TestNode::start("A").await;
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    a.post("/api/parent/lock", json!({})).await;
    let (c, v) = a
        .post_status(
            "/api/location/share",
            json!({"enabled": true, "guardian_consent": true}),
        )
        .await;
    assert_eq!(c, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["code"], "child_forbidden");
    a.post("/api/parent/unlock", json!({"password": "parent-pass"}))
        .await;
    let (c, v) = a
        .post_status(
            "/api/location/share",
            json!({"enabled": true, "guardian_consent": true}),
        )
        .await;
    assert_eq!(c, StatusCode::OK, "{v}");
}

/// Свои источники видео: добавление, изменение, выбор, удаление, отказы без адреса в тексте ошибки.
#[tokio::test]
async fn video_sources_crud_and_validation() {
    let a = TestNode::start("A").await;
    let v = a.get("/api/video-sources").await;
    assert_eq!(v, json!({"sources": [], "active_id": null}));

    let v = a
        .post(
            "/api/video-sources",
            json!({"name": " Дом ", "url": " http://user:s3cret@example.com/list?token=abc "}),
        )
        .await;
    let first = v["sources"][0]["id"].as_i64().unwrap();
    assert_eq!(v["sources"][0]["name"], "Дом");
    assert_eq!(
        v["sources"][0]["url"],
        "http://user:s3cret@example.com/list?token=abc"
    );
    assert_eq!(v["active_id"], Value::Null);
    let v = a
        .post(
            "/api/video-sources",
            json!({"name": "Дача", "url": "https://example.com/b"}),
        )
        .await;
    let second = v["sources"][1]["id"].as_i64().unwrap();

    let long_url = format!("http://example.com/{}", "a".repeat(2100));
    for (name, url, code) in [
        ("x", "ftp://example.com/s3cret", "video_bad_url"),
        ("x", "example.com/s3cret", "video_bad_url"),
        ("x", "http:example.com", "video_bad_url"),
        ("x", "http://example.com/a s3cret", "video_bad_url"),
        ("x", "http://example.com/a\ns3cret", "video_bad_url"),
        ("x", "http://", "video_bad_url"),
        ("  ", "http://example.com/c", "video_bad_name"),
        ("a\u{7}", "http://example.com/c", "video_bad_name"),
        (&"я".repeat(101), "http://example.com/c", "video_too_long"),
        ("x", long_url.as_str(), "video_too_long"),
        ("x", "HTTPS://EXAMPLE.com:443/b", "video_duplicate"),
    ] {
        let (status, v) = a
            .post_status("/api/video-sources", json!({"name": name, "url": url}))
            .await;
        assert!(status.is_client_error(), "{url}: {status} {v}");
        assert_eq!(v["code"], code, "{url}: {v}");
        assert!(!v.to_string().contains("s3cret"), "{v}");
    }

    // Изменение: своё же значение — не повтор, чужое — повтор, несуществующий — 404.
    let (s, _) = a
        .put_status(
            &format!("/api/video-sources/{second}"),
            json!({"name": "Дача 2", "url": "https://example.com/b"}),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = a
        .put_status(
            &format!("/api/video-sources/{second}"),
            json!({"name": "Дача", "url": "http://user:s3cret@example.com/list?token=abc"}),
        )
        .await;
    assert_eq!(
        (s, v["code"].as_str()),
        (StatusCode::CONFLICT, Some("video_duplicate"))
    );
    let (s, _) = a
        .put_status(
            "/api/video-sources/999",
            json!({"name": "n", "url": "http://example.com/n"}),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Выбранный источник: несуществующий не выбирается, удаление выбранного снимает выбор.
    let (s, _) = a
        .put_status("/api/video-sources/active", json!({"id": 999}))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let v = a
        .put("/api/video-sources/active", json!({"id": first}))
        .await;
    assert_eq!(v["active_id"], first);
    assert_eq!(a.get("/api/video-sources").await["active_id"], first);
    let v = a
        .put("/api/video-sources/active", json!({"id": null}))
        .await;
    assert_eq!(v["active_id"], Value::Null);
    a.put("/api/video-sources/active", json!({"id": first}))
        .await;
    let v = a.delete(&format!("/api/video-sources/{first}")).await;
    assert_eq!(v["active_id"], Value::Null);
    assert_eq!(v["sources"].as_array().unwrap().len(), 1);

    // Не событие журнала: на другие устройства семьи не уходит. Через peer API не читается.
    let events = a.get("/api/events").await.to_string();
    assert!(!events.contains("example.com"), "{events}");
    let resp = a
        .client
        .get(format!("{}/api/video-sources", a.peer))
        .send()
        .await
        .unwrap();
    assert!(!resp.status().is_success());
}

/// Импорт источников из файла: JSON и текст, причины пропуска, пределы.
#[tokio::test]
async fn video_sources_import_and_limits() {
    let a = TestNode::start("A").await;
    let text = "\u{feff}# комментарий\r\n\r\nhttp://example.com/1\r\nКино | https://example.com/2?k=s3cret\r\n\
                http://example.com/1\r\nне адрес s3cret\r\nhttp://example.com/a|b\r\n";
    let v = a
        .post("/api/video-sources/import", json!({"content": text}))
        .await;
    assert_eq!(v["added"], 3, "{v}");
    assert_eq!(
        v["skipped"],
        json!([{"n": 5, "reason": "duplicate"}, {"n": 6, "reason": "bad_url"}])
    );
    assert_eq!(v["sources"][0]["name"], "example.com");
    assert_eq!(v["sources"][1]["name"], "Кино");

    let file = json!([
        {"name": "J", "url": "http://example.com/j"},
        {"url": "http://user:s3cret@example.com/k"},
        {"name": 5, "url": "http://example.com/l"},
        {"name": "без адреса"},
        "http://example.com/m",
        {"name": "J2", "url": "http://example.com/j"},
    ])
    .to_string();
    let v = a
        .post("/api/video-sources/import", json!({"content": file}))
        .await;
    assert_eq!(v["added"], 2, "{v}");
    let reasons: Vec<&str> = v["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, ["bad_item", "bad_item", "bad_item", "duplicate"]);
    // Имя из адреса — только сервер, без логина и пароля.
    assert_eq!(v["sources"][4]["name"], "example.com");

    for (content, code) in [
        (
            "[{\"url\": \"http://example.com/s3cret\"".to_string(),
            "video_file_bad_json",
        ),
        (
            "{\"url\": \"http://example.com/\"}".to_string(),
            "video_file_bad_json",
        ),
        (
            "#EXTM3U\n#EXTINF:-1,x\nhttp://example.com/s\n".to_string(),
            "video_file_playlist",
        ),
        ("a".repeat(256 * 1024 + 1), "video_file_too_large"),
        ("http://example.com/x\n".repeat(1001), "video_file_too_many"),
    ] {
        let (status, v) = a
            .post_status("/api/video-sources/import", json!({"content": content}))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{code}: {v}");
        assert_eq!(v["code"], code, "{v}");
        assert!(!v.to_string().contains("s3cret"), "{v}");
    }
    // Тело больше предела маршрута не читается: 413, а если сервер уже закрыл соединение, отправка обрывается.
    let sent = a
        .client
        .post(format!("{}/api/video-sources/import", a.local))
        .json(&json!({"content": "a".repeat(3 * 1024 * 1024)}))
        .send()
        .await;
    if let Ok(resp) = sent {
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    // Предел списка: лишнее пропускается с причиной, отклонённые файлы ничего не добавили.
    let many: String = (0..210)
        .map(|i| format!("http://example.com/n{i}\n"))
        .collect();
    let v = a
        .post("/api/video-sources/import", json!({"content": many}))
        .await;
    assert_eq!(v["added"], 195, "{}", v["added"]);
    assert_eq!(v["sources"].as_array().unwrap().len(), 200);
    assert_eq!(v["skipped"].as_array().unwrap().len(), 15);
    assert_eq!(v["skipped"][0]["reason"], "limit");
    let (status, v) = a
        .post_status(
            "/api/video-sources",
            json!({"name": "ещё", "url": "http://example.com/more"}),
        )
        .await;
    assert_eq!(
        (status, v["code"].as_str()),
        (StatusCode::CONFLICT, Some("video_limit"))
    );
}

/// Детский профиль не читает и не меняет источники видео ни одним запросом.
#[tokio::test]
async fn video_sources_are_closed_to_the_child_profile() {
    let a = TestNode::start("A").await;
    let v = a
        .post(
            "/api/video-sources",
            json!({"name": "n", "url": "http://example.com/s3cret"}),
        )
        .await;
    let id = v["sources"][0]["id"].as_i64().unwrap();
    a.post("/api/parent/password", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "child"})).await;
    a.post("/api/parent/lock", json!({})).await;

    let item = format!("/api/video-sources/{id}");
    let body = json!({"name": "m", "url": "http://example.com/m"});
    for (method, path, body) in [
        ("GET", "/api/video-sources", None),
        ("HEAD", "/api/video-sources", None),
        ("POST", "/api/video-sources", Some(body.clone())),
        (
            "POST",
            "/api/video-sources/import",
            Some(json!({"content": "http://example.com/i"})),
        ),
        ("PUT", "/api/video-sources/active", Some(json!({"id": id}))),
        ("PUT", item.as_str(), Some(body.clone())),
        ("DELETE", item.as_str(), None),
    ] {
        let mut req = a
            .client
            .request(method.parse().unwrap(), format!("{}{}", a.local, path));
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{method} {path}");
        let text = resp.text().await.unwrap();
        assert!(!text.contains("s3cret"), "{method} {path}: {text}");
        if method != "HEAD" {
            assert!(text.contains("child_forbidden"), "{method} {path}: {text}");
        }
    }
    let blocks = a.get("/api/roles/blocks").await.to_string();
    assert!(blocks.contains("/api/video-sources"), "{blocks}");
    assert!(!blocks.contains("s3cret"), "{blocks}");

    a.post("/api/parent/unlock", json!({"password": "parent-pass"}))
        .await;
    a.put("/api/roles/policy", json!({"role": "adult"})).await;
    let v = a.get("/api/video-sources").await;
    assert_eq!(v["sources"].as_array().unwrap().len(), 1, "{v}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn altered_invite_and_parallel_password_guesses_are_refused() {
    let mut a = TestNode::start("A").await;
    create_network(&a).await;
    let mut b = TestNode::start("B").await;

    // Подменённый ключ в коде приглашения: владелец не принимает вход.
    let code = invite_code(&a).await;
    let (head, _) = code.rsplit_once('.').unwrap();
    let altered = format!("{head}.{}", "A".repeat(43));
    let (status, body) = b
        .post_status("/api/network/join", json!({ "invite_code": altered }))
        .await;
    assert!(!status.is_success(), "{body}");
    assert!(a.get("/api/devices").await["devices"]
        .as_array()
        .unwrap()
        .iter()
        .all(|d| d["device_id"] != b.id().as_str()));
    join_with_approval(&a, &b, &code).await;

    // Публичная проверка связи отдаёт только идентификатор узла.
    let health: Value = a
        .client
        .get(format!("{}/api/peer/health", a.peer))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(health["device_id"].is_string());
    assert!(health.get("network_id").is_none() && health.get("name").is_none());

    // Журнал действий: длинные поля обрезаются.
    a.post(
        "/api/roles/blocks",
        json!({"action": "x".repeat(5000), "reason": "y".repeat(5000)}),
    )
    .await;
    assert!(a.get("/api/roles/blocks").await.to_string().len() < 2000);

    // Параллельный перебор пароля входа не обходит предел в 5 попыток.
    a.post(
        "/api/security/password",
        json!({"new_password": "надёжный-пароль-1"}),
    )
    .await;
    let guess = || a.post_status("/api/security/unlock", json!({"password": "неверный"}));
    let results = futures_util::future::join_all((0..20).map(|_| guess())).await;
    let checked = results
        .iter()
        .filter(|(s, _)| *s == StatusCode::FORBIDDEN)
        .count();
    assert_eq!(checked, 5, "{results:?}");

    // То же для пароля родителя.
    a.post("/api/parent/password", json!({"password": "родитель-1"}))
        .await;
    a.post("/api/parent/lock", json!({})).await;
    let guess = || a.post_status("/api/parent/unlock", json!({"password": "неверный"}));
    let results = futures_util::future::join_all((0..20).map(|_| guess())).await;
    let checked = results
        .iter()
        .filter(|(s, _)| *s == StatusCode::FORBIDDEN)
        .count();
    assert_eq!(checked, 5, "{results:?}");

    // В журнале входов нет идентификатора сессии целиком.
    let log = a.get("/api/security/attempts").await;
    assert!(log["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x["session_id"].as_str().is_none_or(|s| s.len() == 12)));
    a.stop();
    b.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_update_for_the_other_platform_is_taken_by_button_and_passed_on() {
    let (a1, a2, _guest) = two_device_family().await;
    let sk = dpp::crypto::generate_signing_key();
    dpp::update_share::add_test_trusted_key(&dpp::crypto::public_key_b64(&sk));
    let exe = b"program 9.9.9".to_vec();
    let apk = b"phone 9.9.9".to_vec();
    let manifest = serde_json::to_vec(&json!({
        "version": "9.9.9",
        "assets": {
            "dpp-windows-x64.exe": dpp::crypto::sha256_hex(&exe),
            "MultiStation-9.9.9-android.apk": dpp::crypto::sha256_hex(&apk),
        },
    }))
    .unwrap();
    let sig =
        dpp::release::sign_manifest(&manifest, &dpp::crypto::b64_encode(&sk.to_bytes())).unwrap();
    let sigs = serde_json::to_vec(&json!({ "signatures": [sig] })).unwrap();

    // Компьютер берёт из зеркала файл для телефонов; подменённый файл не принимается.
    for (file, ok) in [(b"evil".to_vec(), false), (apk.clone(), true)] {
        let mirror = serve_mirror(vec![
            ("MultiStation-9.9.9-android.apk", file),
            ("release-manifest.json", manifest.clone()),
            ("release-manifest.sig.json", sigs.clone()),
        ])
        .await;
        a1.put("/api/update/mirrors", json!({"custom": [mirror]}))
            .await;
        let (c, v) = a1.post_status("/api/update/carry/fetch", json!({})).await;
        assert_eq!(c.is_success(), ok, "{v}");
    }
    let have = a1.get("/api/update/carry").await;
    assert_eq!(have["have"]["platform"], "android", "{have}");
    assert_eq!(have["have"]["version"], "9.9.9");
    // Второму компьютеру APK не предлагается.
    assert!(
        a2.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Как телефон: у первого устройства лежит программа для компьютеров, второй компьютер её получает.
    let dir = a1.node.data_dir.join("update").join("carry");
    std::fs::write(dir.join("asset"), &exe).unwrap();
    let found = a2.post("/api/update/peers/check", json!({})).await;
    let offer = &found["offers"][0];
    assert_eq!(offer["kind"], "carried", "{found}");
    let got = a2
        .post(
            "/api/update/peers/fetch",
            json!({"kind": "carried", "id": offer["id"]}),
        )
        .await;
    assert_eq!(got["version"], "9.9.9");

    // «Удалить» убирает взятое, и предлагать больше нечего.
    a1.delete("/api/update/carry").await;
    assert!(!dir.exists());
    assert!(
        a2.post("/api/update/peers/check", json!({})).await["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
