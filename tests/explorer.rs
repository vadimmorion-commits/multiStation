//! Проводник по сети: настоящие узлы на одном компьютере, вместо дисков — временные папки.
//! Настоящие файлы и настоящая корзина не трогаются.

use dpp::db::{Node, NodeConfig};
use dpp::explorer::access::{self, Config, OwnDevice, Share};
use dpp::explorer::jobs::{self, Place, Progress, Request};
use dpp::explorer::{uploads, CHUNK};
use dpp::sync;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::net::TcpListener;

struct Peer {
    node: Arc<Node>,
    url: String,
    /// Единственный корень устройства.
    files: PathBuf,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn id(&self) -> String {
        self.node.identity().device_id
    }
    fn write(&self, name: &str, body: &[u8]) {
        let path = self.files.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.files.join(name)).unwrap()
    }
    fn has(&self, name: &str) -> bool {
        self.files.join(name).exists()
    }
}

/// Корзина тестов — папка внутри `target` (одна на весь процесс: переменная окружения общая).
fn trash_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("explorer-trash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DPP_TRASH_DIR", &dir);
        dir
    })
}

async fn peer(name: &str) -> Peer {
    trash_dir();
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // Каталог данных программы нарочно лежит внутри отдаваемого корня: он должен быть закрыт.
    let node = Node::open(NodeConfig {
        data_dir: files.join("program-data"),
        node_name: name.into(),
        local_port: 0,
        peer_port: listener.local_addr().unwrap().port(),
        advertise_url: Some(url.clone()),
    })
    .unwrap();
    node.explorer.use_roots_for_tests(vec![files.clone()]);
    tokio::spawn(dpp::server::serve_peer(node.clone(), listener));
    Peer {
        node,
        url,
        files,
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

/// `a` копирует, `b` отдаёт.
async fn pair() -> (Peer, Peer) {
    let a = peer("Ноутбук").await;
    let b = peer("Домашний ПК").await;
    sync::create_network(&a.node, "f").unwrap();
    join(&a, &b).await;
    (a, b)
}

fn configure(owner: &Peer, own: &[&Peer], shares: Vec<Share>) {
    let own = own
        .iter()
        .map(|p| OwnDevice {
            device_id: p.id(),
            public_key: p.node.identity().public_key,
        })
        .collect();
    access::save(
        &owner.node,
        &Config {
            network_id: owner.node.network_id().unwrap(),
            own,
            shares,
        },
    )
    .unwrap();
}

fn share(owner: &Peer, folder: &str, to: &[&Peer], write: bool) -> Share {
    std::fs::create_dir_all(owner.files.join(folder)).unwrap();
    // Хранится раскрытый путь, как его записывает программа.
    let real = std::fs::canonicalize(owner.files.join(folder)).unwrap();
    Share {
        id: folder.to_string(),
        name: folder.to_string(),
        path: dpp::organizer::io::strip_long_path(&real)
            .to_string_lossy()
            .into_owned(),
        everyone: false,
        devices: to.iter().map(|p| p.id()).collect(),
        write,
    }
}

fn parts(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn place(device: &str, root: &str, path: &str) -> Place {
    Place {
        device: device.to_string(),
        root: root.to_string(),
        parts: parts(path),
    }
}

/// Подписанный запрос проводника в обход клиента: то, что может прислать изменённая программа.
async fn raw(from: &Peer, to: &Peer, op: &str, body: Value) -> (u16, Value) {
    raw_bytes(from, to, op, serde_json::to_vec(&body).unwrap()).await
}

async fn raw_bytes(from: &Peer, to: &Peer, op: &str, body: Vec<u8>) -> (u16, Value) {
    let url = format!("{}/api/peer/explorer/{}/{op}", to.url, to.id());
    let response = sync::signed_post_tls_bytes(&from.node, &url, body)
        .await
        .unwrap()
        .expect("TLS");
    let status = response.status().as_u16();
    let bytes = response.bytes().await.unwrap();
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, value)
}

async fn finished(node: &Arc<Node>, id: &str) -> Progress {
    for _ in 0..1000 {
        let job = jobs::all(node).into_iter().find(|j| j.id == id).unwrap();
        if job.state != "running" {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("копирование не закончилось");
}

async fn transfer(
    at: &Peer,
    from: Place,
    names: &[&str],
    to: Place,
    conflicts: &str,
    remove: bool,
) -> Progress {
    let request = Request {
        from,
        names: names.iter().map(|n| n.to_string()).collect(),
        to,
        conflicts: conflicts.to_string(),
        remove,
    };
    let id = jobs::start(&at.node, request).await.unwrap();
    finished(&at.node, &id).await
}

/// Незаконченных копий нигде не осталось.
fn no_parts(dir: &Path) {
    for item in std::fs::read_dir(dir).unwrap().flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".dpp-part"), "остался {name}");
        if item.file_type().unwrap().is_dir() && name != "program-data" {
            no_parts(&item.path());
        }
    }
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8 ^ seed).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_open_by_default_and_outsiders_are_refused() {
    let (a, b) = pair().await;
    b.write("secret.txt", b"secret");

    let (status, roots) = raw(&a, &b, "roots", json!({})).await;
    assert_eq!(status, 200, "{roots}");
    assert_eq!(roots["access"], "none");
    assert_eq!(roots["roots"].as_array().unwrap().len(), 0);
    for op in ["list", "thumb", "mkdir", "trash"] {
        let (status, reply) =
            raw(&a, &b, op, json!({ "root": "t0", "parts": ["secret.txt"] })).await;
        assert_eq!(
            (status, reply["code"].as_str()),
            (409, Some("explorer_denied")),
            "{op}: {reply}"
        );
    }
    let (status, _) = raw(
        &a,
        &b,
        "read",
        json!({ "root": "t0", "parts": ["secret.txt"], "offset": 0 }),
    )
    .await;
    assert_eq!(status, 409);

    // Открытым текстом не принимается ничего, даже с верной подписью в будущем.
    let plain = reqwest::Client::new()
        .post(format!("{}/api/peer/explorer/{}/roots", b.url, b.id()))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(plain.status().as_u16(), 409);
    assert!(plain.text().await.unwrap().contains("explorer_no_tls"));

    // Чужое устройство (не из этой семьи) даже с TLS не проходит.
    let stranger = peer("Чужой").await;
    sync::create_network(&stranger.node, "other").unwrap();
    assert_eq!(forged(&stranger, &b, "{}").await, 401);
    // Чужой, назвавшийся своим: номер настоящего устройства, подпись не его ключом.
    let identity = stranger.node.identity();
    assert_eq!(forged_as(&a.id(), &identity, &b, "{}").await, 401);
    // Настоящая подпись своего устройства, но запрос предназначался другому: переслать его нельзя.
    configure(&b, &[&a], Vec::new());
    let own = a.node.identity();
    assert_eq!(forged_as(&a.id(), &own, &b, "{}").await, 200);
    let (status, reply) = signed_for(&a.id(), &own, &stranger.id(), &b, "{}").await;
    assert_eq!(status, 409, "{reply}");
    assert!(reply.contains("explorer_refused"), "{reply}");
}

async fn forged(from: &Peer, to: &Peer, body: &'static str) -> u16 {
    forged_as(&from.id(), &from.node.identity(), to, body).await
}

/// Запрос программы, которая не проверяет сертификат отдающего.
async fn forged_as(device_id: &str, key: &dpp::db::Identity, to: &Peer, body: &'static str) -> u16 {
    signed_for(device_id, key, &to.id(), to, body).await.0
}

/// Запрос, подписанный для устройства `addressee` и присланный устройству `to`.
async fn signed_for(
    device_id: &str,
    key: &dpp::db::Identity,
    addressee: &str,
    to: &Peer,
    body: &'static str,
) -> (u16, String) {
    let path = format!("/api/peer/explorer/{addressee}/roots");
    let now = dpp::crypto::now_unix();
    let nonce = uuid::Uuid::new_v4().to_string();
    let input = dpp::crypto::request_signing_input("POST", &path, now, &nonce, body.as_bytes());
    let signature = dpp::crypto::sign(&dpp::db::signing_key(key).unwrap(), input.as_bytes());
    let response = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap()
        .post(format!("{}{path}", to.url.replace("http://", "https://")))
        .header(sync::HEADER_DEVICE, device_id)
        .header(sync::HEADER_TIMESTAMP, now)
        .header(sync::HEADER_NONCE, nonce)
        .header(sync::HEADER_SIGNATURE, signature)
        .body(body)
        .send()
        .await
        .unwrap();
    let status = response.status().as_u16();
    (status, response.text().await.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn own_device_copies_both_ways_without_silent_overwrite() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    let big = pattern(CHUNK * 2 + 1234, 0);
    b.write("Фото/big.bin", &big);
    b.write("Фото/вложено/note.txt", b"note");
    b.write("Фото/empty", b"");

    let got = transfer(
        &a,
        place(&b.id(), "t0", ""),
        &["Фото"],
        place("local", "t0", ""),
        "",
        false,
    )
    .await;
    assert_eq!(
        (got.state.as_str(), got.files_done, got.problems_total),
        ("done", 3, 0),
        "{got:?}"
    );
    assert_eq!(got.bytes_done, big.len() as u64 + 4);
    assert_eq!(a.read("Фото/big.bin"), big);
    assert_eq!(a.read("Фото/вложено/note.txt"), b"note");
    assert_eq!(a.read("Фото/empty"), b"");
    let modified = |p: &Peer| {
        std::fs::metadata(p.files.join("Фото/big.bin"))
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    assert_eq!(modified(&a), modified(&b), "время изменения сохраняется");

    // Картинка для значка: своя и с другого устройства; не картинка так не читается.
    let picture = b"\x89PNG not really a picture";
    b.write("Фото/pic.png", picture);
    let side = jobs::Side::new(&a.node, &b.id()).unwrap();
    let preview = side
        .thumb(&a.node, "t0", &["Фото".into(), "pic.png".into()])
        .await
        .unwrap();
    assert_eq!(preview, picture);
    assert!(side
        .thumb(&a.node, "t0", &["Фото".into(), "big.bin".into()])
        .await
        .is_err());

    // Обратно: на другое устройство.
    a.write("report.txt", b"v1");
    let sent = transfer(
        &a,
        place("local", "t0", ""),
        &["report.txt"],
        place(&b.id(), "t0", "Фото"),
        "",
        false,
    )
    .await;
    assert_eq!(sent.state, "done", "{sent:?}");
    assert_eq!(b.read("Фото/report.txt"), b"v1");

    // Занятое имя: без согласия ничего не меняется.
    a.write("report.txt", b"v2");
    let go = |conflicts: &'static str| {
        transfer(
            &a,
            place("local", "t0", ""),
            &["report.txt"],
            place(&b.id(), "t0", "Фото"),
            conflicts,
            false,
        )
    };
    let refused = go("").await;
    assert_eq!(refused.problems[0].code, "explorer_exists", "{refused:?}");
    assert_eq!(b.read("Фото/report.txt"), b"v1");
    let skipped = go("skip").await;
    assert_eq!((skipped.skipped, skipped.files_done), (1, 0));
    assert_eq!(b.read("Фото/report.txt"), b"v1");
    assert_eq!(go("rename").await.files_done, 1);
    assert_eq!(b.read("Фото/report (2).txt"), b"v2");
    assert_eq!(b.read("Фото/report.txt"), b"v1");
    assert_eq!(go("overwrite").await.files_done, 1);
    assert_eq!(b.read("Фото/report.txt"), b"v2");

    // Плану видны занятые имена.
    let plan = jobs::plan(
        &a.node,
        &Request {
            from: place("local", "t0", ""),
            names: vec!["report.txt".into()],
            to: place(&b.id(), "t0", "Фото"),
            conflicts: String::new(),
            remove: false,
        },
    )
    .await
    .unwrap();
    assert_eq!((plan.files, plan.bytes, plan.conflicts_total), (1, 2, 1));
    assert!(plan.can_replace);

    no_parts(&a.files);
    no_parts(&b.files);
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_cannot_leave_the_root_or_reach_program_data() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    b.write("ok/a.txt", b"a");
    std::fs::write(b.files.parent().unwrap().join("outside.txt"), b"outside").unwrap();
    std::fs::create_dir_all(b.files.join("Windows")).unwrap();

    let (_, listing) = raw(&a, &b, "list", json!({ "root": "t0", "parts": [] })).await;
    let names: Vec<&str> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["ok"], "каталог данных и системная папка не видны");

    let absolute = b.files.to_string_lossy().into_owned();
    for bad in [
        vec![".."],
        vec!["ok", "..", "..", "outside.txt"],
        vec!["../outside.txt"],
        vec!["..\\outside.txt"],
        vec![absolute.as_str()],
        vec!["\\\\localhost\\c$"],
        vec!["\\\\?\\C:\\"],
        vec!["C:"],
        vec!["ok", "a.txt::$DATA"],
        vec!["ok", "a.txt:stream"],
        vec!["NUL"],
        vec!["program-data"],
        vec!["program-data", "dpp.db"],
        vec!["PROGRA~1"],
        vec!["Windows"],
        vec!["ok", "a.txt."],
    ] {
        for op in ["list", "read", "thumb", "mkdir", "trash"] {
            // `PROGRA~1` на Linux — обычное имя: «создать» создало бы настоящую папку, поэтому не просим.
            if bad == ["PROGRA~1"] && op == "mkdir" {
                continue;
            }
            let (status, reply) = raw(
                &a,
                &b,
                op,
                json!({ "root": "t0", "parts": bad, "offset": 0 }),
            )
            .await;
            assert!(
                matches!(status, 400 | 404 | 409),
                "{op} {bad:?}: {status} {reply}"
            );
        }
        let (status, reply) = raw(
            &a,
            &b,
            "begin",
            json!({ "root": "t0", "parts": bad, "size": 1, "overwrite": true }),
        )
        .await;
        if bad != ["PROGRA~1"] {
            assert_ne!(status, 200, "begin {bad:?}: {reply}");
        }
    }
    // Неизвестный корень и корень целиком.
    let (status, _) = raw(&a, &b, "list", json!({ "root": "c", "parts": [] })).await;
    assert_eq!(status, 409);
    let (status, _) = raw(&a, &b, "trash", json!({ "root": "t0", "parts": [] })).await;
    assert_eq!(status, 409);
    assert!(b.has("program-data/dpp.db") || b.has("program-data"));
    assert_eq!(b.read("ok/a.txt"), b"a");
    assert!(!b.has("outside.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn family_member_sees_only_opened_folders() {
    let (a, b) = pair().await;
    b.write("private/key.txt", b"private");
    b.write("open/readme.txt", b"hello");
    b.write("inbox/old.txt", b"old");
    let open = share(&b, "open", &[&a], false);
    let inbox = share(&b, "inbox", &[&a], true);
    let other = share(&b, "private", &[], false);
    configure(&b, &[], vec![open, inbox, other]);

    let (_, roots) = raw(&a, &b, "roots", json!({})).await;
    assert_eq!(roots["access"], "shares");
    let ids: Vec<&str> = roots["roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["share-open", "share-inbox"]);
    for (root, path) in [
        ("t0", "private"),
        ("share-private", ""),
        ("share-open", "../private"),
    ] {
        let (status, _) = raw(
            &a,
            &b,
            "list",
            json!({ "root": root, "parts": parts(path) }),
        )
        .await;
        assert_ne!(status, 200, "{root}/{path}");
    }

    let got = transfer(
        &a,
        place(&b.id(), "share-open", ""),
        &["readme.txt"],
        place("local", "t0", ""),
        "",
        false,
    )
    .await;
    assert_eq!(got.state, "done", "{got:?}");
    assert_eq!(a.read("readme.txt"), b"hello");

    // Открытую папку подменили ссылкой на закрытую: за ссылкой ничего не открывается.
    #[cfg(windows)]
    {
        std::fs::rename(b.files.join("open"), b.files.join("open-moved")).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(b.files.join("open"))
            .arg(b.files.join("private"))
            .output()
            .unwrap()
            .status;
        assert!(status.success());
        let (status, reply) =
            raw(&a, &b, "list", json!({ "root": "share-open", "parts": [] })).await;
        assert_eq!(status, 409, "{reply}");
        std::fs::remove_dir(b.files.join("open")).unwrap();
        std::fs::rename(b.files.join("open-moved"), b.files.join("open")).unwrap();
    }

    // «Можно добавлять» сняли во время передачи: принятое не становится файлом.
    let (_, begun) = raw(
        &a,
        &b,
        "begin",
        json!({ "root": "share-inbox", "parts": ["late-commit.bin"], "size": 4 }),
    )
    .await;
    let late = begun["id"].as_str().unwrap().to_string();
    raw_bytes(&a, &b, &format!("chunk/{late}/0"), vec![1; 4]).await;
    let narrowed = vec![
        share(&b, "open", &[&a], false),
        share(&b, "inbox", &[&a], false),
    ];
    configure(&b, &[], narrowed);
    let (_, reply) = raw(&a, &b, "commit", json!({ "id": late })).await;
    assert_eq!(reply["code"], "explorer_read_only");
    assert!(!b.has("inbox/late-commit.bin"));
    no_parts(&b.files);
    let restored = vec![
        share(&b, "open", &[&a], false),
        share(&b, "inbox", &[&a], true),
    ];
    configure(&b, &[], restored);

    // Только чтение.
    let (_, reply) = raw(
        &a,
        &b,
        "begin",
        json!({ "root": "share-open", "parts": ["x.txt"], "size": 1 }),
    )
    .await;
    assert_eq!(reply["code"], "explorer_read_only");
    let (_, reply) = raw(
        &a,
        &b,
        "mkdir",
        json!({ "root": "share-open", "parts": ["x"] }),
    )
    .await;
    assert_eq!(reply["code"], "explorer_read_only");

    // «Можно добавлять»: новое — да, замена и корзина — нет.
    a.write("new.txt", b"new");
    a.write("old.txt", b"changed");
    let add = transfer(
        &a,
        place("local", "t0", ""),
        &["new.txt"],
        place(&b.id(), "share-inbox", ""),
        "",
        false,
    )
    .await;
    assert_eq!(add.state, "done", "{add:?}");
    assert_eq!(b.read("inbox/new.txt"), b"new");
    let replace = transfer(
        &a,
        place("local", "t0", ""),
        &["old.txt"],
        place(&b.id(), "share-inbox", ""),
        "overwrite",
        false,
    )
    .await;
    assert_eq!(replace.problems[0].code, "explorer_exists", "{replace:?}");
    assert_eq!(b.read("inbox/old.txt"), b"old");
    let (_, reply) = raw(
        &a,
        &b,
        "trash",
        json!({ "root": "share-inbox", "parts": ["old.txt"] }),
    )
    .await;
    assert_eq!(reply["code"], "explorer_read_only");
    assert!(b.has("inbox/old.txt"));

    // Доступ забрали во время передачи: следующий кусок не принимается, временный файл убран.
    let (_, begun) = raw(
        &a,
        &b,
        "begin",
        json!({ "root": "share-inbox", "parts": ["late.bin"], "size": 8 }),
    )
    .await;
    let id = begun["id"].as_str().unwrap().to_string();
    configure(&b, &[], Vec::new());
    let (status, _) = raw_bytes(&a, &b, &format!("chunk/{id}/0"), vec![1; 8]).await;
    assert_eq!(status, 409);
    assert!(!b.has("inbox/late.bin"));
    no_parts(&b.files);
}

#[tokio::test(flavor = "multi_thread")]
async fn child_and_revoked_devices_get_nothing() {
    let (a, b) = pair().await;
    b.write("a.txt", b"a");
    configure(&b, &[&a], vec![share(&b, "open", &[&a], true)]);
    let (status, _) = raw(&a, &b, "roots", json!({})).await;
    assert_eq!(status, 200);

    let sql = |query: &str| {
        b.node.db.lock().unwrap().execute(query, [a.id()]).unwrap();
    };
    sql("INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, 900, 'child', '2026-01-01')");
    let (status, reply) = raw(&a, &b, "roots", json!({})).await;
    assert_eq!(
        (status, reply["code"].as_str()),
        (409, Some("explorer_child")),
        "{reply}"
    );
    let (status, _) = raw(&a, &b, "list", json!({ "root": "t0", "parts": [] })).await;
    assert_eq!(status, 409);
    sql("DELETE FROM device_role_history WHERE device_id=?1");

    sql("UPDATE devices SET status='revoked' WHERE device_id=?1");
    let (status, _) = raw(&a, &b, "roots", json!({})).await;
    assert_eq!(status, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn unfinished_uploads_leave_nothing_behind() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    let begin = |name: &'static str, size: u64| {
        raw(
            &a,
            &b,
            "begin",
            json!({ "root": "t0", "parts": [name], "size": size }),
        )
    };
    let part_count = || {
        std::fs::read_dir(&b.files)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".dpp-part"))
            .count()
    };
    let id = |v: &Value| v["id"].as_str().unwrap().to_string();

    // Отмена.
    let (_, one) = begin("one.bin", 10).await;
    assert_eq!(part_count(), 1);
    raw(&a, &b, "abort", json!({ "id": id(&one) })).await;
    assert_eq!(part_count(), 0);

    // Больше объявленного и не по порядку.
    for (size, offset) in [(4u64, 0u64), (100, 50)] {
        let (_, begun) = begin("two.bin", size).await;
        let (status, _) = raw_bytes(
            &a,
            &b,
            &format!("chunk/{}/{offset}", id(&begun)),
            vec![0; 8],
        )
        .await;
        assert_ne!(status, 200);
        assert_eq!(part_count(), 0);
    }

    // Ответ потерялся, прислали ещё раз: последний кусок и просьба закончить повторяются без вреда.
    let (_, twice) = begin("twice.bin", 8).await;
    let steps = [(0, vec![1; 4]), (0, vec![1; 4]), (4, vec![2; 4])];
    for (offset, bytes) in steps {
        let op = format!("chunk/{}/{offset}", id(&twice));
        assert_eq!(raw_bytes(&a, &b, &op, bytes).await.0, 200);
    }
    for _ in 0..2 {
        let (status, _) = raw(&a, &b, "commit", json!({ "id": id(&twice) })).await;
        assert_eq!(status, 200);
    }
    assert_eq!(b.read("twice.bin"), [1, 1, 1, 1, 2, 2, 2, 2]);

    // Закончили раньше, чем прислали всё.
    let (_, short) = begin("three.bin", 10).await;
    raw_bytes(&a, &b, &format!("chunk/{}/0", id(&short)), vec![0; 4]).await;
    let (status, _) = raw(&a, &b, "commit", json!({ "id": id(&short) })).await;
    assert_ne!(status, 200);
    assert!(!b.has("three.bin"));
    assert_eq!(part_count(), 0);

    // Чужое устройство не трогает приём.
    let c = peer("Планшет").await;
    join(&a, &c).await;
    // Значения до замка базы: `network_id` берёт тот же замок.
    let row = [
        c.id(),
        b.node.network_id().unwrap(),
        c.node.identity().public_key,
    ];
    b.node
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT OR IGNORE INTO devices(device_id, network_id, name, public_key, status, joined_at)
             VALUES(?1, ?2, 'c', ?3, 'active', '2026-01-01')",
            row,
        )
        .unwrap();
    configure(&b, &[&a, &c], Vec::new());
    let (_, mine) = begin("four.bin", 4).await;
    let url = format!(
        "{}/api/peer/explorer/{}/chunk/{}/0",
        b.url,
        b.id(),
        id(&mine)
    );
    let response = sync::signed_post_tls_bytes(&c.node, &url, vec![9; 4])
        .await
        .unwrap();
    assert!(response.is_none_or(|r| !r.status().is_success()));
    assert_eq!(part_count(), 1);

    // Перезапуск узла: оставшееся от прошлого раза убирается.
    uploads::remove_leftovers(&b.node);
    assert_eq!(part_count(), 0);
    assert!(!b.has("four.bin"));
}

#[tokio::test(flavor = "multi_thread")]
async fn move_and_delete_go_through_the_trash() {
    let (a, b) = pair().await;
    configure(&b, &[&a], Vec::new());
    let trashed = |suffix: &str| {
        std::fs::read_dir(trash_dir())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(suffix))
    };

    a.write("move-me/x.txt", b"x");
    let moved = transfer(
        &a,
        place("local", "t0", ""),
        &["move-me"],
        place(&b.id(), "t0", ""),
        "",
        true,
    )
    .await;
    assert_eq!(moved.state, "done", "{moved:?}");
    assert_eq!(b.read("move-me/x.txt"), b"x");
    assert!(!a.has("move-me"));
    assert!(trashed("move-me"));

    // Не всё скопировалось — источник остаётся на месте.
    a.write("keep/y.txt", b"new");
    b.write("keep/y.txt", b"old");
    let partial = transfer(
        &a,
        place("local", "t0", ""),
        &["keep"],
        place(&b.id(), "t0", ""),
        "skip",
        true,
    )
    .await;
    assert_eq!((partial.state.as_str(), partial.skipped), ("done", 1));
    assert_eq!(a.read("keep/y.txt"), b"new");
    assert_eq!(b.read("keep/y.txt"), b"old");

    // Удаление на другом устройстве.
    b.write("delete-me.txt", b"d");
    let (status, reply) = raw(
        &a,
        &b,
        "trash",
        json!({ "root": "t0", "parts": ["delete-me.txt"] }),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    assert!(!b.has("delete-me.txt"));
    assert!(trashed("delete-me.txt"));
}

#[test]
fn every_local_route_is_closed_to_a_child_profile() {
    use dpp::child_mode::{gate_for, Gate};
    for (method, path) in [
        ("GET", "/api/explorer/devices"),
        ("POST", "/api/explorer/roots"),
        ("POST", "/api/explorer/unlock"),
        ("POST", "/api/explorer/list"),
        ("POST", "/api/explorer/thumb"),
        ("POST", "/api/explorer/mkdir"),
        ("POST", "/api/explorer/plan"),
        ("POST", "/api/explorer/copy"),
        ("GET", "/api/explorer/jobs"),
        ("POST", "/api/explorer/jobs/abc/cancel"),
        ("POST", "/api/explorer/trash"),
        ("GET", "/api/explorer/access"),
        ("PUT", "/api/explorer/access"),
    ] {
        assert_eq!(gate_for(method, path), Some(Gate::Adult), "{method} {path}");
    }
}
