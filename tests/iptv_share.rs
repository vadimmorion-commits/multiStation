//! Списки ТВ своим устройствам: без «Поделиться» ничего не отдаётся, после — плейлисты, отметки и ресурсы приходят.

use dpp::api::local_router;
use dpp::db::{Node, NodeConfig};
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
}

impl TestNode {
    async fn sync_all(&self) {
        self.post("/api/sync/run", json!({})).await;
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tv_lists_go_to_family_only_when_shared() {
    let a = TestNode::start("A").await;
    let b = TestNode::start("B").await;
    let _ = (&a.token, &a.dir, &a.handles);
    join_family(&a, &b).await;

    let m3u = "#EXTM3U\n#EXTINF:-1 group-title=\"News\",One\nhttp://example.com/1.m3u8\n\
               #EXTINF:-1,One\nhttp://example.org/1.m3u8\n#EXTINF:-1,Two\nhttp://example.com/2.m3u8\n";
    a.post(
        "/api/iptv/playlists",
        json!({"name": "Home", "content": m3u}),
    )
    .await;
    let first = a.get("/api/iptv/channels").await["channels"][0]["id"]
        .as_i64()
        .unwrap();
    let (status, _) = a
        .request(
            reqwest::Method::PUT,
            &format!("/api/iptv/channels/{first}"),
            json!({"favorite": true, "child_allowed": true}),
        )
        .await;
    assert!(status.is_success());
    a.post(
        "/api/video-sources",
        json!({"name": "Portal", "url": "http://example.com/msx"}),
    )
    .await;

    // Пока «Поделиться» не нажато, список предложений пуст и забрать нельзя.
    let found = b.post("/api/iptv/share/find", json!({})).await;
    assert_eq!(found["offers"].as_array().unwrap().len(), 0, "{found}");
    let (status, answer) = b
        .request(
            reqwest::Method::POST,
            "/api/iptv/share/load",
            json!({"device_id": a.id()}),
        )
        .await;
    assert_eq!(answer["code"], "share_off", "{status} {answer}");

    let (status, _) = a
        .request(reqwest::Method::PUT, "/api/iptv/share", json!({"on": true}))
        .await;
    assert!(status.is_success());
    let found = b.post("/api/iptv/share/find", json!({})).await;
    assert_eq!(found["offers"][0]["channels"], 2, "{found}");

    // Повторная загрузка обновляет тот же плейлист, а не плодит копии.
    for added in [1, 0] {
        let got = b
            .post("/api/iptv/share/load", json!({"device_id": a.id()}))
            .await;
        assert_eq!(got["playlists"], 1, "{got}");
        assert_eq!(got["channels"], 2, "{got}");
        assert_eq!(got["sources"], added, "{got}");
    }
    let lists = b.get("/api/iptv/playlists").await;
    assert_eq!(lists["playlists"].as_array().unwrap().len(), 1, "{lists}");
    let channels = b.get("/api/iptv/channels").await;
    let one = &channels["channels"][0];
    assert_eq!(one["name"], "One", "{channels}");
    assert_eq!(one["addresses"], 2, "{channels}");
    assert_eq!(one["favorite"], true, "{channels}");
    assert_eq!(one["child_allowed"], true, "{channels}");

    // Файл для чужого: Торрент-ТВ отдельно от IPTV, разрешений детям в нём нет.
    let ace = "#EXTM3U\n#EXTINF:-1,Ace\nacestream://0123456789012345678901234567890123456789\n";
    a.post(
        "/api/iptv/playlists",
        json!({"name": "Torrent", "content": ace}),
    )
    .await;
    let c = TestNode::start("C").await;
    let iptv = a.get("/api/iptv/export?kind=iptv").await;
    let torrent = a.get("/api/iptv/export?kind=torrent").await;
    assert_eq!(iptv["playlists"].as_array().unwrap().len(), 1, "{iptv}");
    assert_eq!(torrent["playlists"][0]["name"], "Torrent", "{torrent}");
    for file in [iptv, torrent] {
        c.post("/api/iptv/import", json!({"content": file.to_string()}))
            .await;
    }
    let channels = c.get("/api/iptv/channels").await;
    assert_eq!(channels["total"], 3, "{channels}");
    assert_eq!(
        channels["channels"][0]["child_allowed"], false,
        "{channels}"
    );
    let (_, answer) = c
        .request(
            reqwest::Method::POST,
            "/api/iptv/import",
            json!({"content": "[1]"}),
        )
        .await;
    assert_eq!(answer["code"], "share_bad_file", "{answer}");
}
