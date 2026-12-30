//! Отдающая сторона: peer-маршруты. Каждый запрос проверяется заново — домашняя сеть и TLS (или проверенное
//! соединение через интернет, если файлы через интернет здесь разрешены, и пароль доступа — [`files`]), подпись, статус и роль устройства, что ему
//! открыто — и только потом путь.

use super::access::{self, Level};
use super::fsops::{self, refused};
use super::roots::{self, Env, Root};
use super::{paths, trash, uploads, CHUNK};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::remote::{files, internet};
use crate::sync::AuthenticatedDevice;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;

/// Тело запроса без содержимого файла не больше.
const MAX_BODY: usize = 64 * 1024;
pub const HEADER_SIZE: &str = "x-explorer-size";
pub const HEADER_MTIME: &str = "x-explorer-mtime";

#[derive(Debug, Serialize, Deserialize)]
pub struct RootInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub write: bool,
    #[serde(default)]
    pub replace: bool,
    #[serde(default)]
    pub trash: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RootsReply {
    /// `full`, `shares` или `none`.
    pub access: String,
    pub roots: Vec<RootInfo>,
}

pub fn root_info(root: &Root) -> RootInfo {
    RootInfo {
        id: root.id.clone(),
        name: root.name.clone(),
        kind: root.kind.to_string(),
        write: root.write,
        replace: root.replace,
        trash: root.trash,
    }
}

pub fn peer_routes() -> Router<Arc<Node>> {
    Router::new()
        .route("/api/peer/explorer/{to}/hello", post(hello))
        .route("/api/peer/explorer/{to}/unlock", post(unlock))
        .route("/api/peer/explorer/{to}/roots", post(list_roots))
        .route("/api/peer/explorer/{to}/list", post(list))
        .route("/api/peer/explorer/{to}/read", post(read))
        .route("/api/peer/explorer/{to}/thumb", post(thumb))
        .route("/api/peer/explorer/{to}/mkdir", post(mkdir))
        .route("/api/peer/explorer/{to}/begin", post(begin))
        .route("/api/peer/explorer/{to}/chunk/{id}/{offset}", post(chunk))
        .route("/api/peer/explorer/{to}/commit", post(commit))
        .route("/api/peer/explorer/{to}/abort", post(abort))
        .route("/api/peer/explorer/{to}/trash", post(remove))
}

struct Caller {
    device: AuthenticatedDevice,
    level: Level,
    body: Vec<u8>,
}

/// Общие проверки каждого запроса. Отказы — 409: 401 и 403 остаются только за неверной подписью и отозванным
/// устройством, чтобы закрытая папка не выглядела подбором и не блокировала адрес.
async fn admit(node: &Arc<Node>, req: Request, limit: usize) -> AppResult<Caller> {
    let (device, online, body) = identify(node, req, limit).await?;
    // Через интернет одной подписи мало: устройство могли потерять. Дома пароль не нужен.
    if online && !files::allowed(node, &device) {
        return Err(refused(files::why(node)?));
    }
    let level = access::level(node, &device.device_id, &device.public_key)?;
    Ok(Caller {
        device,
        level,
        body,
    })
}

/// Кто спрашивает и пришёл ли он через интернет. Пароль доступа ещё не проверен.
async fn identify(
    node: &Arc<Node>,
    req: Request,
    limit: usize,
) -> AppResult<(AuthenticatedDevice, bool, Vec<u8>)> {
    let (parts, body) = req.into_parts();
    let online = parts.extensions.get::<internet::Caller>();
    let ip = if online.is_some() {
        // Соединение зашифровано и доказало ключ устройства; осталось, чтобы файлы через интернет здесь разрешили.
        if !internet::files_enabled(node) {
            return Err(refused("explorer_internet_off_there"));
        }
        None
    } else {
        // Без адреса соединения запрос не принимается.
        let address = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0)
            .ok_or_else(|| refused("explorer_not_home"))?;
        let ip = address.ip().to_canonical();
        if !super::source_allowed(node, &ip) {
            return Err(refused("explorer_not_home"));
        }
        if !node.tls_conns.lock().is_ok_and(|s| s.contains(&address)) {
            return Err(refused("explorer_no_tls"));
        }
        Some(ip)
    };
    let body = axum::body::to_bytes(body, limit)
        .await
        .map_err(|_| AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "body is too large"))?;
    let device =
        crate::sync::verify_peer_request(node, &parts.headers, "POST", parts.uri.path(), &body)?;
    // Получатель входит в подписанный путь: запрос, присланный одному устройству, нельзя переслать другому, где
    // отправителю открыто больше.
    let recipient = parts
        .uri
        .path()
        .strip_prefix(super::PEER_PREFIX)
        .and_then(|rest| rest.split('/').next());
    if recipient != Some(node.identity().device_id.as_str()) {
        return Err(refused("explorer_refused"));
    }
    if device.device_id == node.identity().device_id
        || crate::knocks::is_blacklisted(node, &device.device_id)
        || ip.is_some_and(|ip| crate::knocks::is_blacklisted(node, &ip.to_string()))
        // Подписало то же устройство, чей ключ доказан соединением.
        || online.is_some_and(|c| c.device_id() != device.device_id)
    {
        return Err(refused("explorer_refused"));
    }
    if !access::trusted_adult(node, &device.device_id) {
        return Err(refused("explorer_child"));
    }
    if let Some(ip) = ip {
        node.explorer.trust(ip);
    }
    Ok((device, ip.is_none(), body.to_vec()))
}

/// Пароль доступа спрашивается только через интернет.
async fn knock(node: &Arc<Node>, req: Request) -> AppResult<(AuthenticatedDevice, Vec<u8>)> {
    match identify(node, req, MAX_BODY).await? {
        (device, true, body) => Ok((device, body)),
        _ => Err(refused("explorer_refused")),
    }
}

async fn hello(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, body) = knock(&node, req).await?;
    files::hello(&node, &device, &body).map(Json)
}

async fn unlock(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, body) = knock(&node, req).await?;
    files::unlock(&node, device, &body).await.map(Json)
}

/// Работа с диском — не в цикле запросов.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| AppError::internal("explorer task failed"))?
}

/// Разобрать запрос и выполнить `work` с корнями, открытыми этому устройству.
async fn serve<B, T>(
    node: Arc<Node>,
    req: Request,
    work: impl FnOnce(&Arc<Node>, &AuthenticatedDevice, Env, B) -> AppResult<T> + Send + 'static,
) -> AppResult<T>
where
    B: serde::de::DeserializeOwned + Send + 'static,
    T: Send + 'static,
{
    let caller = admit(&node, req, MAX_BODY).await?;
    let body: B = serde_json::from_slice(&caller.body)?;
    blocking(move || {
        let env = roots::for_level(&node, &caller.level);
        work(&node, &caller.device, env, body)
    })
    .await
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Place {
    root: String,
    #[serde(default)]
    parts: Vec<String>,
}

async fn list_roots(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<RootsReply>> {
    let caller = admit(&node, req, MAX_BODY).await?;
    let _: Nothing = serde_json::from_slice(&caller.body)?;
    blocking(move || {
        let env = roots::for_level(&node, &caller.level);
        let access = match &caller.level {
            Level::Full => "full",
            Level::Shares(_) if !env.roots.is_empty() => "shares",
            Level::Shares(_) => "none",
        };
        Ok(Json(RootsReply {
            access: access.to_string(),
            roots: env.roots.iter().map(root_info).collect(),
        }))
    })
    .await
}

async fn list(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<fsops::Listing>> {
    serve(node, req, |_, _, env, body: Place| {
        fsops::list(&env, env.root(&body.root)?, &body.parts).map(Json)
    })
    .await
}

#[derive(Deserialize)]
struct Read {
    root: String,
    parts: Vec<String>,
    offset: u64,
    /// Через медленную связь куски просят поменьше; больше [`CHUNK`] не отдаётся.
    #[serde(default)]
    limit: Option<usize>,
}

async fn read(State(node): State<Arc<Node>>, req: Request) -> AppResult<Response> {
    let chunk = serve(node, req, |_, _, env, body: Read| {
        let limit = body.limit.unwrap_or(CHUNK).clamp(1, CHUNK);
        fsops::read_chunk(&env, env.root(&body.root)?, &body.parts, body.offset, limit)
    })
    .await?;
    Ok((
        [
            ("content-type", "application/octet-stream".to_string()),
            ("cache-control", "no-store".to_string()),
            (HEADER_SIZE, chunk.size.to_string()),
            (HEADER_MTIME, chunk.mtime.to_string()),
        ],
        chunk.data,
    )
        .into_response())
}

async fn thumb(State(node): State<Arc<Node>>, req: Request) -> AppResult<Response> {
    let data = serve(node, req, |node, _, env, body: Place| {
        fsops::preview(&env, env.root(&body.root)?, &body.parts, &node.data_dir)
    })
    .await?;
    Ok(image_response(data))
}

pub fn image_response(data: Vec<u8>) -> Response {
    (
        [
            ("content-type", "application/octet-stream"),
            ("cache-control", "no-store"),
        ],
        data,
    )
        .into_response()
}

async fn mkdir(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    serve(node, req, |_, _, env, body: Place| {
        let created = fsops::mkdir(&env, env.root(&body.root)?, &body.parts)?;
        Ok(Json(json!({ "created": created })))
    })
    .await
}

#[derive(Deserialize)]
struct BeginBody {
    root: String,
    parts: Vec<String>,
    size: u64,
    #[serde(default)]
    mtime: i64,
    #[serde(default)]
    overwrite: bool,
}

async fn begin(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let watcher = Arc::clone(&node);
    let (id, owner) = serve(node, req, |node, device, env, body: BeginBody| {
        let id = uploads::begin(
            node,
            uploads::Begin {
                env: &env,
                root: env.root(&body.root)?,
                parts: &body.parts,
                size: body.size,
                mtime: body.mtime,
                overwrite: body.overwrite,
                owner: &device.device_id,
            },
        )?;
        Ok((id, device.device_id.clone()))
    })
    .await?;
    uploads::watch(&watcher, id.clone(), owner);
    Ok(Json(json!({ "id": id })))
}

async fn chunk(
    State(node): State<Arc<Node>>,
    Path((_, id, offset)): Path<(String, String, u64)>,
    req: Request,
) -> AppResult<Json<Value>> {
    let caller = admit(&node, req, CHUNK).await?;
    blocking(move || {
        let owner = &caller.device.device_id;
        let upload = uploads::get(&node, &id, owner)?;
        // Доступ могли забрать, пока шла передача.
        let env = roots::for_level(&node, &caller.level);
        if !env.root(&upload.root).is_ok_and(|r| r.write) {
            uploads::abort(&node, &id, owner);
            return Err(paths::denied());
        }
        let written = uploads::write(&node, &id, owner, offset, &caller.body)?;
        Ok(Json(json!({ "written": written })))
    })
    .await
}

#[derive(Deserialize)]
struct UploadId {
    id: String,
}

async fn commit(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    serve(node, req, |node, device, env, body: UploadId| {
        // Ответ на первую просьбу мог не дойти: файл уже на месте.
        if uploads::committed(node, &body.id, &device.device_id) {
            return Ok(Json(json!({ "ok": true })));
        }
        let upload = uploads::get(node, &body.id, &device.device_id)?;
        let name = upload.parts.join("/");
        uploads::commit(node, &env, &body.id, &device.device_id)?;
        crate::applog::temp(
            node,
            "security",
            "Получен файл по сети",
            &format!("{}: {name}", device.name),
        );
        Ok(Json(json!({ "ok": true })))
    })
    .await
}

async fn abort(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    serve(node, req, |node, device, _, body: UploadId| {
        uploads::abort(node, &body.id, &device.device_id);
        Ok(Json(json!({ "ok": true })))
    })
    .await
}

/// В корзину: только своему устройству владельца (у открытых папок корзины нет) и не папку с закрытым внутри.
pub fn remove_in(env: &Env, root: &Root, parts: &[String]) -> AppResult<()> {
    if !root.trash {
        return Err(refused(if root.kind == "share" {
            "explorer_read_only"
        } else {
            "explorer_no_trash"
        }));
    }
    let Some((name, parent)) = parts.split_last() else {
        return Err(paths::denied());
    };
    paths::check_parts(parts)?;
    // Удаляется само имя (ссылка — как ссылка), а не то, куда оно ведёт.
    let target = paths::resolve(&env.policy, &root.path, parent)?.join(name);
    paths::permitted(&env.policy, &root.path, &target)?;
    let meta = std::fs::symlink_metadata(&target).map_err(fsops::io_error)?;
    if meta.file_type().is_symlink() {
        return Err(paths::denied());
    }
    // Короткое имя 8.3 раскрывается до настоящего.
    let real = paths::resolve(&env.policy, &root.path, parts)?;
    if real.parent() == Some(real.as_path())
        || env.roots.iter().any(|r| paths::inside(&real, &r.path))
        || (meta.is_dir() && env.policy.holds_denied(&real))
    {
        return Err(paths::denied());
    }
    trash::move_to_trash(&real)
}

async fn remove(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    serve(node, req, |node, device, env, body: Place| {
        remove_in(&env, env.root(&body.root)?, &body.parts)?;
        crate::applog::important(
            node,
            "info",
            "security",
            "Удалено в корзину по сети",
            &format!("{}: {}", device.name, body.parts.join("/")),
        );
        Ok(Json(json!({ "ok": true })))
    })
    .await
}
