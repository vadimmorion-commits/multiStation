//! Две семьи и подставной SOCKS5 на loopback: проверяется, что «только через Tor» не имеет прямого пути ни в одном
//! вызове. Настоящих Tor и сети нет: «onion» — это имя, которое подставной прокси ведёт на порт onion второго узла.

use super::*;
use crate::contact_route::{self, Mode};
use crate::socks5::fake;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

/// Прямой адрес семьи, на который ни один запрос приходить не должен: считает соединения и сразу их рвёт.
async fn tripwire() -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (url, hits)
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn host_name(letter: char) -> String {
    format!("{}.onion", letter.to_string().repeat(56))
}

struct Family {
    node: Arc<Node>,
    dir: tempfile::TempDir,
    onion_port: u16,
    direct: Arc<AtomicUsize>,
}

impl Family {
    async fn new(name: &str) -> Family {
        let dir = tempfile::tempdir().unwrap();
        let (advertise, direct) = tripwire().await;
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().join("data"),
            node_name: name.to_string(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some(advertise),
        })
        .unwrap();
        crate::sync::create_network(&node, name).unwrap();
        Family {
            node,
            dir,
            onion_port: free_port(),
            direct,
        }
    }

    /// Включить Tor с подставным прокси; `letter` — свой onion-адрес, `None` — только исходящие.
    async fn tor(&self, socks: SocketAddr, letter: Option<char>) {
        let set = |k: &str, v: &str| self.node.set_setting(k, v).unwrap();
        set("tor_enabled", "1");
        set("tor_socks", &socks.to_string());
        set("tor_onion_port", &self.onion_port.to_string());
        if let Some(letter) = letter {
            let hs = self.dir.path().join("hs");
            std::fs::create_dir_all(&hs).unwrap();
            std::fs::write(hs.join("hostname"), host_name(letter)).unwrap();
            set("tor_hs_dir", hs.to_str().unwrap());
        }
        crate::tor::apply_listener(&self.node).await;
    }

    async fn code(&self) -> String {
        code_get(State(Arc::clone(&self.node))).await.unwrap().0["code"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn request(&self, code: &str, route: Option<&str>) -> AppResult<Value> {
        let mut body = json!({ "code": code, "intro": "сосед" });
        if let Some(route) = route {
            body["route"] = json!(route);
        }
        request_send(State(Arc::clone(&self.node)), Json(body))
            .await
            .map(|j| j.0)
    }

    fn only_contact(&self) -> Contact {
        let mut all = contacts_where(&self.node, "1=1");
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    async fn say(&self, text: &str) -> Value {
        let id = self.only_contact().id;
        message_send(
            State(Arc::clone(&self.node)),
            Path(id),
            Json(json!({ "body": text })),
        )
        .await
        .unwrap()
        .0
    }

    async fn inbox(&self) -> Vec<String> {
        let id = self.only_contact().id;
        messages_list(State(Arc::clone(&self.node)), Path(id))
            .await
            .unwrap()
            .0["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["direction"] == "in")
            .map(|m| m["body"].as_str().unwrap().to_string())
            .collect()
    }

    fn direct_hits(&self) -> usize {
        self.direct.load(Ordering::SeqCst)
    }
}

fn onion_url(letter: char) -> String {
    format!("http://{}", host_name(letter))
}

/// Хозяин (onion `h`) и гость (onion `g`), оба с Tor; прокси ведёт каждое имя на порт onion своей семьи.
async fn two_families() -> (Family, Family, fake::FakeSocks) {
    let host = Family::new("Host").await;
    let guest = Family::new("Guest").await;
    let routes = [
        (host_name('h'), host.onion_port),
        (host_name('g'), guest.onion_port),
    ];
    let proxy = fake::start(move |name| {
        routes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, port)| SocketAddr::from(([127, 0, 0, 1], *port)))
    })
    .await;
    host.tor(proxy.addr, Some('h')).await;
    host.node.set_setting("tor_share_onion", "1").unwrap();
    guest.tor(proxy.addr, Some('g')).await;
    (host, guest, proxy)
}

#[tokio::test]
async fn tor_only_contact_never_gets_a_direct_connection() {
    let (host, guest, proxy) = two_families().await;
    let code = host.code().await;
    // В коде есть и прямой адрес: гость, выбравший Tor, не должен к нему даже подключаться.
    assert_eq!(addresses_of(&parse_code(&code).unwrap()).len(), 2);
    guest.request(&code, Some("tor")).await.unwrap();

    let at_host = host.only_contact();
    assert_eq!(
        at_host.addresses,
        [onion_url('g')],
        "прямые адреса гость не слал"
    );
    let route = contact_route::of(&host.node, &at_host.id).unwrap();
    assert_eq!(
        route.mode,
        Some(Mode::Tor),
        "пришедшему через Tor отвечаем так же"
    );

    let _ = accept(
        State(Arc::clone(&host.node)),
        Path(at_host.id.clone()),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        guest.only_contact().status,
        "trial",
        "решение дошло через Tor"
    );

    assert_eq!(guest.say("привет").await["delivered"], true);
    assert_eq!(host.say("здравствуйте").await["delivered"], true);
    assert_eq!(host.inbox().await, ["привет"]);
    assert_eq!(guest.inbox().await, ["здравствуйте"]);
    let _ = refresh(
        State(Arc::clone(&guest.node)),
        Path(guest.only_contact().id),
    )
    .await
    .unwrap();

    // Остальные исходящие пути: обновления, статус релиза, смена ключа, поиск посредника.
    let _ = promote(
        State(Arc::clone(&host.node)),
        Path(host.only_contact().id),
        Json(json!({ "relation": "friend" })),
    )
    .await
    .unwrap();
    assert!(relay_candidates(&host.node).is_empty());
    assert!(relay_candidates(&guest.node).is_empty());
    // Обновление программы — большой файл: через Tor не запрашивается вовсе.
    let before = proxy.asked.lock().unwrap().len();
    assert!(update_offers(&guest.node).await.is_empty());
    let friend = guest.only_contact().id;
    let refused = update_file(&guest.node, &friend, "exe").await;
    assert!(refused.is_err());
    assert_eq!(proxy.asked.lock().unwrap().len(), before);
    status_from_contacts(&guest.node).await;
    rotate_after_revoke(&guest.node).await;
    assert!(!guest.only_contact().rotation_pending, "смена ключа дошла");
    assert_eq!(guest.say("после смены ключа").await["delivered"], true);

    assert_eq!((host.direct_hits(), guest.direct_hits()), (0, 0));
    let asked = proxy.asked.lock().unwrap();
    assert!(!asked.is_empty());
    assert!(
        asked
            .iter()
            .all(|a| a.atyp == 3 && a.host.ends_with(".onion") && a.port == 80),
        "прокси получает только имена onion: {asked:?}"
    );
}

#[tokio::test]
async fn without_tor_nothing_leaves_and_the_queue_is_delivered_later() {
    let (host, guest, proxy) = two_families().await;
    let code = host.code().await;
    guest.request(&code, Some("tor")).await.unwrap();
    let at_host = host.only_contact().id;
    let _ = accept(State(Arc::clone(&host.node)), Path(at_host), None)
        .await
        .unwrap();

    // Tor не запущен: понятный код, сообщение в очереди, прямых соединений нет.
    let closed = SocketAddr::from(([127, 0, 0, 1], free_port()));
    guest
        .node
        .set_setting("tor_socks", &closed.to_string())
        .unwrap();
    let sent = guest.say("в очередь").await;
    assert_eq!(
        (sent["delivered"].as_bool(), sent["code"].as_str()),
        (Some(false), Some("tor_not_running"))
    );
    process_queue(&guest.node, now() + 3600).await;

    // Tor выключен в настройках: то же самое.
    guest.node.set_setting("tor_enabled", "0").unwrap();
    assert_eq!(guest.say("выключено").await["code"], "tor_disabled");
    process_queue(&guest.node, now() + 7200).await;
    assert!(relay_candidates(&guest.node).is_empty());
    status_from_contacts(&guest.node).await;

    // Сервис другой семьи не отвечает.
    guest.node.set_setting("tor_enabled", "1").unwrap();
    let gone = fake::start(|_| None).await;
    guest
        .node
        .set_setting("tor_socks", &gone.addr.to_string())
        .unwrap();
    assert_eq!(guest.say("недоступен").await["code"], "tor_unreachable");
    assert_eq!((host.direct_hits(), guest.direct_hits()), (0, 0));
    assert!(host.inbox().await.is_empty());

    guest
        .node
        .set_setting("tor_socks", &proxy.addr.to_string())
        .unwrap();
    process_queue(&guest.node, now() + 100_000).await;
    let mut arrived = host.inbox().await;
    arrived.sort();
    assert_eq!(arrived, ["в очередь", "выключено", "недоступен"]);
    assert_eq!((host.direct_hits(), guest.direct_hits()), (0, 0));
}

#[tokio::test]
async fn a_request_through_tor_needs_an_own_onion_and_an_onion_in_the_code() {
    let host = Family::new("Host").await;
    let guest = Family::new("Guest").await;
    let proxy = fake::start(|_| None).await;
    let plain_code = host.code().await;

    let code = |r: AppResult<Value>| r.unwrap_err().code;
    assert_eq!(
        code(guest.request(&plain_code, Some("tor")).await),
        Some("tor_disabled")
    );
    guest.tor(proxy.addr, None).await;
    assert_eq!(
        code(guest.request(&plain_code, Some("tor")).await),
        Some("route_no_onion")
    );
    host.tor(proxy.addr, Some('h')).await;
    host.node.set_setting("tor_share_onion", "1").unwrap();
    let with_onion = host.code().await;
    assert_eq!(
        code(guest.request(&with_onion, Some("tor")).await),
        Some("tor_onion_required")
    );
    assert!(contacts_where(&guest.node, "1=1").is_empty());
    assert_eq!(host.direct_hits(), 0);
    assert!(proxy.asked.lock().unwrap().is_empty());
    // Отклонённая попытка не оставила маршрута: без выбора Tor следующий запрос идёт обычным путём.
    let routes: i64 = guest
        .node
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM contact_route", [], |r| r.get(0))
        .unwrap();
    assert_eq!(routes, 0);
}

#[tokio::test]
async fn onion_port_serves_contacts_only_and_trusts_nothing_about_loopback() {
    let (host, guest, _proxy) = two_families().await;
    let base = format!("http://127.0.0.1:{}", host.onion_port);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for path in [
        "/api/peer/health",
        "/api/peer/join",
        "/api/peer/keys",
        "/api/peer/sync/pull",
        "/api/peer/sync/push",
        "/api/peer/tunnel/poll",
        "/api/peer/tunnel/contact/poll",
        "/api/status",
        "/",
    ] {
        let got = client.post(format!("{base}{path}")).body("{}").send();
        assert_eq!(got.await.unwrap().status().as_u16(), 404, "{path}");
    }
    // Чужой не получает прав от адреса 127.0.0.1 и не может перебором отключить приём для настоящих контактов.
    for _ in 0..40 {
        let got = client
            .post(format!("{base}/api/peer/contact/message"))
            .body("{}")
            .send();
        assert_eq!(got.await.unwrap().status().as_u16(), 401);
    }
    let too_big = client
        .post(format!("{base}/api/peer/contact/message"))
        .body(vec![b' '; 200 * 1024])
        .send();
    assert_eq!(too_big.await.unwrap().status().as_u16(), 413);
    guest
        .request(&host.code().await, Some("tor"))
        .await
        .unwrap();
    // Ограничители своей сети и интерфейса этих запросов не видели, чёрный список не менялся.
    assert_eq!(host.node.dos.tracked(true), 0);
    assert!(crate::knocks::list_blacklist(&host.node)
        .unwrap()
        .is_empty());

    // Выключение Tor закрывает порт.
    host.node.set_setting("tor_enabled", "0").unwrap();
    crate::tor::apply_listener(&host.node).await;
    let after = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("{base}/api/peer/contact/message"))
        .send()
        .await;
    assert!(after.is_err());
}

#[tokio::test]
async fn request_through_onion_cannot_point_us_at_a_direct_server() {
    let (host, guest, _proxy) = two_families().await;
    let their = ensure_key(&guest.node).unwrap();
    let mine = ensure_key(&host.node).unwrap();
    let (trap, hits) = tripwire().await;
    // Посторонний, знающий onion и секрет из кода, шлёт запрос прямо на onion-порт с «своим» сервером в адресах.
    let send = |addresses: Value| {
        let body = serde_json::to_vec(&json!({
            "public_key": their.public_key, "name": "x", "secret": mine.secret, "intro": "x",
            "addresses": addresses,
        }))
        .unwrap();
        let (timestamp, nonce) = (now(), uuid::Uuid::new_v4().to_string());
        let input = crypto::request_signing_input(
            "POST",
            "/api/peer/contact/request",
            timestamp,
            &nonce,
            &body,
        );
        let signature = crypto::sign(&signing_key_of(&their).unwrap(), input.as_bytes());
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!(
                "http://127.0.0.1:{}/api/peer/contact/request",
                host.onion_port
            ))
            .header(HEADER_DEVICE, &their.public_key)
            .header(HEADER_TIMESTAMP, timestamp)
            .header(HEADER_NONCE, nonce)
            .header(HEADER_SIGNATURE, signature)
            .body(body)
            .send()
    };
    assert_eq!(send(json!([trap])).await.unwrap().status().as_u16(), 400);
    assert_eq!(
        send(json!([trap, onion_url('g')]))
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    assert_eq!(host.only_contact().addresses, [onion_url('g')]);
    let id = host.only_contact().id;
    let _ = accept(State(Arc::clone(&host.node)), Path(id), None)
        .await
        .unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

/// Подписанный запрос контакта прямо на onion-порт `port`, с любыми адресами внутри (без шифрования).
async fn signed_post(port: u16, key: &FamKey, path: &str, body: Value) -> u16 {
    let body = serde_json::to_vec(&body).unwrap();
    let (timestamp, nonce) = (now(), uuid::Uuid::new_v4().to_string());
    let input = crypto::request_signing_input("POST", path, timestamp, &nonce, &body);
    let signature = crypto::sign(&signing_key_of(key).unwrap(), input.as_bytes());
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://127.0.0.1:{port}{path}"))
        .header(HEADER_DEVICE, &key.public_key)
        .header(HEADER_TIMESTAMP, timestamp)
        .header(HEADER_NONCE, nonce)
        .header(HEADER_SIGNATURE, signature)
        .body(body)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn contact_that_already_uses_encryption_is_served_over_tor() {
    let (host, guest, _proxy) = two_families().await;
    let code = host.code().await;
    let mine = ensure_key(&host.node).unwrap();
    let theirs = ensure_key(&guest.node).unwrap();
    // Обе стороны уже обменивались зашифрованно (раньше, прямым путём): открытые запросы они отклоняют.
    crate::contact_enc::mark_supported(&guest.node, &mine.public_key);
    crate::contact_enc::mark_supported(&host.node, &theirs.public_key);

    guest.request(&code, Some("tor")).await.unwrap();
    let id = host.only_contact().id;
    let _ = accept(State(Arc::clone(&host.node)), Path(id), None)
        .await
        .unwrap();
    assert_eq!(
        guest.only_contact().status,
        "trial",
        "решение дошло через Tor"
    );
    assert_eq!(guest.say("зашифровано").await["delivered"], true);
    assert_eq!(host.say("и обратно").await["delivered"], true);
    assert_eq!(host.inbox().await, ["зашифровано"]);
    assert_eq!(guest.inbox().await, ["и обратно"]);

    // Зашифрованное тело слой читает сам: у onion-порта свой предел, а не 32 МБ.
    let oversized = axum::http::Request::builder()
        .method("POST")
        .uri("/api/peer/contact/message")
        .header(crate::contact_enc::HEADER_ENC, "1")
        .body(axum::body::Body::from(vec![0u8; 200 * 1024]))
        .unwrap();
    let got = crate::tor::router(Arc::clone(&host.node))
        .oneshot(oversized)
        .await
        .unwrap();
    assert_eq!(got.status().as_u16(), 413);
}

#[tokio::test]
async fn known_contact_cannot_give_a_direct_address_through_tor() {
    let (host, guest, _proxy) = two_families().await;
    let code = host.code().await;
    guest.request(&code, Some("tor")).await.unwrap();
    let id = host.only_contact().id;
    let _ = accept(State(Arc::clone(&host.node)), Path(id), None)
        .await
        .unwrap();
    let theirs = ensure_key(&guest.node).unwrap();
    let (trap, hits) = tripwire().await;
    // Запросы ниже — без шифрования (так шлёт прежняя версия): признак поддержки снят.
    host.node
        .set_setting(&format!("contact_enc:{}", theirs.public_key), "0")
        .unwrap();

    let message = json!({ "body": "x", "addresses": [trap] });
    assert_eq!(
        signed_post(
            host.onion_port,
            &theirs,
            "/api/peer/contact/message",
            message
        )
        .await,
        200
    );
    assert_eq!(host.only_contact().addresses, [onion_url('g')]);

    let new = crypto::generate_signing_key();
    let new_public = crypto::b64_encode(new.verifying_key().as_bytes());
    let proof = crypto::sign(
        &new,
        format!("dpp-contact-rotate:{}:{new_public}", theirs.public_key).as_bytes(),
    );
    let rotate = json!({ "new_public_key": new_public, "proof": proof, "addresses": [trap] });
    assert_eq!(
        signed_post(host.onion_port, &theirs, "/api/peer/contact/rotate", rotate).await,
        200
    );
    assert_eq!(host.only_contact().their_key, new_public);
    assert_eq!(host.only_contact().addresses, [onion_url('g')]);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_request_that_went_through_tor_pins_the_route() {
    let (host, guest, _proxy) = two_families().await;
    // В коде только onion: «обычный» путь сам идёт через Tor.
    let mut code = parse_code(&host.code().await).unwrap();
    code["addresses"] = json!([onion_url('h')]);
    let code = format!(
        "dppc2.{}",
        crypto::b64_encode(&serde_json::to_vec(&code).unwrap())
    );
    guest.request(&code, None).await.unwrap();
    let at_guest = guest.only_contact();
    assert_eq!(
        contact_route::of(&guest.node, &at_guest.id).unwrap().mode,
        Some(Mode::Tor)
    );
    // Другая семья позже называет прямой адрес обычным путём: мы всё равно идём только через Tor.
    let mut with_direct = at_guest.clone();
    let (trap, hits) = tripwire().await;
    with_direct.addresses.push(trap);
    save(&guest.node, &with_direct).unwrap();
    let id = host.only_contact().id;
    let _ = accept(State(Arc::clone(&host.node)), Path(id), None)
        .await
        .unwrap();
    assert_eq!(guest.say("тихо").await["delivered"], true);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(host.direct_hits(), 0);
}

#[tokio::test]
async fn tor_only_choice_of_one_family_keeps_the_others_direct_addresses() {
    let (host, guest, _proxy) = two_families().await;
    // Хозяин знает прямой адрес гостя.
    let mine = ensure_key(&host.node).unwrap();
    let direct = "http://192.168.77.7:4000".to_string();
    let theirs = ensure_key(&guest.node).unwrap();
    assert_eq!(
        signed_post(
            host.onion_port,
            &theirs,
            "/api/peer/contact/request",
            json!({
                "public_key": theirs.public_key, "name": "x", "secret": mine.secret, "intro": "x",
                "addresses": [onion_url('g')],
            })
        )
        .await,
        200
    );
    let mut known = host.only_contact();
    known.addresses = vec![direct.clone()];
    save(&host.node, &known).unwrap();
    // Повторный запрос и обычное сообщение уже только с onion прямой адрес не стирают.
    let onion_only = json!({
        "public_key": theirs.public_key, "name": "x", "secret": mine.secret, "intro": "x",
        "addresses": [onion_url('g')],
    });
    assert_eq!(
        signed_post(
            host.onion_port,
            &theirs,
            "/api/peer/contact/request",
            onion_only
        )
        .await,
        200
    );
    assert_eq!(
        host.only_contact().addresses,
        [onion_url('g'), direct.clone()]
    );
    let status = json!({ "addresses": [onion_url('g')] });
    assert_eq!(
        signed_post(host.onion_port, &theirs, "/api/peer/contact/status", status).await,
        200
    );
    assert_eq!(host.only_contact().addresses, [onion_url('g'), direct]);
}

#[tokio::test]
async fn child_device_may_only_tighten_a_route_and_events_are_replayed() {
    let host = Family::new("Host").await;
    let set = |mode: Mode, address: &str| contact_route::set(&host.node, "c1", mode, address);
    let route = || contact_route::of(&host.node, "c1").unwrap();
    set(Mode::Hub, &onion_url('z')).unwrap();

    // Устройство прежней версии сохранило событие, но не применило его: после обновления применяется из журнала.
    host.node
        .db
        .lock()
        .unwrap()
        .execute("DELETE FROM contact_route", [])
        .unwrap();
    assert_eq!(route().mode, Some(Mode::Auto));
    contact_route::replay(&host.node.db.lock().unwrap()).unwrap();
    assert_eq!(
        (route().mode, route().address),
        (Some(Mode::Hub), onion_url('z'))
    );

    host.node
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, 0, 'child', '')",
            params![host.node.identity().device_id],
        )
        .unwrap();
    set(Mode::Direct, "").unwrap();
    assert_eq!(route().mode, Some(Mode::Hub), "ослабить путь нельзя");
    set(Mode::Tor, "").unwrap();
    assert_eq!(
        (route().mode, route().address),
        (Some(Mode::Tor), onion_url('z')),
        "переход на Tor принят, вписанный взрослым адрес остался"
    );
}

#[tokio::test]
async fn route_is_saved_for_the_contact_and_checked() {
    let host = Family::new("Host").await;
    ensure_key(&host.node).unwrap();
    save(
        &host.node,
        &Contact {
            id: "c1".into(),
            name: "Соседи".into(),
            their_key: "key".into(),
            addresses: vec!["http://192.168.7.7:4000".into()],
            direction: "outgoing".into(),
            status: "friend".into(),
            intro: String::new(),
            trial_until: None,
            requested_at: 1,
            accepted_at: None,
            rotation_pending: false,
            rotation_from: String::new(),
        },
    )
    .unwrap();
    let put = |mode: &str, address: Option<&str>| {
        route_put(
            State(Arc::clone(&host.node)),
            Path("c1".to_string()),
            Json(RouteBody {
                mode: mode.into(),
                address: address.map(str::to_string),
            }),
        )
    };
    let view = list(State(Arc::clone(&host.node))).await.unwrap().0;
    assert_eq!(view["contacts"][0]["route"]["mode"], "auto");
    assert_eq!(view["contacts"][0]["route"]["has_onion"], false);
    assert!(put("pigeon", None).await.is_err());
    assert_eq!(
        put("tor", Some("http://example.org"))
            .await
            .unwrap_err()
            .code,
        Some("route_bad_address")
    );
    let saved = put("tor", Some(&host_name('z'))).await.unwrap().0;
    assert_eq!(saved["route"]["mode"], "tor");
    assert_eq!(saved["route"]["address"], onion_url('z'));
    assert_eq!(saved["route"]["has_onion"], true);
    // Без поля адрес остаётся, пустая строка убирает его.
    assert_eq!(
        put("auto", None).await.unwrap().0["route"]["address"],
        onion_url('z')
    );
    assert_eq!(
        put("auto", Some("")).await.unwrap().0["route"]["address"],
        ""
    );
}

#[test]
fn fresh_addresses_never_drop_the_other_kind_of_path() {
    let v = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let old = v(&["http://10.0.0.1:4000", "http://a.onion"]);
    assert_eq!(merged_addresses(&old, vec![]), old);
    assert_eq!(
        merged_addresses(&old, v(&["http://10.0.0.2:4000"])),
        v(&["http://10.0.0.2:4000", "http://a.onion"])
    );
    assert_eq!(
        merged_addresses(&old, v(&["http://b.onion"])),
        v(&["http://b.onion", "http://10.0.0.1:4000"]),
        "«только Tor» у другой семьи не стирает прямые адреса"
    );
}
