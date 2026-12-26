//! TLS между устройствами семьи и смена ключа семьи после отзыва.

use dpp::db::{Node, NodeConfig};
use dpp::{e2ee, family_keys, peer_link, sync};
use serde_json::json;
use std::sync::Arc;
use tokio::net::TcpListener;

struct Peer {
    node: Arc<Node>,
    url: String,
    server: tokio::task::JoinHandle<()>,
    server_is_plain: bool,
    _dir: tempfile::TempDir,
}

/// `tls: false` — как прежняя версия: peer-порт понимает только простой HTTP.
async fn peer(name: &str, tls: bool) -> Peer {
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
    let server = serve(node.clone(), listener, tls);
    Peer {
        node,
        url,
        server,
        server_is_plain: !tls,
        _dir: dir,
    }
}

fn serve(node: Arc<Node>, listener: TcpListener, tls: bool) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if tls {
            dpp::server::serve_peer(node, listener).await;
        } else {
            let _ = axum::serve(listener, dpp::api::peer_router(node)).await;
        }
    })
}

async fn join(owner: &Peer, member: &Peer) {
    let invite = sync::create_invite(&owner.node).unwrap();
    let mut code = invite["invite_code"].as_str().unwrap().to_string();
    // Прежняя версия не кладёт в приглашение ключ владельца.
    if owner.server_is_plain {
        let (mut payload, key) = sync::decode_invite(&code).unwrap();
        payload.owner_key = None;
        code = format!("{}.{}", sync::encode_invite(&payload), key.unwrap());
    }
    let code = code.as_str();
    let joined = sync::join_network(member.node.clone(), code).await.unwrap();
    if joined["joined"] != true {
        let id = member.node.identity().device_id;
        owner
            .node
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET status='active' WHERE device_id=?1",
                [&id],
            )
            .unwrap();
        sync::join_network(member.node.clone(), code).await.unwrap();
    }
}

async fn sync_ok(from: &Peer, to: &Peer) {
    let network = from.node.network_id().unwrap();
    let result =
        sync::sync_peer(&from.node, &network, &to.node.identity().device_id, &to.url).await;
    assert!(result.success, "{:?}", result.error);
}

fn note(p: &Peer, id: &str) {
    dpp::events::create_local_event(&p.node, "note", "upsert", id, json!({"note_id": id, "title": id, "body": "text", "updated_at": "2026-01-01T00:00:00Z", "updated_by": "x"}))
        .unwrap();
}

fn has_note(p: &Peer, id: &str) -> bool {
    p.node
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM notes WHERE note_id=?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
        == 1
}

fn key(p: &Peer) -> String {
    e2ee::network_key(&p.node).unwrap().unwrap()
}

#[tokio::test]
async fn plain_family_moves_to_tls_without_rejoining_and_never_falls_back() {
    let owner = peer("owner", false).await;
    let mut member = peer("member", false).await;
    sync::create_network(&owner.node, "f").unwrap();
    join(&owner, &member).await;
    let owner_id = owner.node.identity().device_id;
    // Приглашение прежней версии не несло бы owner_key; здесь вход уже выполнен, метки нет.
    peer_link::forget_tls(&member.node, &owner_id);
    sync_ok(&member, &owner).await;
    assert!(!peer_link::tls_required(&member.node, &owner_id));

    // Оба обновились: тот же адрес http://, связь уже по TLS.
    owner.server.abort();
    let port = owner.url.trim_start_matches("http://").to_string();
    tokio::task::yield_now().await;
    let listener = TcpListener::bind(&port).await.unwrap();
    let upgraded = serve(owner.node.clone(), listener, true);
    owner.node.tls_clients.lock().unwrap().clear();
    let fresh = peer_link::send(
        &member.node,
        &format!("{}/api/peer/health", owner.url),
        None,
        false,
        |c, u| c.get(u),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(fresh.tls);
    assert!(peer_link::tls_required(&member.node, &owner_id));
    note(&owner, "after");
    sync_ok(&member, &owner).await;
    assert!(has_note(&member, "after"));
    let member_id = member.node.identity().device_id;
    assert!(peer_link::tls_required(&owner.node, &member_id));

    // Простой HTTP от помеченного устройства отклоняется…
    let response = reqwest::Client::new()
        .post(format!("{}/api/peer/sync/pull", owner.url))
        .header(sync::HEADER_DEVICE, &member_id)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);

    // …и сами мы на простой HTTP не переходим.
    upgraded.abort();
    tokio::task::yield_now().await;
    let listener = TcpListener::bind(&port).await.unwrap();
    let _downgraded = serve(owner.node.clone(), listener, false);
    member.node.tls_clients.lock().unwrap().clear();
    let network = member.node.network_id().unwrap();
    let result = sync::sync_peer(&member.node, &network, &owner_id, &owner.url).await;
    assert!(!result.success);
    member.server.abort();
    member.server = tokio::spawn(async {});
}

#[tokio::test]
async fn a_stranger_certificate_is_not_accepted_for_a_family_device() {
    let owner = peer("owner", true).await;
    let member = peer("member", true).await;
    let stranger = peer("stranger", true).await;
    sync::create_network(&owner.node, "f").unwrap();
    join(&owner, &member).await;
    let owner_id = owner.node.identity().device_id;
    assert!(
        peer_link::tls_required(&member.node, &owner_id),
        "join pins the owner"
    );
    // Адрес владельца «занял» чужой узел.
    member
        .node
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE devices SET address=?2 WHERE device_id=?1",
            [&owner_id, &stranger.url],
        )
        .unwrap();
    let url = format!("{}/api/peer/health", stranger.url);
    let sent = peer_link::send(&member.node, &url, None, false, |c, u| c.get(u)).await;
    assert!(sent.is_err());
}

#[tokio::test]
async fn revoke_rotates_the_key_and_only_remaining_devices_get_it() {
    let owner = peer("owner", true).await;
    let kept = peer("kept", true).await;
    let gone = peer("gone", true).await;
    sync::create_network(&owner.node, "f").unwrap();
    join(&owner, &kept).await;
    join(&owner, &gone).await;
    note(&owner, "before");
    sync_ok(&kept, &owner).await;
    sync_ok(&gone, &owner).await;
    let old_key = key(&owner);
    let sealed_before = e2ee::seal_bytes(b"chunk", &old_key).unwrap();
    let gone_id = gone.node.identity().device_id;

    dpp::events::create_local_event(
        &owner.node,
        "device",
        "revoke",
        &gone_id,
        json!({"device_id": gone_id, "revoked_at": "2026-12-26T00:00:00Z", "reason": "test"}),
    )
    .unwrap();
    family_keys::rotate(&owner.node).unwrap();
    let new_key = key(&owner);
    assert_ne!(old_key, new_key);

    // Оставшееся устройство было «не в сети» и получает ключ при следующей синхронизации.
    note(&owner, "after");
    assert_eq!(key(&kept), old_key);
    sync_ok(&kept, &owner).await;
    assert_eq!(key(&kept), new_key);
    assert!(has_note(&kept, "after"));
    // Старые данные по-прежнему читаются.
    let ring = family_keys::load(&kept.node.db.lock().unwrap());
    assert!(ring
        .iter()
        .any(|e| e2ee::open_bytes(&sealed_before, &e.key).is_ok()));

    // Отозванному ничего не достаётся.
    let network = gone.node.network_id().unwrap();
    let owner_id = owner.node.identity().device_id;
    let result = sync::sync_peer(&gone.node, &network, &owner_id, &owner.url).await;
    assert!(!result.success);
    assert_eq!(key(&gone), old_key);
    assert!(!has_note(&gone, "after"));

    // Новое устройство получает действующий ключ и всю историю.
    let late = peer("late", true).await;
    join(&owner, &late).await;
    sync_ok(&late, &owner).await;
    assert!(has_note(&late, "before") && has_note(&late, "after"));

    // Подделка без подписи владельца не принимается.
    let mut forged = ring.last().unwrap().clone();
    forged.generation += 1;
    forged.key = "A".repeat(44);
    family_keys::merge(&kept.node, &[forged]).unwrap();
    assert_eq!(key(&kept), new_key);
}
