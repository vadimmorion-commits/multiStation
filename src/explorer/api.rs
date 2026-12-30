//! Маршруты для своего окна (за проверкой входа и слоем детского профиля): панели, копирование, настройка доступа.

use super::access::{self, OwnDevice, Share};
use super::fsops::{refused, Listing};
use super::host::RootsReply;
use super::jobs::{self, Place, Request as Transfer, Side};
use super::{paths, roots};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn local_routes() -> Router<Arc<Node>> {
    Router::new()
        .route("/api/explorer/devices", get(devices))
        .route("/api/explorer/roots", post(list_roots))
        .route("/api/explorer/unlock", post(unlock))
        .route("/api/explorer/list", post(list))
        .route("/api/explorer/thumb", post(thumb))
        .route("/api/explorer/mkdir", post(mkdir))
        .route("/api/explorer/plan", post(plan))
        .route("/api/explorer/copy", post(copy))
        .route("/api/explorer/jobs", get(job_list))
        .route("/api/explorer/jobs/{id}/cancel", post(job_cancel))
        .route("/api/explorer/trash", post(remove))
        .route("/api/explorer/access", get(access_get).put(access_put))
}

/// Проводник открыт только взрослому: детский профиль не видит ни своих дисков, ни чужих.
fn adult(node: &Node) -> AppResult<()> {
    crate::child_mode::require_adult(node, "file explorer")
}

struct Family {
    id: String,
    name: String,
    address: String,
    child: bool,
}

/// Действующие устройства семьи, кроме этого, с именами, которые дал владелец.
fn family(node: &Node) -> AppResult<Vec<Family>> {
    let Some(network) = node.network_id() else {
        return Ok(Vec::new());
    };
    let me = node.identity().device_id;
    let rows: Vec<(String, String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut statement = conn.prepare(
            "SELECT d.device_id, COALESCE(NULLIF(a.alias, ''), d.name), COALESCE(d.address, '')
             FROM devices d
             LEFT JOIN device_aliases a ON a.owner_device_id=?2 AND a.device_id=d.device_id
             WHERE d.network_id=?1 AND d.status='active' AND d.device_id<>?2
             ORDER BY 2",
        )?;
        let rows = statement
            .query_map(params![network, me], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .filter(|(id, _, _): &(String, String, String)| {
                !crate::family_keys::is_revoked(&conn, id)
            })
            .collect()
    };
    Ok(rows
        .into_iter()
        .map(|(id, name, address)| Family {
            child: !access::trusted_adult(node, &id),
            id,
            name,
            address,
        })
        .collect())
}

/// Что можно выбрать в панели.
async fn devices(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let others: Vec<Value> = family(&node)?
        .into_iter()
        .map(|d| json!({ "device_id": d.id, "name": d.name, "has_address": !d.address.is_empty() }))
        .collect();
    Ok(Json(json!({
        "me": { "device_id": jobs::LOCAL, "name": node.identity().name },
        "devices": others,
    })))
}

#[derive(Deserialize)]
struct Unlock {
    device: String,
    password: String,
    /// Запомнить средствами системы (только Windows), как для управления экраном.
    #[serde(default)]
    remember: bool,
}

/// Пароль доступа другого устройства: через интернет без него файлы не открываются.
async fn unlock(State(node): State<Arc<Node>>, Json(body): Json<Unlock>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let peer = super::client::peer(&node, &body.device)?;
    let remember = body.remember && node.remote.can_remember();
    let reply = super::client::unlock(&node, &peer, &body.password, remember).await?;
    Ok(Json(json!(reply)))
}

#[derive(Deserialize)]
struct Device {
    device: String,
}

async fn list_roots(
    State(node): State<Arc<Node>>,
    Json(body): Json<Device>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let side = Side::new(&node, &body.device)?;
    let RootsReply { access, roots } = side.roots(&node).await?;
    Ok(Json(
        json!({ "access": access, "roots": roots, "link": side.link(&node) }),
    ))
}

async fn list(State(node): State<Arc<Node>>, Json(body): Json<Place>) -> AppResult<Json<Listing>> {
    adult(&node)?;
    paths::check_parts(&body.parts)?;
    let side = Side::new(&node, &body.device)?;
    Ok(Json(side.list(&node, &body.root, &body.parts).await?))
}

async fn thumb(State(node): State<Arc<Node>>, Json(body): Json<Place>) -> AppResult<Response> {
    adult(&node)?;
    paths::check_parts(&body.parts)?;
    let side = Side::new(&node, &body.device)?;
    let data = side.thumb(&node, &body.root, &body.parts).await?;
    Ok(super::host::image_response(data))
}

async fn mkdir(State(node): State<Arc<Node>>, Json(body): Json<Place>) -> AppResult<Json<Value>> {
    adult(&node)?;
    paths::check_parts(&body.parts)?;
    let side = Side::new(&node, &body.device)?;
    side.mkdir(&node, &body.root, &body.parts).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn plan(
    State(node): State<Arc<Node>>,
    Json(body): Json<Transfer>,
) -> AppResult<Json<jobs::Plan>> {
    adult(&node)?;
    Ok(Json(jobs::plan(&node, &body).await?))
}

async fn copy(State(node): State<Arc<Node>>, Json(body): Json<Transfer>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let id = jobs::start(&node, body).await?;
    Ok(Json(json!({ "id": id })))
}

async fn job_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    Ok(Json(json!({ "jobs": jobs::all(&node) })))
}

async fn job_cancel(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    if !jobs::cancel(&node, &id) {
        return Err(AppError::not_found("no such copy"));
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Remove {
    device: String,
    root: String,
    #[serde(default)]
    parts: Vec<String>,
    names: Vec<String>,
}

/// Удалить выбранное в корзину того устройства, где оно лежит. Окно спрашивает подтверждение до вызова.
async fn remove(State(node): State<Arc<Node>>, Json(body): Json<Remove>) -> AppResult<Json<Value>> {
    adult(&node)?;
    if body.names.is_empty() || body.names.len() > 1000 {
        return Err(AppError::bad_request("nothing is selected"));
    }
    paths::check_parts(&body.parts)?;
    paths::check_parts(&body.names)?;
    let side = Side::new(&node, &body.device)?;
    let mut removed = 0;
    let mut problems = Vec::new();
    for name in &body.names {
        let mut parts = body.parts.clone();
        parts.push(name.clone());
        match side.trash(&node, &body.root, &parts).await {
            Ok(()) => removed += 1,
            Err(e) => {
                problems.push(json!({ "path": name, "code": e.code.unwrap_or("explorer_io") }))
            }
        }
    }
    crate::applog::important(
        &node,
        "info",
        "security",
        "Удалено в корзину из проводника",
        &format!("{removed} из {}", body.names.len()),
    );
    Ok(Json(json!({ "removed": removed, "problems": problems })))
}

/// Настройка «кому что открыто на этом устройстве».
async fn access_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let owner = Arc::clone(&node);
    tokio::task::spawn_blocking(move || access_view(&owner))
        .await
        .map_err(|_| AppError::internal("explorer task failed"))?
        .map(Json)
}

fn access_view(node: &Node) -> AppResult<Value> {
    let config = access::load(node)?;
    let env = roots::owner(node);
    let devices: Vec<Value> = family(node)?
        .into_iter()
        .map(|d| {
            let own = access::active_key(node, &d.id)
                .ok()
                .flatten()
                .is_some_and(|key| {
                    config
                        .own
                        .iter()
                        .any(|o| o.device_id == d.id && o.public_key == key)
                });
            json!({ "device_id": d.id, "name": d.name, "child": d.child, "own": own })
        })
        .collect();
    let shares: Vec<Value> = config
        .shares
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "path": s.path,
                "everyone": s.everyone,
                "devices": s.devices,
                "write": s.write,
                // Папку могли удалить или переместить.
                "available": roots::share_root(&env, s).is_some(),
            })
        })
        .collect();
    Ok(json!({ "devices": devices, "shares": shares }))
}

#[derive(Deserialize)]
struct NewShare {
    /// Уже открытая папка.
    #[serde(default)]
    id: Option<String>,
    /// Новая папка: место в панели этого компьютера.
    #[serde(default)]
    place: Option<Folder>,
    #[serde(default)]
    everyone: bool,
    #[serde(default)]
    devices: Vec<String>,
    #[serde(default)]
    write: bool,
}

#[derive(Deserialize)]
struct Folder {
    root: String,
    parts: Vec<String>,
}

#[derive(Deserialize)]
struct AccessChange {
    own: Vec<String>,
    shares: Vec<NewShare>,
    /// Подтверждение: пароль программы и второй фактор.
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    totp_code: Option<String>,
    #[serde(default)]
    recovery_code: Option<String>,
}

async fn access_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<AccessChange>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let owner = Arc::clone(&node);
    // Проверка пароля и работа с диском — не в цикле запросов.
    tokio::task::spawn_blocking(move || {
        apply_access(&owner, body)?;
        access_view(&owner)
    })
    .await
    .map_err(|_| AppError::internal("explorer task failed"))?
    .map(Json)
}

/// Выдаются ли новые права: только это требует подтверждения, отобрать можно всегда.
fn widens(old: &access::Config, new: &access::Config) -> bool {
    new.own.iter().any(|o| !old.own.contains(o))
        || new.shares.iter().any(|n| {
            old.shares.iter().find(|o| o.id == n.id).is_none_or(|o| {
                (n.everyone && !o.everyone)
                    || (n.write && !o.write)
                    || (!o.everyone && n.devices.iter().any(|d| !o.devices.contains(d)))
            })
        })
}

fn apply_access(node: &Node, change: AccessChange) -> AppResult<()> {
    let old = access::load(node)?;
    let mut own = Vec::new();
    for device_id in change.own {
        let public_key = access::active_key(node, &device_id)?
            .ok_or_else(|| AppError::not_found("device not found"))?;
        if !access::trusted_adult(node, &device_id) {
            return Err(refused("explorer_child"));
        }
        own.push(OwnDevice {
            device_id,
            public_key,
        });
    }
    if change.shares.len() > access::MAX_SHARES {
        return Err(AppError::bad_request("too many open folders"));
    }
    let env = roots::owner(node);
    let mut shares: Vec<Share> = Vec::new();
    for item in change.shares {
        let (id, name, path) = match (item.id, item.place) {
            (Some(id), _) => {
                let kept = old
                    .shares
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or_else(|| AppError::not_found("open folder not found"))?;
                (id, kept.name.clone(), kept.path.clone())
            }
            (None, Some(place)) => {
                let root = env.root(&place.root)?;
                // Диск или домашняя папка целиком открываются только своему устройству.
                if place.parts.is_empty() && matches!(root.kind, "drive" | "home") {
                    return Err(refused("explorer_whole_drive"));
                }
                let real = paths::resolve(&env.policy, &root.path, &place.parts)?;
                if !real.is_dir() {
                    return Err(paths::missing());
                }
                let name = place
                    .parts
                    .last()
                    .cloned()
                    .unwrap_or_else(|| root.name.clone());
                let path = crate::organizer::io::strip_long_path(&real)
                    .to_str()
                    .ok_or_else(paths::bad_name)?
                    .to_string();
                (uuid::Uuid::new_v4().simple().to_string(), name, path)
            }
            (None, None) => return Err(AppError::bad_request("folder is not specified")),
        };
        if shares.iter().any(|s| s.id == id) {
            return Err(AppError::bad_request("the folder is listed twice"));
        }
        shares.push(Share {
            id,
            name,
            path,
            everyone: item.everyone,
            devices: item.devices.into_iter().take(64).collect(),
            write: item.write,
        });
    }
    let new = access::Config {
        network_id: old.network_id.clone(),
        own,
        shares,
    };
    if widens(&old, &new) {
        crate::security::confirm(
            node,
            &crate::security::Proof {
                password: change.password.as_deref(),
                totp_code: change.totp_code.as_deref(),
                recovery_code: change.recovery_code.as_deref(),
            },
        )?;
    }
    access::save(node, &new)?;
    crate::applog::important(
        node,
        "info",
        "security",
        "Изменён доступ к файлам по сети",
        &format!(
            "своих устройств: {}, открытых папок: {}",
            new.own.len(),
            new.shares.len()
        ),
    );
    Ok(())
}
