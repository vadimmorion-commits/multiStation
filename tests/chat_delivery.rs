//! Свои изменения уходят семье сразу; адресный чат показывается только участникам.

use axum::extract::State;
use dpp::db::{Node, NodeConfig};
use dpp::sync;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

struct Peer {
    node: Arc<Node>,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn id(&self) -> String {
        self.node.identity().device_id
    }

    async fn chats(&self) -> Vec<serde_json::Value> {
        let res = dpp::chat::chats_list(State(self.node.clone()))
            .await
            .ok()
            .unwrap();
        res.0["chats"].as_array().unwrap().clone()
    }

    fn count(&self, sql: &str) -> i64 {
        self.node
            .db
            .lock()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    fn event(&self, entity: &str, op: &str, id: &str, payload: serde_json::Value) {
        dpp::events::create_local_event(&self.node, entity, op, id, payload).unwrap();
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
        advertise_url: Some(url),
    })
    .unwrap();
    tokio::spawn(dpp::server::serve_peer(node.clone(), listener));
    Peer { node, _dir: dir }
}

async fn join(owner: &Peer, member: &Peer) {
    let invite = sync::create_invite(&owner.node).unwrap();
    let code = invite["invite_code"].as_str().unwrap();
    let joined = sync::join_network(member.node.clone(), code).await.unwrap();
    if joined["joined"] != true {
        owner
            .node
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET status='active' WHERE device_id=?1",
                [&member.id()],
            )
            .unwrap();
        sync::join_network(member.node.clone(), code).await.unwrap();
    }
}

#[tokio::test]
async fn message_is_pushed_at_once_and_direct_chat_is_shown_only_to_its_members() {
    let (owner, phone, other) = (peer("pc").await, peer("phone").await, peer("other").await);
    sync::create_network(&owner.node, "f").unwrap();
    join(&owner, &phone).await;
    join(&owner, &other).await;

    let node = phone.node.clone();
    tokio::spawn(async move { sync::push_loop(&node).await });

    let chat = uuid::Uuid::new_v4().to_string();
    let msg = uuid::Uuid::new_v4().to_string();
    let started = Instant::now();
    phone.event(
        "conversation",
        "upsert",
        &chat,
        json!({"conversation_id": chat, "title": "pc", "kind": "direct", "members": [owner.id()],
               "created_at": "2026-01-01T00:00:00Z", "created_by": phone.id()}),
    );
    phone.event(
        "message",
        "create",
        &msg,
        json!({"message_id": msg, "conversation_id": chat, "sender_device_id": phone.id(),
               "sender_name": "phone", "body": "hi", "created_at": "2026-01-01T00:00:01Z"}),
    );
    while owner.count("SELECT COUNT(*) FROM messages") == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "message was not pushed"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Получатель видит чат под именем собеседника.
    let seen = owner.chats().await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["title"], "phone");
    assert_eq!(phone.chats().await[0]["title"], "pc");

    // Третье устройство данные получает (общий ключ), но чат и уведомление не показывает.
    let network = other.node.network_id().unwrap();
    let url: String = other
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT address FROM devices WHERE device_id=?1",
            [&owner.id()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        sync::sync_peer(&other.node, &network, &owner.id(), &url)
            .await
            .success
    );
    assert_eq!(other.count("SELECT COUNT(*) FROM messages"), 1);
    assert!(other.chats().await.is_empty());
    assert_eq!(
        other.count("SELECT COUNT(*) FROM notifications WHERE kind='message'"),
        0
    );
}
