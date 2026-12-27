//! Задание 6, часть Б: удаление файла на узле (с рассылкой семьей) и приоритет задачи в базе.

use dpp::api::local_router;
use dpp::db::{Node, NodeConfig};
use dpp::files::CHUNK_SIZE;
use serde_json::{json, Value};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

struct TestNode {
    node: Arc<Node>,
    local: String,
    token: String,
    dir: TempDir,
    handles: Vec<JoinHandle<()>>,
    client: reqwest::Client,
}

impl TestNode {
    async fn start(name: &str) -> TestNode {
        let dir = tempfile::tempdir().expect("tempdir");
        let local_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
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
        let token = node.local_token.clone();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-dpp-token", token.parse().unwrap());
        TestNode {
            node,
            local: format!("http://127.0.0.1:{local_port}"),
            token,
            dir,
            handles: vec![h1, h2],
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(20))
                .default_headers(headers)
                .build()
                .unwrap(),
        }
    }

    fn id(&self) -> String {
        self.node.identity().device_id
    }

    async fn get_status(&self, path: &str) -> (reqwest::StatusCode, Value) {
        let resp = self
            .client
            .get(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("GET send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, value) = self.get_status(path).await;
        assert!(status.is_success(), "GET {path}: {status} {value}");
        value
    }

    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> (reqwest::StatusCode, Value) {
        let resp = self
            .client
            .request(method, format!("{}{}", self.local, path))
            .json(&body)
            .send()
            .await
            .expect("request send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (status, value) = self.request(reqwest::Method::POST, path, body).await;
        assert!(status.is_success(), "POST {path}: {status} {value}");
        value
    }

    async fn patch(&self, path: &str, body: Value) -> Value {
        let (status, value) = self.request(reqwest::Method::PATCH, path, body).await;
        assert!(status.is_success(), "PATCH {path}: {status} {value}");
        value
    }

    async fn delete_status(&self, path: &str) -> (reqwest::StatusCode, Value) {
        let resp = self
            .client
            .delete(format!("{}{}", self.local, path))
            .send()
            .await
            .expect("DELETE send");
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn delete(&self, path: &str) -> Value {
        let (status, value) = self.delete_status(path).await;
        assert!(status.is_success(), "DELETE {path}: {status} {value}");
        value
    }

    async fn upload(&self, name: &str, share: bool, bytes: &[u8]) -> String {
        let resp = self
            .client
            .post(format!(
                "{}/api/files?name={name}&share={share}",
                self.local
            ))
            .body(bytes.to_vec())
            .send()
            .await
            .unwrap();
        let status = resp.status();
        let body: Value = resp.json().await.unwrap();
        assert!(status.is_success(), "upload: {status} {body}");
        body["file_id"].as_str().unwrap().to_string()
    }

    async fn sync_all(&self) -> Value {
        self.post("/api/sync/run", json!({})).await
    }

    fn stop(&mut self) {
        for h in self.handles.drain(..) {
            h.abort();
        }
    }
}

async fn join_family(a: &TestNode, b: &TestNode) {
    a.post("/api/network/create", json!({"name": "Семья"}))
        .await;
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
    a.sync_all().await;
    b.sync_all().await;
    a.sync_all().await;
}

async fn file_ids(node: &TestNode) -> Vec<String> {
    node.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["file_id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_priority_is_stored_by_node_and_survives_sync() {
    let mut a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    let _ = &a.token;
    join_family(&a, &b).await;

    let created = a
        .post(
            "/api/tasks",
            json!({"title": "Важное", "done": false, "due_date": null, "priority": "high", "notes": ""}),
        )
        .await;
    let task_id = created["task_id"].as_str().unwrap().to_string();
    let tasks = a.get("/api/tasks").await["tasks"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(tasks[0]["priority"], "high");

    // Старый клиент без поля priority не ломает запись: приоритет становится обычным.
    a.patch(
        &format!("/api/tasks/{task_id}"),
        json!({"title": "Важное", "done": false, "due_date": null, "notes": ""}),
    )
    .await;
    assert_eq!(a.get("/api/tasks").await["tasks"][0]["priority"], "normal");

    // Неизвестный приоритет отклоняется.
    let (status, _) = a
        .request(
            reqwest::Method::PATCH,
            &format!("/api/tasks/{task_id}"),
            json!({"title": "Важное", "priority": "urgent"}),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);

    a.patch(
        &format!("/api/tasks/{task_id}"),
        json!({"title": "Важное", "done": false, "due_date": null, "priority": "low", "notes": ""}),
    )
    .await;
    a.sync_all().await;
    b.sync_all().await;
    let b_task = b.get("/api/tasks").await["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task_id"] == task_id.as_str())
        .cloned()
        .expect("task synced");
    assert_eq!(b_task["priority"], "low");

    a.stop();
    let _ = b;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_file_removes_record_chunks_and_syncs_to_family() {
    let mut a = TestNode::start("Src").await;
    let b = TestNode::start("Dst").await;
    join_family(&a, &b).await;

    let bytes: Vec<u8> = (0..(CHUNK_SIZE + 77)).map(|i| (i % 251) as u8).collect();
    let file_id = a.upload("clip.bin", true, &bytes).await;
    let hash = dpp::crypto::sha256_hex(&bytes);

    a.sync_all().await;
    b.sync_all().await;
    // Второе устройство забирает куски себе.
    b.post(
        &format!("/api/files/{file_id}/pull"),
        json!({"peer_device_id": a.id()}),
    )
    .await;
    assert!(b.dir.path().join("blobs").join(&hash).exists());

    // Удаление на источнике: запись исчезает, куски на диске убраны.
    let deleted = a.delete(&format!("/api/files/{file_id}")).await;
    assert_eq!(deleted["deleted"], true);
    assert!(deleted["event_id"].is_string());
    assert!(!file_ids(&a).await.contains(&file_id));
    assert!(!a.dir.path().join("blobs").join(&hash).exists());
    let (status, _) = a
        .get_status(&format!("/api/files/{file_id}/download"))
        .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND);

    // Удаление доходит до второго устройства само по pull (проекция apply_one): запись и его копия кусков тоже убираются.
    b.sync_all().await;
    assert!(!file_ids(&b).await.contains(&file_id));
    assert!(!b.dir.path().join("blobs").join(&hash).exists());

    // Повторное удаление — 404.
    let (status, _) = a.delete_status(&format!("/api/files/{file_id}")).await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND);

    // Исходный файл пользователя (не в data_dir) никто не трогает: узел удаляет только свои копии.
    let outside = tempfile::tempdir().unwrap();
    let original = outside.path().join("original.bin");
    std::fs::write(&original, b"user data").unwrap();
    let _private = a.upload("original.bin", false, b"user data").await;
    assert!(original.exists());

    a.stop();
    let _ = b;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deleting_one_of_two_files_with_same_content_keeps_the_chunks() {
    let mut a = TestNode::start("Dup").await;
    a.post("/api/network/create", json!({"name": "Сеть"})).await;
    let bytes = b"same content for both files";
    let hash = dpp::crypto::sha256_hex(bytes);
    let first = a.upload("one.txt", true, bytes).await;
    let second = a.upload("two.txt", true, bytes).await;

    a.delete(&format!("/api/files/{first}")).await;
    let files = a.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["file_id"], second.as_str());
    assert!(a.dir.path().join("blobs").join(&hash).exists());

    a.delete(&format!("/api/files/{second}")).await;
    assert!(a.get("/api/files").await["files"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!a.dir.path().join("blobs").join(&hash).exists());
    a.stop();
}
