use dpp::api::{local_router, peer_router};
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
            let _ = axum::serve(peer_listener, peer_router(peer_node)).await;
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

    async fn delete(&self, path: &str) -> Value {
        let resp = self
            .client
            .delete(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("DELETE send");
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "DELETE {path} failed: {status} {value}");
        value
    }

    async fn sync_all(&self) -> Value {
        self.post("/api/sync/run", json!({})).await
    }
}

async fn create_network(a: &TestNode) -> String {
    let res = a.post("/api/network/create", json!({"name": "Тестовая сеть"})).await;
    res["network_id"].as_str().unwrap().to_string()
}

async fn invite_code(a: &TestNode) -> String {
    a.post("/api/network/invite", json!({})).await["invite_code"].as_str().unwrap().to_string()
}

async fn join(b: &TestNode, code: &str) -> Value {
    b.post("/api/network/join", json!({ "invite_code": code })).await
}

async fn join_with_approval(a: &TestNode, b: &TestNode, code: &str) -> Value {
    let first = b.post("/api/network/join", json!({ "invite_code": code })).await;
    assert_eq!(first["join"]["pending"], true, "join must wait for owner approval: {first}");
    let devices = a.get("/api/devices").await;
    let pending = devices["devices"].as_array().unwrap().iter()
        .find(|d| d["device_id"] == b.id().as_str())
        .expect("pending device is visible to owner");
    assert_eq!(pending["status"], "pending");
    a.post(&format!("/api/devices/{}/approve", b.id()), json!({})).await;
    b.post("/api/network/join", json!({ "invite_code": code })).await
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
    assert!(!status["identity"]["public_key"].as_str().unwrap().is_empty());
    assert!(status["network"].is_null());

    let network_id = create_network(&a).await;
    assert!(!network_id.is_empty());

    let note = a
        .post("/api/notes", json!({"title": "Отпуск на море", "body": "Билеты и отель"}))
        .await;
    assert!(note["event_id"].is_string());

    let task = a
        .post("/api/tasks", json!({"title": "Купить билеты", "due_date": "2026-12-20", "notes": "до пятницы"}))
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

    let notes = a.get("/api/notes").await["notes"].as_array().unwrap().clone();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["title"], "Отпуск на море");

    let tasks = a.get("/api/tasks").await["tasks"].as_array().unwrap().clone();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["done"], true);

    let items = a.get("/api/library").await["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Дюна");

    let chats = a.get("/api/chats").await["chats"].as_array().unwrap().clone();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0]["message_count"], 1);

    // Search across title and body.
    let found = a.get("/api/search?q=%D0%BE%D1%82%D0%BF%D1%83%D1%81%D0%BA").await; // "отпуск"
    let results = found["results"].as_array().unwrap();
    assert!(results.iter().any(|r| r["entity_type"] == "note" && r["title"] == "Отпуск на море"));
    let found_body = a.get("/api/search?q=%D0%B1%D0%B8%D0%BB%D0%B5%D1%82%D1%8B").await; // "билеты"
    let body_results = found_body["results"].as_array().unwrap();
    assert!(body_results.iter().any(|r| r["entity_type"] == "note"));
    assert!(body_results.iter().any(|r| r["entity_type"] == "task"));

    // Event log entries are signed and causally ordered.
    let events = a.get("/api/events?limit=100").await["events"].as_array().unwrap().clone();
    assert!(events.len() >= 6);
    assert!(events.iter().all(|e| !e["signature"].as_str().unwrap().is_empty()));
    assert!(events.iter().all(|e| e["deps"].is_object()));

    // Backup -> mutate -> verify -> restore.
    let backup = a.post("/api/backups", json!({})).await;
    let backup_id = backup["backup_id"].as_str().unwrap().to_string();
    assert_eq!(backup["verified"], true);

    a.post("/api/notes", json!({"title": "Временная заметка", "body": "Должна исчезнуть"})).await;
    assert_eq!(note_titles(&a).await.len(), 2);

    let verified = a.post(&format!("/api/backups/{backup_id}/verify"), json!({})).await;
    assert_eq!(verified["verified"], true);

    let restored = a.post(&format!("/api/backups/{backup_id}/restore"), json!({})).await;
    assert_eq!(restored["restored"], true);

    let titles = note_titles(&a).await;
    assert_eq!(titles, vec!["Отпуск на море".to_string()]);

    // Identity survives restore and the node remains operational.
    let after = a.get("/api/status").await;
    assert_eq!(after["identity"]["name"], "A");
    a.post("/api/notes", json!({"title": "После восстановления", "body": "ok"})).await;
    assert_eq!(note_titles(&a).await.len(), 2);

    let backups = a.get("/api/backups").await["backups"].as_array().unwrap().clone();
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
        let chats = node.get("/api/chats").await["chats"].as_array().unwrap().clone();
        assert!(chats.iter().any(|ch| ch["title"] == "Общий чат"), "chat missing");
    }

    // Shared note, fully synced.
    let note = a.post("/api/notes", json!({"title": "Планы", "body": "v1"})).await;
    let note_id = note["note_id"].as_str().unwrap().to_string();
    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    for node in [&a, &b, &c] {
        let notes = node.get("/api/notes").await["notes"].as_array().unwrap().clone();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["body"], "v1");
    }

    // Concurrent offline edits by A and B without syncing in between.
    b.patch(&format!("/api/notes/{note_id}"), json!({"title": "Планы", "body": "версия от B"})).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    a.patch(&format!("/api/notes/{note_id}"), json!({"title": "Планы", "body": "версия от A"})).await;

    a.sync_all().await;
    b.sync_all().await;
    c.sync_all().await;
    a.sync_all().await;
    b.sync_all().await;

    let mut bodies = Vec::new();
    for node in [&a, &b, &c] {
        let notes = node.get("/api/notes").await["notes"].as_array().unwrap().clone();
        assert_eq!(notes.len(), 1);
        bodies.push(notes[0]["body"].as_str().unwrap().to_string());
        let conflicts = node.get("/api/note-conflicts").await["conflicts"].as_array().unwrap().clone();
        assert_eq!(conflicts.len(), 1, "conflict must be preserved on each node");
        let conflict = &conflicts[0];
        assert_eq!(conflict["kept_device_id"], a.id(), "later edit from A wins deterministically");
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
        assert!(note_titles(node).await.is_empty(), "deleted note must stay deleted");
    }

    // Library and tasks converge.
    a.post("/api/library", json!({"title": "Кино", "kind": "film", "status": "planned", "priority": "normal", "notes": ""})).await;
    let task = a.post("/api/tasks", json!({"title": "Задача 1", "done": false, "due_date": null, "notes": ""})).await;
    let tid = task["task_id"].as_str().unwrap();
    a.sync_all().await;
    b.sync_all().await;
    let b_tasks = b.get("/api/tasks").await["tasks"].as_array().unwrap().clone();
    assert!(b_tasks.iter().any(|t| t["title"] == "Задача 1"));
    let b_items = b.get("/api/library").await["items"].as_array().unwrap().clone();
    assert!(b_items.iter().any(|i| i["title"] == "Кино"));
    b.patch(&format!("/api/tasks/{tid}"), json!({"title": "Задача 1", "done": true, "due_date": null, "notes": ""})).await;
    b.sync_all().await;
    c.sync_all().await;
    let c_tasks = c.get("/api/tasks").await["tasks"].as_array().unwrap().clone();
    assert_eq!(c_tasks.iter().find(|t| t["title"] == "Задача 1").unwrap()["done"], true);

    // Idempotency: repeated sync does not create duplicate notes or events.
    for _ in 0..2 {
        for node in [&a, &b, &c] {
            node.sync_all().await;
        }
    }
    let b_events_before = b.get("/api/events?limit=500").await["events"].as_array().unwrap().len();
    b.sync_all().await;
    a.sync_all().await;
    let b_events_after = b.get("/api/events?limit=500").await["events"].as_array().unwrap().len();
    assert_eq!(b_events_before, b_events_after);
    let c_notes = c.get("/api/notes").await["notes"].as_array().unwrap().len();
    let a_notes = a.get("/api/notes").await["notes"].as_array().unwrap().len();
    assert_eq!(c_notes, a_notes);

    // Missed events are returned in pages (limit=2).
    for i in 0..5 {
        a.post("/api/notes", json!({"title": format!("Пакетная заметка {i}"), "body": "batch"})).await;
    }
    let have = {
        let conn = b.node.db.lock().unwrap();
        state_vector(&conn).unwrap()
    };
    let pull_url = format!("{}/api/peer/sync/pull", a.peer);
    let resp = signed_post_json(
        &b.node,
        &pull_url,
        json!({"network_id": a.get("/api/network").await["network_id"], "have": have, "limit": 2, "listen_url": b.node.advertise_url}),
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
        json!({"network_id": a.get("/api/network").await["network_id"], "have": have_b, "limit": 10, "listen_url": rogue.node.advertise_url}),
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
        .post_status("/api/network/join", json!({"invite_code": encode_invite(&bad_invite)}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(rogue.get("/api/status").await["network"].is_null());

    // Replay of the exact same signed request is rejected.
    let replay_body = serde_json::to_vec(&json!({
        "network_id": a.get("/api/network").await["network_id"],
        "have": have_b,
        "limit": 1,
        "listen_url": b.node.advertise_url,
    }))
    .unwrap();
    let nonce = "fixed-replay-nonce-for-test";
    let timestamp = crypto::now_unix();
    let signing_input = crypto::request_signing_input("POST", "/api/peer/sync/pull", timestamp, nonce, &replay_body);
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
    assert_eq!(send_replay().await.unwrap().status(), StatusCode::OK);
    assert_eq!(send_replay().await.unwrap().status(), StatusCode::UNAUTHORIZED);

    // Owner revokes C; after sync with owner, B rejects C's signed requests.
    let revoked = a.post(&format!("/api/devices/{}/revoke", c.id()), json!({})).await;
    assert_eq!(revoked["revoked"], true);
    a.sync_all().await;
    let b_devices = b.get("/api/devices").await["devices"].as_array().unwrap().clone();
    let c_on_b = b_devices.iter().find(|d| d["device_id"] == c.id()).unwrap();
    assert_eq!(c_on_b["status"], "revoked");

    let c_to_b = signed_post_json(
        &c.node,
        &format!("{}/api/peer/sync/pull", b.peer),
        json!({"network_id": b.get("/api/network").await["network_id"], "have": {}, "limit": 10, "listen_url": c.node.advertise_url}),
    )
    .await
    .unwrap();
    assert_eq!(c_to_b.status(), StatusCode::FORBIDDEN);

    // A revoked device cannot re-join with the same invite.
    let (status, _) = c.post_status("/api/network/join", json!({"invite_code": code})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Non-owner cannot revoke devices.
    let (status, _) = b.post_status(&format!("/api/devices/{}/revoke", a.id()), json!({})).await;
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
    assert_eq!(uploaded["hash"].as_str().unwrap(), crypto::sha256_hex(&bytes));

    a.sync_all().await;
    b.sync_all().await;

    let files_on_b = b.get("/api/files").await["files"].as_array().unwrap().clone();
    let file_on_b = files_on_b.iter().find(|f| f["file_id"] == file_id).expect("file metadata synced");
    assert_eq!(file_on_b["chunks"], 3);
    assert_eq!(file_on_b["local_chunks"], 0);
    assert!(file_on_b["locations"].as_str().unwrap().split(',').any(|x| x == a.id()));

    // Pause after every chunk and resume with the persisted cursor.
    let pull_path = format!("/api/files/{file_id}/pull");
    let first = b.post(&pull_path, json!({"peer_device_id": a.id(), "max_chunks": 1})).await;
    assert_eq!(first["next_chunk"], 1);
    assert_eq!(first["total_chunks"], 3);
    assert_eq!(first["complete"], false);

    let second = b.post(&pull_path, json!({"peer_device_id": a.id(), "max_chunks": 1})).await;
    assert_eq!(second["next_chunk"], 2);
    assert_eq!(second["complete"], false);

    let third = b.post(&pull_path, json!({"peer_device_id": a.id(), "max_chunks": 1})).await;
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

    let files_after = b.get("/api/files").await["files"].as_array().unwrap().clone();
    let file_after = files_after.iter().find(|f| f["file_id"] == file_id).unwrap();
    assert_eq!(file_after["local_chunks"], 3);
    let locations: Vec<&str> = file_after["locations"].as_str().unwrap().split(',').collect();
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
    let denied = signed_get(&b.node, &format!("{}/api/peer/files/{private_id}/chunks/0", a.peer))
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
    assert_eq!(downloaded_offline.bytes().await.unwrap().as_ref(), bytes.as_slice());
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
    b.post(&format!("/api/chats/{chat_id}/messages"), json!({"body": "Собираемся в 8"})).await;
    let before = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"].as_array().unwrap().clone();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0]["delivery_status"], "queued");

    b.sync_all().await;
    let after = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"].as_array().unwrap().clone();
    assert_eq!(after[0]["delivery_status"], "delivered");

    for node in [&a, &c] {
        let chats = node.get("/api/chats").await["chats"].as_array().unwrap().clone();
        assert!(chats.iter().any(|ch| ch["title"] == "Поход"));
        let messages = node.get(&format!("/api/chats/{chat_id}/messages")).await["messages"].as_array().unwrap().clone();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["body"], "Собираемся в 8");
        assert_eq!(messages[0]["delivery_status"], "delivered");
    }

    // A reply from another node reaches B after sync.
    a.post(&format!("/api/chats/{chat_id}/messages"), json!({"body": "Буду к восьми"})).await;
    a.sync_all().await;
    b.sync_all().await;
    let b_messages = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"].as_array().unwrap().clone();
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

    let r = anon.get(format!("{}/api/status", a.local)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = anon.get(format!("{}/", a.local)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = anon.get(format!("{}/?t={}", a.local, a.token)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::SEE_OTHER);
    let cookie = r.headers().get("set-cookie").unwrap().to_str().unwrap().to_string();
    assert!(cookie.contains("dpp_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert_eq!(r.headers().get("location").unwrap(), "/");
    let r = anon.get(format!("{}/?t=wrong", a.local)).send().await.unwrap();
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
    let expired = InvitePayload { expires_at: crypto::now_unix() - 1, ..invite.clone() };
    let err = dpp::sync::join_network(b.node.clone(), &encode_invite(&expired)).await.unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    let tampered = InvitePayload { expires_at: invite.expires_at + 3600, ..invite.clone() };
    let err = dpp::sync::join_network(b.node.clone(), &encode_invite(&tampered)).await.unwrap_err();
    assert_eq!(err.status, StatusCode::FORBIDDEN);
    assert!(b.get("/api/status").await["network"].is_null());

    let joined = dpp::sync::join_network(b.node.clone(), code).await.unwrap();
    assert_eq!(joined["network_id"], net["network_id"]);
}

#[tokio::test]
async fn encrypted_backup_requires_passphrase_and_nonce_persists() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть бэкапов"})).await;
    let pass = "correct horse battery staple";
    let backup = a.post("/api/backups", json!({"passphrase": pass})).await;
    assert_eq!(backup["encrypted"], true);
    let backup_id = backup["backup_id"].as_str().unwrap().to_string();

    // Файл на диске зашифрован, а не является SQLite-базой.
    let file_name = backup["file_name"].as_str().unwrap();
    let raw = std::fs::read(a._dir.path().join("backups").join(file_name)).unwrap();
    assert!(raw.starts_with(b"DPPB1ENC"));
    assert!(!raw.starts_with(b"SQLite format 3\0"));

    let (status, _) = a.post_status(&format!("/api/backups/{backup_id}/verify"), json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a.post_status(&format!("/api/backups/{backup_id}/verify"), json!({"passphrase": "wrong"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let verified = a.post(&format!("/api/backups/{backup_id}/verify"), json!({"passphrase": pass})).await;
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["encrypted"], true);

    a.post("/api/notes", json!({"title": "После снимка", "body": "tmp"})).await;
    let (status, _) = a.post_status(&format!("/api/backups/{backup_id}/restore"), json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a.post_status(&format!("/api/backups/{backup_id}/restore"), json!({"passphrase": "wrong"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let restored = a.post(&format!("/api/backups/{backup_id}/restore"), json!({"passphrase": pass})).await;
    assert_eq!(restored["restored"], true);
    let list = a.get("/api/backups").await["backups"].as_array().unwrap().clone();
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
    a.post("/api/network/create", json!({"name": "Сеть безопасности"})).await;

    // Без пароля статус открыт, пароль короче 8 символов отклоняется.
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], false);
    assert_eq!(st["totp_enabled"], false);
    let (status, _) = a.post_status("/api/security/password", json!({"new_password": "коротко"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    a.post("/api/security/password", json!({"new_password": "надёжный-пароль-1"})).await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], true);

    // Смена пароля требует текущий пароль; неверный отклоняется.
    let (status, _) = a.post_status("/api/security/password", json!({"current_password": "неверно", "new_password": "другой-пароль-2"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // TOTP: настройка, неверный код, верный код, коды восстановления.
    let setup = a.post("/api/security/totp/setup", json!({"password": "надёжный-пароль-1"})).await;
    let secret = setup["secret"].as_str().unwrap().to_string();
    let (status, _) = a.post_status("/api/security/totp/enable", json!({"code": "000000"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let code = dpp::security::totp_now_b32(&secret).unwrap();
    let enabled = a.post("/api/security/totp/enable", json!({"code": code})).await;
    let recovery = enabled["recovery_codes"].as_array().unwrap().clone();
    assert_eq!(recovery.len(), 10);
    let st = a.get("/api/security/status").await;
    assert_eq!(st["totp_enabled"], true);
    assert_eq!(st["recovery_codes_left"], 10);

    // Разблокировка: пустой запрос отклонён, неверный код отклонён,
    // код восстановления принят и сгорает (повторно не работает).
    let (status, _) = a.post_status("/api/security/unlock", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = a.post_status("/api/security/unlock", json!({"password": "надёжный-пароль-1", "totp_code": "000000"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let rc = match recovery[0].as_str() {
        Some(r) => r.to_string(),
        None => recovery[0]["code"].as_str().expect("recovery code").to_string(),
    };
    let ok = a.post("/api/security/unlock", json!({"password": "надёжный-пароль-1", "recovery_code": rc})).await;
    assert_eq!(ok["unlocked"], true);
    let st = a.get("/api/security/status").await;
    assert_eq!(st["recovery_codes_left"], 9);
    let (status, _) = a.post_status("/api/security/unlock", json!({"password": "надёжный-пароль-1", "recovery_code": rc})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Отключение 2FA и пароля требует пароль.
    let (status, _) = a.post_status("/api/security/totp/disable", json!({"password": "нет"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    a.post("/api/security/totp/disable", json!({"password": "надёжный-пароль-1"})).await;
    a.post("/api/security/password/disable", json!({"password": "надёжный-пароль-1"})).await;
    let st = a.get("/api/security/status").await;
    assert_eq!(st["password_enabled"], false);
    assert_eq!(st["totp_enabled"], false);
}

#[tokio::test]
async fn file_stream_supports_http_range_requests() {
    let a = TestNode::start("A").await;
    a.post("/api/network/create", json!({"name": "Сеть медиа"})).await;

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
    assert_eq!(part.headers()["content-range"], format!("bytes 100-109/2000"));
    let part_bytes = part.bytes().await.unwrap();
    assert_eq!(part_bytes.len(), 10);
    assert_eq!(part_bytes.as_ref(), &bytes[100..110]);

    // Хвостовой диапазон bytes=-5 → последние 5 байт.
    let tail = a.client.get(&stream_url).header("range", "bytes=-5").send().await.unwrap();
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.headers()["content-range"], "bytes 1995-1999/2000");
    assert_eq!(tail.bytes().await.unwrap().as_ref(), &bytes[1995..2000]);

    // Открытый диапазон bytes=1500- обрезается до конца файла.
    let open = a.client.get(&stream_url).header("range", "bytes=1500-").send().await.unwrap();
    assert_eq!(open.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(open.headers()["content-range"], "bytes 1500-1999/2000");

    // Невыполнимый диапазон → 416 с bytes */len.
    let bad = a.client.get(&stream_url).header("range", "bytes=2000-3000").send().await.unwrap();
    assert_eq!(bad.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(bad.headers()["content-range"], "bytes */2000");

    // Скачивание остаётся вложением, потоковая отдача — inline.
    let dl = a.client.get(&format!("{}/api/files/{file_id}/download", a.local)).send().await.unwrap();
    assert!(dl.headers()["content-disposition"].to_str().unwrap().starts_with("attachment"));
    let st = a.client.get(&stream_url).send().await.unwrap();
    assert!(st.headers()["content-disposition"].to_str().unwrap().starts_with("inline"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lan_discovery_lists_peers_and_verifies_peer_address() {
    let a = TestNode::start("A").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    let b = TestNode::start("B").await;
    join_with_approval(&a, &b, &code).await;
    a.sync_all().await;

    let network_id = a.get("/api/status").await["network"][0].as_str().unwrap().to_string();
    {
        let mut peers = a.node.discovered.lock().unwrap();
        peers.insert(b.id(), ("B".to_string(), b.peer.clone(), network_id, crypto::now_unix()));
    }
    let list = a.get("/api/discovery").await;
    let peers = list["peers"].as_array().unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0]["device_id"], b.id());
    assert_eq!(peers[0]["same_network"], true);

    // Адрес принимается, когда по нему отвечает именно это устройство.
    a.post(&format!("/api/devices/{}/address", b.id()), json!({"address": b.peer})).await;
    let devs = a.get("/api/devices").await["devices"].as_array().unwrap().clone();
    let dev_b = devs.iter().find(|d| d["device_id"] == b.id()).unwrap();
    assert_eq!(dev_b["address"], b.peer);

    // Свой узел, неверная схема и чужой узел отклоняются.
    let (status, _) = a.post_status(&format!("/api/devices/{}/address", a.id()), json!({"address": b.peer})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a.post_status(&format!("/api/devices/{}/address", b.id()), json!({"address": "ftp://bad"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = a.post_status(&format!("/api/devices/{}/address", b.id()), json!({"address": a.peer})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn external_media_sources_crud() {
    let a = TestNode::start("A").await;
    create_network(&a).await;

    let v = a.post("/api/media", json!({"url": "https://example.com/video/clip.mp4"})).await;
    assert_eq!(v["kind"], "video");
    assert_eq!(v["title"], "clip.mp4");
    let id_video = v["source_id"].as_str().unwrap().to_string();

    let v = a.post("/api/media", json!({"url": "https://example.com/music/song.mp3", "title": "Мой трек"})).await;
    assert_eq!(v["kind"], "audio");
    assert_eq!(v["title"], "Мой трек");
    let id_audio = v["source_id"].as_str().unwrap().to_string();

    let v = a.post("/api/media", json!({"url": "https://example.com/live/stream.m3u8"})).await;
    assert_eq!(v["kind"], "hls");

    let (status, _) = a.post_status("/api/media", json!({"url": "ftp://bad"})).await;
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
    assert_eq!(a.get("/api/media").await["sources"].as_array().unwrap().len(), 1);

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
    a.post("/api/network/create", json!({"name": "Сеть аудита"})).await;

    // Заголовки безопасности на локальном API.
    let resp = a.client.get(format!("{}/", a.local)).send().await.unwrap();
    let h = resp.headers();
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["x-frame-options"], "DENY");
    assert!(h["content-security-policy"].to_str().unwrap().contains("default-src 'self'"));

    // Неудачные попытки входа попадают в журнал.
    a.post("/api/security/password", json!({"new_password": "надёжный-пароль-1"})).await;
    let (status, _) = a.post_status("/api/security/unlock", json!({"password": "неверный"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let _ = a.post("/api/security/unlock", json!({"password": "надёжный-пароль-1"})).await;

    let log = a.get("/api/security/attempts").await;
    let attempts = log["attempts"].as_array().unwrap();
    assert!(attempts.len() >= 2, "expected failed and successful attempts, got {log}");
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
        let resp = a.client.post(format!("{}/api/peer/sync/pull", a.peer))
            .header("content-type", "application/json")
            .body("{}")
            .send().await.unwrap();
        match resp.status() {
            StatusCode::UNAUTHORIZED => saw_401 = true,
            StatusCode::TOO_MANY_REQUESTS => { saw_block = true; break; }
            other => panic!("unexpected status {other}"),
        }
    }
    assert!(saw_401 && saw_block, "expected 401 then 429 block (401={saw_401}, block={saw_block})");

    // 2. Флуд запросами упирается в rate limit (отдельный узел, чистый счётчик).
    let b = TestNode::start("B").await;
    let mut limited = false;
    for _ in 0..140 {
        let resp = b.client.get(format!("{}/api/peer/health", b.peer)).send().await.unwrap();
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
        .post(&format!("/api/devices/{}/address", b.id()), json!({"address": b.peer}))
        .await;
    assert_eq!(addr["transport"], "lan");
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;
    let devices = b.get("/api/devices").await;
    let b_row = devices["devices"].as_array().unwrap().iter().find(|d| d["device_id"] == b.id().as_str()).unwrap();
    assert_eq!(b_row["transport"], "lan");
    assert!(b_row["capabilities"].as_array().unwrap().contains(&json!("calls")));

    // Чат и сообщение с узла A.
    let chat = a.post("/api/chats", json!({"title": "Общий", "member_ids": [b.id()]})).await;
    let chat_id = chat["conversation_id"].as_str().unwrap().to_string();
    a.post(&format!("/api/chats/{chat_id}/messages"), json!({"body": "привет"})).await;
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;

    let msgs = b.get(&format!("/api/chats/{chat_id}/messages")).await;
    let m = &msgs["messages"][0];
    assert_eq!(m["body"], "привет");
    assert_eq!(m["read"], false);
    let mid = m["message_id"].as_str().unwrap().to_string();

    let marked = b.post(&format!("/api/chats/{chat_id}/read"), json!({})).await;
    assert_eq!(marked["marked"], 1);
    a.post("/api/sync/run", json!({})).await;
    b.post("/api/sync/run", json!({})).await;

    let msgs_a = a.get(&format!("/api/chats/{chat_id}/messages")).await;
    let m_a = msgs_a["messages"].as_array().unwrap().iter().find(|x| x["message_id"] == mid.as_str()).unwrap();
    assert_eq!(m_a["read"], true, "sender sees read receipt after sync: {msgs_a}");
}

#[tokio::test]
async fn device_aliases_and_cross_family_grants() {
    let mut a = TestNode::start("Узел A").await;
    let mut b = TestNode::start("Узел B").await;
    create_network(&a).await;
    let code = invite_code(&a).await;
    join_with_approval(&a, &b, &code).await;

    // Псевдоним локальный: A называет B «ПК сына», у B своя таблица псевдонимов пуста.
    a.post("/api/aliases", json!({ "device_id": b.id(), "alias": "ПК сына" })).await;
    let aliases_a = a.get("/api/aliases").await;
    assert_eq!(aliases_a["aliases"][0]["alias"], "ПК сына");
    assert_eq!(aliases_a["aliases"][0]["device_id"], b.id());
    let aliases_b = b.get("/api/aliases").await;
    assert!(aliases_b["aliases"].as_array().unwrap().is_empty(), "alias must stay local to A: {aliases_b}");

    // Выдача доступа устройству из другой семьи: только владелец группы, только известная область.
    let (st, err) = b.post_status("/api/grants", json!({
        "grantee_device": "ext-device-1", "scope": "messenger"
    })).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "non-owner must not grant: {err}");

    let (st, err) = a.post_status("/api/grants", json!({
        "grantee_device": "ext-device-1", "scope": "root"
    })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "unknown scope must be rejected: {err}");

    let created = a.post("/api/grants", json!({
        "grantee_device": "ext-device-1", "scope": "disks", "perms": "list,read"
    })).await;
    let grant_id = created["grant_id"].as_str().unwrap().to_string();
    let list = a.get("/api/grants").await;
    let g = &list["grants"][0];
    assert_eq!(g["scope"], "disks");
    assert_eq!(g["perms"], "list,read");
    assert_eq!(g["status"], "active");
    assert_eq!(g["grantee_device"], "ext-device-1");

    // Участник группы по умолчанию имеет права, удалённое управление — нет.
    let net_id = a.get("/api/status").await["network"][0].as_str().unwrap().to_string();
    {
        let conn = a.node.db.lock().unwrap();
        assert!(dpp::access::check_grant(&conn, &net_id, &b.id(), "disks", "read"));
        assert!(!dpp::access::check_grant(&conn, &net_id, &b.id(), "remote_control", "control"));
        assert!(dpp::access::check_grant(&conn, &net_id, "ext-device-1", "disks", "read"));
        assert!(!dpp::access::check_grant(&conn, &net_id, "ext-device-1", "disks", "write"));
        assert!(!dpp::access::check_grant(&conn, &net_id, "ext-device-2", "disks", "read"));
    }

    a.post(&format!("/api/grants/{grant_id}/revoke"), json!({})).await;
    let list = a.get("/api/grants").await;
    assert_eq!(list["grants"][0]["status"], "revoked");
    {
        let conn = a.node.db.lock().unwrap();
        assert!(!dpp::access::check_grant(&conn, &net_id, "ext-device-1", "disks", "read"), "revoked grant must not apply");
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

    let (st, err) = a.post_status("/api/calls/signal", json!({
        "to_device": b.id(), "kind": "teleport", "data": {}
    })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "unknown kind must be rejected: {err}");

    let (st, err) = a.post_status("/api/calls/signal", json!({
        "to_device": "unknown-device", "kind": "ring", "data": {}
    })).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "call to a stranger must be rejected: {err}");

    let sent = a.post("/api/calls/signal", json!({
        "to_device": b.id(), "kind": "ring", "data": { "sdp": "v=0" }
    })).await;
    let call_id = sent["call_id"].as_str().unwrap().to_string();
    a.post("/api/calls/signal", json!({
        "to_device": b.id(), "call_id": call_id, "kind": "offer", "data": { "sdp": "v=0 offer" }
    })).await;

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
    assert!(kinds.contains(&"ring".to_string()), "ring must arrive on B: {signals_b}");
    assert!(kinds.contains(&"offer".to_string()), "offer must arrive on B: {signals_b}");

    // Ответ (answer) доходит обратно до A.
    b.post("/api/calls/signal", json!({
        "to_device": a.id(), "call_id": call_id, "kind": "answer", "data": { "sdp": "v=0 answer" }
    })).await;
    b.sync_all().await;
    a.sync_all().await;
    let signals_a = a.get("/api/calls/signals").await;
    assert!(signals_a["signals"].as_array().unwrap().iter().any(|s| s["kind"] == "answer" && s["call_id"] == call_id.as_str()), "answer must arrive on A: {signals_a}");

    a.stop();
    b.stop();
}

#[tokio::test]
async fn extras_proxy_calendar_projects_playlists_positions_and_bundle() {
    let mut a = TestNode::start("Узел A").await;
    create_network(&a).await;

    // Прокси: валидация схемы.
    let (st, err) = a.post_status("/api/proxy", json!({ "url": "ftp://x" })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "bad proxy scheme must be rejected: {err}");
    a.post("/api/proxy", json!({ "url": "socks5://127.0.0.1:1080" })).await;
    assert_eq!(a.get("/api/proxy").await["proxy_url"], "socks5://127.0.0.1:1080");
    a.post("/api/proxy", json!({ "url": "" })).await;

    // Календарь: создание, отметка, удаление.
    let ev = a.post("/api/calendar", json!({
        "title": "Позвонить родителям", "starts_at": "2026-12-20T18:00", "remind_minutes": 30
    })).await;
    let ev_id = ev["event_id"].as_str().unwrap().to_string();
    assert_eq!(a.get("/api/calendar").await["events"][0]["title"], "Позвонить родителям");
    a.patch(&format!("/api/calendar/{ev_id}"), json!({ "done": true })).await;
    assert_eq!(a.get("/api/calendar").await["events"][0]["done"], true);
    let resp = a.client.delete(format!("{}/api/calendar/{ev_id}", a.local)).send().await.unwrap();
    assert!(resp.status().is_success());
    assert!(a.get("/api/calendar").await["events"].as_array().unwrap().is_empty());

    // Проекты и документы.
    let prj = a.post("/api/projects", json!({ "name": "Ремонт", "description": "дача" })).await;
    let prj_id = prj["project_id"].as_str().unwrap().to_string();
    a.post(&format!("/api/projects/{prj_id}/docs"), json!({ "title": "Смета", "body": "100 руб" })).await;
    let docs = a.get(&format!("/api/projects/{prj_id}/docs")).await;
    assert_eq!(docs["docs"][0]["title"], "Смета");
    let (st, _) = a.post_status("/api/projects/prj_missing/docs", json!({ "title": "x" })).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Медиа: внешний источник, позиция, плейлист.
    let m = a.post("/api/media", json!({ "url": "https://example.org/v.mp4", "title": "Фильм" })).await;
    let mid = m["source_id"].as_str().unwrap().to_string();
    a.post(&format!("/api/media/{mid}/position"), json!({ "position": 123.5 })).await;
    assert_eq!(a.get(&format!("/api/media/{mid}/position")).await["position"], 123.5);
    let (st, _) = a.post_status(&format!("/api/media/{mid}/position"), json!({ "position": -1 })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let pl = a.post("/api/playlists", json!({ "name": "Вечер" })).await;
    let pl_id = pl["playlist_id"].as_str().unwrap().to_string();
    a.post(&format!("/api/playlists/{pl_id}/items"), json!({ "media_id": mid })).await;
    let full = a.get(&format!("/api/playlists/{pl_id}")).await;
    assert_eq!(full["items"][0]["media_id"], mid);
    assert_eq!(full["items"][0]["title"], "Фильм");
    let resp = a.client.delete(format!("{}/api/playlists/{pl_id}/items/{mid}", a.local)).send().await.unwrap();
    assert!(resp.status().is_success());
    assert!(a.get(&format!("/api/playlists/{pl_id}")).await["items"].as_array().unwrap().is_empty());

    // Расписание бэкапов.
    let (st, _) = a.post_status("/api/backups/schedule", json!({ "interval_hours": 99999 })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    a.post("/api/backups/schedule", json!({ "interval_hours": 24 })).await;
    assert_eq!(a.get("/api/backups/schedule").await["interval_hours"], 24);
    a.post("/api/backups/schedule", json!({ "interval_hours": 0 })).await;

    // Пакетный перенос: экспорт и повторный импорт дают дубликаты, а не ошибки.
    a.post("/api/notes", json!({ "title": "Заметка для пакета", "body": "текст" })).await;
    let bundle = a.get("/api/bundle/export").await;
    let events = bundle["events"].as_array().unwrap().clone();
    assert!(!events.is_empty(), "bundle must contain events");
    let imported = a.post("/api/bundle/import", json!({ "events": events })).await;
    assert_eq!(imported["errors"].as_array().unwrap().len(), 0, "re-import must not error: {imported}");
    assert_eq!(imported["accepted"], 0);
    assert_eq!(imported["duplicates"].as_u64().unwrap() as usize, events.len());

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
        .post(format!("{}/api/files?name=voice.webm&mime=audio/webm&share=true", a.local))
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
    assert!(blob_dir.join("enc").exists(), "encrypted marker must be written");
    let raw_chunk = std::fs::read(blob_dir.join("0.chunk")).unwrap();
    assert_ne!(raw_chunk, bytes[..CHUNK_SIZE].to_vec(), "chunk on disk must not be plaintext");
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
    let files = a.get("/api/files").await["files"].as_array().unwrap().clone();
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
    let policy = b.post(&format!("/api/files/{file_id}/policy"), json!({"storage": "on_demand"})).await;
    assert_eq!(policy["dropped_chunks"], 2);
    let on_b = b.get("/api/files").await["files"].as_array().unwrap().clone();
    let fb = on_b.iter().find(|f| f["file_id"] == file_id).unwrap();
    assert_eq!(fb["local_chunks"], 0);
    assert_eq!(fb["storage"], "on_demand");
    let (st, _) = b.post_status(&format!("/api/files/{file_id}/policy"), json!({"storage": "bogus"})).await;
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
    let messages = b.get(&format!("/api/chats/{chat_id}/messages")).await["messages"].as_array().unwrap().clone();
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
    b.post(&format!("/api/notifications/{nid}/read"), json!({})).await;
    assert_eq!(b.get("/api/notifications").await["unread"], 0);

    // Лимит скорости хранится в настройках.
    assert_eq!(a.get("/api/transfer/settings").await["rate_limit_kbps"], 0);
    a.post("/api/transfer/settings", json!({"rate_limit_kbps": 512})).await;
    assert_eq!(a.get("/api/transfer/settings").await["rate_limit_kbps"], 512);
    a.post("/api/transfer/settings", json!({"rate_limit_kbps": 0})).await;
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

    let on = a.post("/api/integrations", json!({ "flag": "analytics", "enabled": true })).await;
    assert_eq!(on["flags"]["analytics"], true);
    assert_eq!(on["flags"]["ads"], false);

    let (st, _) = a.post_status("/api/integrations", json!({ "flag": "unknown", "enabled": true })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    a.post("/api/entitlements", json!({ "subject": "acc_main", "kind": "ads_disabled" })).await;
    let list = a.get("/api/entitlements").await;
    assert_eq!(list["entitlements"][0]["subject"], "acc_main");
    assert_eq!(list["entitlements"][0]["kind"], "ads_disabled");
    assert_eq!(a.get("/api/integrations").await["entitlements"][0]["kind"], "ads_disabled");
}

#[tokio::test]
async fn admin_panel_overview_ads_feedback_analytics_audit_and_roles() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    let ov = a.get("/api/admin/overview").await;
    assert_eq!(ov["role"], "owner");
    assert_eq!(ov["ads"]["global_enabled"], false);

    let r = a.post("/api/admin/ads/global", json!({ "enabled": true })).await;
    assert_eq!(r["global_enabled"], true);
    assert_eq!(a.get("/api/admin/overview").await["ads"]["global_enabled"], true);

    a.post("/api/admin/ads/exempt", json!({ "subject": "dev_x", "disabled": true })).await;
    assert_eq!(a.get("/api/admin/overview").await["ads"]["exemptions"], 1);

    let fb = a.post("/api/feedback", json!({ "category": "bug", "body": "Не открывается фото" })).await;
    let id = fb["id"].as_str().unwrap().to_string();
    let list = a.get("/api/admin/feedback").await;
    assert_eq!(list["feedback"][0]["status"], "new");
    a.post("/api/admin/feedback", json!({ "id": id, "reply": "Исправлено" })).await;
    let list = a.get("/api/admin/feedback").await;
    assert_eq!(list["feedback"][0]["status"], "answered");
    assert_eq!(list["feedback"][0]["reply"], "Исправлено");

    a.post("/api/analytics/events", json!({ "events": [ { "module": "chats" }, { "module": "secret" }, { "module": "files", "kind": "open" } ] })).await;
    assert_eq!(a.get("/api/admin/overview").await["analytics"]["events_total"], 2);
    assert_eq!(a.get("/api/admin/analytics").await["suppressed"], true);

    let g = a.post("/api/admin/groups", json!({ "name": "Семья" })).await;
    assert!(g["group_id"].as_str().unwrap().starts_with("grp_"));

    let audit = a.get("/api/admin/audit").await;
    assert!(audit["audit"].as_array().unwrap().len() >= 3);

    // Support: просмотр и обращения можно, реклама и настройки — нельзя.
    a.post("/api/admin/settings", json!({ "role": "support", "maintenance_message": "Работы" })).await;
    assert_eq!(a.get("/api/admin/settings").await["role"], "support");
    assert_eq!(a.get("/api/admin/settings").await["maintenance_message"], "Работы");
    let (st, _) = a.post_status("/api/admin/ads/global", json!({ "enabled": false })).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    a.post("/api/admin/feedback", json!({ "id": id, "status": "closed" })).await;
    assert_eq!(a.get("/api/admin/feedback").await["feedback"][0]["status"], "closed");
}

#[tokio::test]
async fn analytics_regions_families_and_ad_stats() {
    let a = TestNode::start("Узел A").await;
    create_network(&a).await;

    let r = a.post("/api/analytics/region", json!({ "country": "ru", "region": "Крым" })).await;
    assert_eq!(r["country"], "RU");
    assert_eq!(a.get("/api/analytics/region").await["region"], "Крым");
    let (st, _) = a.post_status("/api/analytics/region", json!({ "country": "RUS" })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let g = a.post("/api/admin/groups", json!({ "name": "Семья" })).await;
    assert!(g["group_id"].as_str().unwrap().starts_with("grp_"));

    a.post("/api/ads/events", json!({ "campaign_id": "cmp1", "kind": "impression" })).await;
    a.post("/api/ads/events", json!({ "campaign_id": "cmp1", "kind": "impression" })).await;
    a.post("/api/ads/events", json!({ "campaign_id": "cmp1", "kind": "click" })).await;
    let (st, _) = a.post_status("/api/ads/events", json!({ "campaign_id": "cmp1", "kind": "other" })).await;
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
    let ffmpeg = items.iter().find(|p| p["id"] == "codec-ffmpeg").unwrap().clone();
    assert_eq!(ffmpeg["status"], "planned");
    assert!(ffmpeg["exts"].as_array().unwrap().iter().any(|x| x == "mkv"));

    // Установка без опубликованного файла запрещена.
    let (st, _) = a.post_status("/api/plugins/install", json!({ "id": "codec-ffmpeg" })).await;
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
    let (st, _) = a.post_status("/api/plugins/install", json!({ "id": "../etc" })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = a.post_status("/api/plugins/install", json!({ "id": "no-such" })).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Удаление неустановленного компонента — ок (идемпотентно).
    a.delete("/api/plugins/codec-ffmpeg").await;
}
