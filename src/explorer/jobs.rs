//! Копирование и перенос между любыми двумя местами: этим компьютером и устройствами семьи. Ведёт узел, в окне
//! которого нажали кнопку: читает источник кусками и пишет в приёмник. Без согласия ничего не заменяется.

use super::client::{self, Peer};
use super::fsops::{self, refused, Chunk, Listing};
use super::host::{self, RootsReply};
use super::paths;
use super::roots;
use super::uploads;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Больше файлов и папок за один раз не берётся.
const MAX_ITEMS: usize = 50_000;
const MAX_RUNNING: usize = 3;
const KEEP_FINISHED: usize = 20;
const MAX_ERRORS: usize = 100;
const MAX_CONFLICTS: usize = 200;
/// Через интернет куски подбираются по скорости: чтобы ход был виден и обрыв стоил недорого.
const PACE_START: usize = 256 * 1024;
const PACE_MIN: usize = 64 * 1024;
const PACE_MAX: usize = 2 * 1024 * 1024;
/// Сколько ждать, пока вернётся пропавшая связь через интернет (принимающий хранит начатое дольше).
const RESUME_WITHIN: Duration = Duration::from_secs(180);
const RESUME_EVERY: Duration = Duration::from_secs(3);
/// Имя этого компьютера в запросах от своего окна.
pub const LOCAL: &str = "local";

/// Место: устройство, корень и папки под ним.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Place {
    pub device: String,
    pub root: String,
    #[serde(default)]
    pub parts: Vec<String>,
}

/// Откуда читать и куда писать.
pub enum Side {
    Local,
    Peer(Peer),
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| AppError::internal("explorer task failed"))?
}

impl Side {
    pub fn new(node: &Node, device: &str) -> AppResult<Side> {
        if device == LOCAL || device == node.identity().device_id {
            Ok(Side::Local)
        } else {
            client::peer(node, device).map(Side::Peer)
        }
    }

    fn same_device(&self, other: &Side) -> bool {
        match (self, other) {
            (Side::Local, Side::Local) => true,
            (Side::Peer(a), Side::Peer(b)) => a.device_id == b.device_id,
            _ => false,
        }
    }

    /// Как идёт связь: `local`, `home`, `direct`, `relay` или `unknown` (через интернет, путь ещё не известен).
    pub fn link(&self, node: &Node) -> &'static str {
        match self {
            Side::Local => "local",
            Side::Peer(peer) => client::link(node, peer),
        }
    }

    pub async fn roots(&self, node: &Arc<Node>) -> AppResult<RootsReply> {
        match self {
            Side::Local => {
                let node = Arc::clone(node);
                blocking(move || {
                    let env = roots::owner(&node);
                    Ok(RootsReply {
                        access: "full".into(),
                        roots: env.roots.iter().map(host::root_info).collect(),
                    })
                })
                .await
            }
            Side::Peer(peer) => client::call(node, peer, "roots", &json!({})).await,
        }
    }

    pub async fn list(&self, node: &Arc<Node>, root: &str, parts: &[String]) -> AppResult<Listing> {
        match self {
            Side::Local => {
                let (node, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                blocking(move || {
                    let env = roots::owner(&node);
                    fsops::list(&env, env.root(&root)?, &parts)
                })
                .await
            }
            Side::Peer(peer) => {
                client::call(node, peer, "list", &json!({ "root": root, "parts": parts })).await
            }
        }
    }

    pub async fn thumb(
        &self,
        node: &Arc<Node>,
        root: &str,
        parts: &[String],
    ) -> AppResult<Vec<u8>> {
        match self {
            Side::Local => {
                let (node, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                blocking(move || {
                    let env = roots::owner(&node);
                    fsops::preview(&env, env.root(&root)?, &parts, &node.data_dir)
                })
                .await
            }
            Side::Peer(peer) => client::thumb(node, peer, root, parts).await,
        }
    }

    pub async fn mkdir(&self, node: &Arc<Node>, root: &str, parts: &[String]) -> AppResult<()> {
        match self {
            Side::Local => {
                let (node, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                blocking(move || {
                    let env = roots::owner(&node);
                    fsops::mkdir(&env, env.root(&root)?, &parts).map(|_| ())
                })
                .await
            }
            Side::Peer(peer) => client::call::<Value>(
                node,
                peer,
                "mkdir",
                &json!({ "root": root, "parts": parts }),
            )
            .await
            .map(|_| ()),
        }
    }

    async fn read(
        &self,
        node: &Arc<Node>,
        root: &str,
        parts: &[String],
        offset: u64,
        limit: usize,
    ) -> AppResult<Chunk> {
        match self {
            Side::Local => {
                let (node, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                blocking(move || {
                    let env = roots::owner(&node);
                    fsops::read_chunk(&env, env.root(&root)?, &parts, offset, limit)
                })
                .await
            }
            Side::Peer(peer) => client::read(node, peer, root, parts, offset, limit).await,
        }
    }

    async fn begin(
        &self,
        node: &Arc<Node>,
        to: (&str, &[String]),
        size: u64,
        mtime: i64,
        overwrite: bool,
    ) -> AppResult<String> {
        let (root, parts) = to;
        match self {
            Side::Local => {
                let (owner, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                let id = blocking(move || {
                    let env = roots::owner(&owner);
                    uploads::begin(
                        &owner,
                        uploads::Begin {
                            env: &env,
                            root: env.root(&root)?,
                            parts: &parts,
                            size,
                            mtime,
                            overwrite,
                            owner: LOCAL,
                        },
                    )
                })
                .await?;
                uploads::watch(node, id.clone(), LOCAL.to_string());
                Ok(id)
            }
            Side::Peer(peer) => {
                let reply: Value = client::call(
                    node,
                    peer,
                    "begin",
                    &json!({ "root": root, "parts": parts, "size": size, "mtime": mtime, "overwrite": overwrite }),
                )
                .await?;
                Ok(reply["id"].as_str().unwrap_or_default().to_string())
            }
        }
    }

    async fn write(&self, node: &Arc<Node>, id: &str, offset: u64, data: Vec<u8>) -> AppResult<()> {
        match self {
            Side::Local => {
                let (node, id) = (Arc::clone(node), id.to_string());
                blocking(move || uploads::write(&node, &id, LOCAL, offset, &data).map(|_| ())).await
            }
            Side::Peer(peer) => client::write(node, peer, id, offset, data).await,
        }
    }

    async fn commit(&self, node: &Arc<Node>, id: &str) -> AppResult<()> {
        match self {
            Side::Local => {
                let (node, id) = (Arc::clone(node), id.to_string());
                blocking(move || uploads::commit(&node, &roots::owner(&node), &id, LOCAL)).await
            }
            Side::Peer(peer) => client::call::<Value>(node, peer, "commit", &json!({ "id": id }))
                .await
                .map(|_| ()),
        }
    }

    async fn abort(&self, node: &Arc<Node>, id: &str) {
        match self {
            Side::Local => uploads::abort(node, id, LOCAL),
            Side::Peer(peer) => {
                let _ = client::call::<Value>(node, peer, "abort", &json!({ "id": id })).await;
            }
        }
    }

    pub async fn trash(&self, node: &Arc<Node>, root: &str, parts: &[String]) -> AppResult<()> {
        match self {
            Side::Local => {
                let (node, root, parts) = (Arc::clone(node), root.to_string(), parts.to_vec());
                blocking(move || {
                    let env = roots::owner(&node);
                    host::remove_in(&env, env.root(&root)?, &parts)
                })
                .await
            }
            Side::Peer(peer) => client::call::<Value>(
                node,
                peer,
                "trash",
                &json!({ "root": root, "parts": parts }),
            )
            .await
            .map(|_| ()),
        }
    }
}

/// Что копировать и куда.
#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub from: Place,
    pub names: Vec<String>,
    pub to: Place,
    /// Что делать с занятыми именами: `skip`, `overwrite`, `rename`; иначе такие файлы не копируются.
    #[serde(default)]
    pub conflicts: String,
    /// Перенос: после удачного копирования исходное отправляется в корзину.
    #[serde(default, rename = "move")]
    pub remove: bool,
}

/// Файл или папка из выбранного; `rel` — путь от папки-источника.
struct Item {
    rel: Vec<String>,
    dir: bool,
    size: u64,
}

/// Выбранное со всем содержимым, в порядке «папка раньше своих файлов». Второе значение — сколько ссылок
/// пропущено (по ним можно ходить по кругу), с именами верхнего уровня, где они были.
async fn walk(
    node: &Arc<Node>,
    side: &Side,
    from: &Place,
    names: &[String],
    cancel: &AtomicBool,
) -> AppResult<(Vec<Item>, Vec<String>)> {
    let top = side.list(node, &from.root, &from.parts).await?;
    let mut items = Vec::new();
    let mut links = Vec::new();
    let mut stack = Vec::new();
    for name in names.iter().rev() {
        let entry = top
            .entries
            .iter()
            .find(|e| &e.name == name)
            .ok_or_else(paths::missing)?;
        stack.push((vec![name.clone()], entry.clone()));
    }
    while let Some((rel, entry)) = stack.pop() {
        if cancel.load(Ordering::SeqCst) {
            return Err(refused("explorer_cancelled"));
        }
        if items.len() >= MAX_ITEMS || rel.len() + from.parts.len() > paths::MAX_DEPTH {
            return Err(refused("explorer_too_many"));
        }
        if entry.dir && entry.link {
            links.push(rel[0].clone());
            continue;
        }
        items.push(Item {
            rel: rel.clone(),
            dir: entry.dir,
            size: entry.size,
        });
        if entry.dir {
            let mut parts = from.parts.clone();
            parts.extend(rel.iter().cloned());
            let listing = side.list(node, &from.root, &parts).await?;
            if listing.truncated {
                return Err(refused("explorer_too_many"));
            }
            for child in listing.entries.into_iter().rev() {
                // Имена от другого устройства проверяются, прежде чем стать путём у себя.
                if paths::addressable(&child.name) {
                    let mut next = rel.clone();
                    next.push(child.name.clone());
                    stack.push((next, child));
                }
            }
        }
    }
    Ok((items, links))
}

/// Что уже лежит в папках приёмника: имя без учёта регистра → это папка.
struct Destination<'a> {
    node: &'a Arc<Node>,
    side: &'a Side,
    place: &'a Place,
    /// Копирование, ради которого смотрят: в нём обрыв связи пережидается.
    job: Option<&'a Job>,
    folders: HashMap<Vec<String>, HashMap<String, bool>>,
}

impl Destination<'_> {
    fn path(&self, rel: &[String]) -> Vec<String> {
        let mut parts = self.place.parts.clone();
        parts.extend(rel.iter().cloned());
        parts
    }

    async fn folder(&mut self, rel: &[String]) -> AppResult<&mut HashMap<String, bool>> {
        if !self.folders.contains_key(rel) {
            let path = self.path(rel);
            let look = || self.side.list(self.node, &self.place.root, &path);
            let looked = match self.job {
                Some(job) => steady(job, look).await,
                None => look().await,
            };
            let listing = match looked {
                Ok(listing) => listing.entries,
                // Папки ещё нет — значит, пустая. Сама папка назначения обязана быть.
                Err(e) if e.code == Some("explorer_not_found") && !rel.is_empty() => Vec::new(),
                Err(e) => return Err(e),
            };
            let names = listing
                .into_iter()
                .map(|e| (e.name.to_lowercase(), e.dir))
                .collect();
            self.folders.insert(rel.to_vec(), names);
        }
        Ok(self.folders.get_mut(rel).expect("just inserted"))
    }

    /// Занято ли имя `rel`: `Some(true)` — папкой.
    async fn taken(&mut self, rel: &[String]) -> AppResult<Option<bool>> {
        let (name, parent) = rel.split_last().ok_or_else(paths::bad_name)?;
        Ok(self
            .folder(parent)
            .await?
            .get(&name.to_lowercase())
            .copied())
    }

    async fn add(&mut self, rel: &[String], dir: bool) -> AppResult<()> {
        let (name, parent) = rel.split_last().ok_or_else(paths::bad_name)?;
        self.folder(parent).await?.insert(name.to_lowercase(), dir);
        Ok(())
    }

    /// Свободное имя вида «файл (2).txt».
    async fn free_name(&mut self, rel: &[String], dir: bool) -> AppResult<Vec<String>> {
        let (name, parent) = rel.split_last().ok_or_else(paths::bad_name)?;
        let (stem, extension) = match name.rfind('.') {
            Some(at) if !dir && at > 0 => name.split_at(at),
            _ => (name.as_str(), ""),
        };
        let folder = self.folder(parent).await?;
        for n in 2..1000 {
            let candidate = format!("{stem} ({n}){extension}");
            if paths::addressable(&candidate) && !folder.contains_key(&candidate.to_lowercase()) {
                let mut out = parent.to_vec();
                out.push(candidate);
                return Ok(out);
            }
        }
        Err(refused("explorer_exists"))
    }
}

/// Перенос внутри одного устройства: два пути могут оказаться одним местом (соединение каталогов), и «заменить, а
/// исходное в корзину» отправило бы туда единственный файл. Замена при таком переносе не предлагается.
fn may_replace(request: &Request, from: &Side, to: &Side) -> bool {
    !(request.remove && from.same_device(to))
}

/// Проверки до начала: выбранное, доступ приёмника и что не копируют папку в саму себя.
fn check(request: &Request, from: &Side, to: &Side) -> AppResult<()> {
    if request.names.is_empty() || request.names.len() > MAX_ITEMS {
        return Err(AppError::bad_request("nothing is selected"));
    }
    paths::check_parts(&request.names)?;
    paths::check_parts(&request.from.parts)?;
    paths::check_parts(&request.to.parts)?;
    if request.conflicts == "overwrite" && !may_replace(request, from, to) {
        return Err(AppError::bad_request(
            "moving cannot replace files on the same device",
        ));
    }
    if from.same_device(to) && request.from.root == request.to.root {
        let lower =
            |parts: &[String]| -> Vec<String> { parts.iter().map(|p| p.to_lowercase()).collect() };
        let (source, target) = (lower(&request.from.parts), lower(&request.to.parts));
        if request.remove && source == target {
            return Err(refused("explorer_same_place"));
        }
        let into_itself = target.starts_with(&source)
            && target.len() > source.len()
            && request
                .names
                .iter()
                .any(|n| n.to_lowercase() == target[source.len()]);
        if into_itself {
            return Err(refused("explorer_into_itself"));
        }
    }
    Ok(())
}

/// Что получится, ещё ничего не меняя.
#[derive(Debug, Serialize)]
pub struct Plan {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// Занятые имена (путь от папки-источника).
    pub conflicts: Vec<String>,
    pub conflicts_total: u64,
    /// Свободно в приёмнике.
    pub free: Option<u64>,
    /// Пропущенные ссылки на папки.
    pub links: u64,
    /// Приёмник разрешает замену.
    pub can_replace: bool,
    /// Самый медленный из двух путей: `local`, `home`, `direct`, `relay`, `unknown`.
    pub link: &'static str,
}

fn slowest(node: &Node, from: &Side, to: &Side) -> &'static str {
    let links = [from.link(node), to.link(node)];
    ["relay", "unknown", "direct", "home"]
        .into_iter()
        .find(|l| links.contains(l))
        .unwrap_or("local")
}

pub async fn plan(node: &Arc<Node>, request: &Request) -> AppResult<Plan> {
    let from = Side::new(node, &request.from.device)?;
    let to = Side::new(node, &request.to.device)?;
    check(request, &from, &to)?;
    let can_replace = destination_root(node, &to, &request.to.root).await?.replace
        && may_replace(request, &from, &to);
    let cancel = AtomicBool::new(false);
    let (items, links) = walk(node, &from, &request.from, &request.names, &cancel).await?;
    let free = to
        .list(node, &request.to.root, &request.to.parts)
        .await?
        .free;
    let mut destination = Destination {
        node,
        side: &to,
        place: &request.to,
        job: None,
        folders: HashMap::new(),
    };
    let mut plan = Plan {
        files: 0,
        folders: 0,
        bytes: 0,
        conflicts: Vec::new(),
        conflicts_total: 0,
        free,
        links: links.len() as u64,
        can_replace,
        link: slowest(node, &from, &to),
    };
    // Папки источника, на месте которых в приёмнике файл: внутрь них смотреть нечего.
    let mut blocked: Vec<&[String]> = Vec::new();
    for item in &items {
        if item.dir {
            plan.folders += 1;
        } else {
            plan.files += 1;
            plan.bytes = plan.bytes.saturating_add(item.size);
        }
        if blocked.iter().any(|b| item.rel.starts_with(b)) {
            continue;
        }
        // Внутри ещё не существующей папки конфликтов нет; папка в папку — объединение, не конфликт.
        let taken = destination.taken(&item.rel).await?;
        if taken.is_some_and(|dir| !(dir && item.dir)) {
            plan.conflicts_total += 1;
            if plan.conflicts.len() < MAX_CONFLICTS {
                plan.conflicts.push(item.rel.join("/"));
            }
            if item.dir {
                blocked.push(&item.rel);
            }
        }
    }
    Ok(plan)
}

async fn destination_root(node: &Arc<Node>, to: &Side, root: &str) -> AppResult<host::RootInfo> {
    let info = to
        .roots(node)
        .await?
        .roots
        .into_iter()
        .find(|r| r.id == root)
        .ok_or_else(paths::denied)?;
    if !info.write {
        return Err(refused("explorer_read_only"));
    }
    Ok(info)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Problem {
    pub path: String,
    pub code: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub id: String,
    #[serde(rename = "move")]
    pub remove: bool,
    pub from: String,
    pub to: String,
    /// `running`, `done`, `failed` или `cancelled`.
    pub state: String,
    pub files_total: u64,
    pub files_done: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub current: String,
    /// Как идёт связь (см. [`Plan::link`]).
    pub link: String,
    /// Байт в секунду, сглажено.
    pub speed: u64,
    /// Связь через интернет пропала, ждём её.
    pub waiting: bool,
    pub skipped: u64,
    pub problems: Vec<Problem>,
    pub problems_total: u64,
    /// Из-за чего остановилось всё.
    pub error: Option<String>,
}

pub struct Job {
    progress: Mutex<Progress>,
    cancel: AtomicBool,
}

impl Job {
    fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().expect("job lock"));
    }

    fn problem(&self, rel: &[String], code: &str) {
        self.update(|p| {
            p.problems_total += 1;
            if p.problems.len() < MAX_ERRORS {
                p.problems.push(Problem {
                    path: rel.join("/"),
                    code: code.to_string(),
                });
            }
        });
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Заканчивается, когда копирование отменили.
    async fn stopped(&self) {
        while !self.cancelled() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

/// Одно обращение внутри копирования. Отмена действует сразу, а не после большого куска по медленной связи. Если
/// связь через интернет пропала, ждём её и повторяем: начатый файл продолжается с того же места.
async fn steady<T, F: Future<Output = AppResult<T>>>(
    job: &Job,
    work: impl Fn() -> F,
) -> AppResult<T> {
    let mut lost: Option<Instant> = None;
    loop {
        let result = tokio::select! {
            result = work() => result,
            () = job.stopped() => return Err(refused("explorer_cancelled")),
        };
        let gone = matches!(&result, Err(e) if e.code == Some("explorer_internet_unreachable"));
        if !gone || lost.is_some_and(|at| at.elapsed() >= RESUME_WITHIN) {
            job.update(|p| p.waiting = false);
            return result;
        }
        lost.get_or_insert_with(Instant::now);
        job.update(|p| p.waiting = true);
        tokio::select! {
            () = tokio::time::sleep(RESUME_EVERY) => {}
            () = job.stopped() => return Err(refused("explorer_cancelled")),
        }
    }
}

/// Размер следующего куска через интернет.
fn next_pace(pace: usize, took: Duration) -> usize {
    if took < Duration::from_millis(700) {
        (pace * 2).min(PACE_MAX)
    } else if took > Duration::from_secs(5) {
        (pace / 2).max(PACE_MIN)
    } else {
        pace
    }
}

#[derive(Default)]
pub struct Jobs {
    list: Mutex<Vec<Arc<Job>>>,
}

pub fn all(node: &Node) -> Vec<Progress> {
    node.explorer
        .jobs
        .list
        .lock()
        .expect("jobs lock")
        .iter()
        .map(|j| j.progress.lock().expect("job lock").clone())
        .collect()
}

pub fn cancel(node: &Node, id: &str) -> bool {
    let list = node.explorer.jobs.list.lock().expect("jobs lock");
    let job = list
        .iter()
        .find(|j| j.progress.lock().expect("job lock").id == id);
    if let Some(job) = job {
        job.cancel.store(true, Ordering::SeqCst);
    }
    job.is_some()
}

/// Ошибки, после которых продолжать незачем.
fn fatal(code: Option<&str>) -> bool {
    matches!(
        code,
        Some(
            "explorer_unreachable"
                | "explorer_internet_unreachable"
                | "explorer_internet_closed"
                | "explorer_internet_off"
                | "explorer_internet_off_there"
                | "explorer_internet_failed"
                | "explorer_password"
                | "explorer_no_password_there"
                | "explorer_refused"
                | "explorer_child"
                | "explorer_not_home"
                | "explorer_no_tls"
                | "explorer_no_space"
                | "explorer_old"
                | "explorer_cancelled"
        )
    )
}

fn code_of(error: &AppError) -> &str {
    error.code.unwrap_or("explorer_io")
}

/// Начать копирование; ход — в [`all`].
pub async fn start(node: &Arc<Node>, request: Request) -> AppResult<String> {
    let from = Side::new(node, &request.from.device)?;
    let to = Side::new(node, &request.to.device)?;
    check(&request, &from, &to)?;
    destination_root(node, &to, &request.to.root).await?;
    if request.remove {
        let source = from.roots(node).await?;
        if !source
            .roots
            .iter()
            .any(|r| r.id == request.from.root && r.trash)
        {
            return Err(refused("explorer_no_trash"));
        }
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let job = Arc::new(Job {
        progress: Mutex::new(Progress {
            id: id.clone(),
            remove: request.remove,
            from: request.from.device.clone(),
            to: request.to.device.clone(),
            state: "running".into(),
            ..Progress::default()
        }),
        cancel: AtomicBool::new(false),
    });
    {
        let mut list = node.explorer.jobs.list.lock().expect("jobs lock");
        let running = |j: &Arc<Job>| j.progress.lock().expect("job lock").state == "running";
        if list.iter().filter(|j| running(j)).count() >= MAX_RUNNING {
            return Err(refused("explorer_busy"));
        }
        while list.len() >= KEEP_FINISHED {
            let Some(at) = list.iter().position(|j| !running(j)) else {
                break;
            };
            list.remove(at);
        }
        list.push(Arc::clone(&job));
    }
    let node = Arc::clone(node);
    tokio::spawn(async move {
        let result = run(&node, &job, &request, &from, &to).await;
        job.update(|p| {
            p.current.clear();
            p.waiting = false;
            match result {
                Ok(()) if job.cancelled() => p.state = "cancelled".into(),
                Ok(()) => p.state = "done".into(),
                Err(e) if e.code == Some("explorer_cancelled") => p.state = "cancelled".into(),
                Err(e) => {
                    p.state = "failed".into();
                    p.error = Some(code_of(&e).to_string());
                }
            }
        });
    });
    Ok(id)
}

async fn run(
    node: &Arc<Node>,
    job: &Job,
    request: &Request,
    from: &Side,
    to: &Side,
) -> AppResult<()> {
    let (items, links) = walk(node, from, &request.from, &request.names, &job.cancel).await?;
    job.update(|p| {
        p.files_total = items.iter().filter(|i| !i.dir).count() as u64;
        p.bytes_total = items.iter().fold(0, |sum, i| sum.saturating_add(i.size));
    });
    let mut destination = Destination {
        node,
        side: to,
        place: &request.to,
        job: Some(job),
        folders: HashMap::new(),
    };
    // Имена верхнего уровня, из которых скопировано не всё: их перенос не удаляет.
    let mut incomplete: Vec<String> = Vec::new();
    for top in links {
        job.problem(std::slice::from_ref(&top), "explorer_link");
        incomplete.push(top);
    }
    // Как переименованы папки и какие пропущены целиком.
    let mut renamed: HashMap<Vec<String>, Vec<String>> = HashMap::new();
    let mut dropped: Vec<Vec<String>> = Vec::new();
    for item in &items {
        if job.cancelled() {
            return Err(refused("explorer_cancelled"));
        }
        if dropped.iter().any(|d| item.rel.starts_with(d)) {
            if !item.dir {
                job.update(|p| p.skipped += 1);
            }
            continue;
        }
        // Приёмное имя: имя папки-родителя могло измениться.
        let mut target = item.rel.clone();
        for len in (1..item.rel.len()).rev() {
            if let Some(new) = renamed.get(&item.rel[..len]) {
                target.splice(..len, new.iter().cloned());
                break;
            }
        }
        job.update(|p| p.current = item.rel.join("/"));
        let outcome = copy_item(
            node,
            job,
            request,
            (from, to),
            &mut destination,
            item,
            &mut target,
        )
        .await;
        match outcome {
            Ok(Copied::Done) => {
                if item.dir && target != item.rel {
                    renamed.insert(item.rel.clone(), target);
                }
            }
            Ok(Copied::Skipped) => {
                job.update(|p| p.skipped += 1);
                incomplete.push(item.rel[0].clone());
                if item.dir {
                    dropped.push(item.rel.clone());
                }
            }
            Err(e) if fatal(e.code) => return Err(e),
            Err(e) => {
                job.problem(&item.rel, code_of(&e));
                incomplete.push(item.rel[0].clone());
                if item.dir {
                    dropped.push(item.rel.clone());
                }
            }
        }
    }
    if request.remove {
        for name in &request.names {
            if job.cancelled() {
                return Err(refused("explorer_cancelled"));
            }
            if incomplete.contains(name) {
                continue;
            }
            let mut parts = request.from.parts.clone();
            parts.push(name.clone());
            job.update(|p| p.current = name.clone());
            if let Err(e) = from.trash(node, &request.from.root, &parts).await {
                if fatal(e.code) {
                    return Err(e);
                }
                job.problem(std::slice::from_ref(name), code_of(&e));
            }
        }
    }
    Ok(())
}

enum Copied {
    Done,
    Skipped,
}

async fn copy_item(
    node: &Arc<Node>,
    job: &Job,
    request: &Request,
    (from, to): (&Side, &Side),
    destination: &mut Destination<'_>,
    item: &Item,
    target: &mut Vec<String>,
) -> AppResult<Copied> {
    let mut overwrite = false;
    if let Some(taken_by_folder) = destination.taken(target).await? {
        let merge = item.dir && taken_by_folder;
        if !merge {
            match request.conflicts.as_str() {
                "skip" => return Ok(Copied::Skipped),
                "rename" => *target = destination.free_name(target, item.dir).await?,
                // Заменяется только файл файлом.
                "overwrite" if !item.dir && !taken_by_folder => overwrite = true,
                _ => return Err(refused("explorer_exists")),
            }
        }
    }
    if item.dir {
        let path = destination.path(target);
        steady(job, || to.mkdir(node, &request.to.root, &path)).await?;
        destination.add(target, true).await?;
        return Ok(Copied::Done);
    }

    let mut source = request.from.parts.clone();
    source.extend(item.rel.iter().cloned());
    // Размер и время берутся из первого куска: список мог устареть.
    let read = |offset: u64, limit: usize| {
        let source = &source;
        steady(job, move || {
            from.read(node, &request.from.root, source, offset, limit)
        })
    };
    let far = |link: &str| !matches!(link, "local" | "home");
    let mut link = slowest(node, from, to);
    let mut pace = if far(link) { PACE_START } else { super::CHUNK };
    let mut started = Instant::now();
    let first = read(0, pace).await?;
    let (size, mtime) = (first.size, first.mtime);
    let listed = item.size;
    let place = destination.path(target);
    let id = steady(job, || {
        to.begin(node, (&request.to.root, &place), size, mtime, overwrite)
    })
    .await?;
    let mut counted = 0u64;
    let sent = async {
        let mut chunk = first;
        let mut offset = 0u64;
        loop {
            if job.cancelled() {
                return Err(refused("explorer_cancelled"));
            }
            if chunk.size != size || chunk.mtime != mtime {
                return Err(refused("explorer_changed"));
            }
            let len = chunk.data.len() as u64;
            if len == 0 {
                if offset < size {
                    return Err(refused("explorer_changed"));
                }
                break;
            }
            let data = chunk.data;
            steady(job, || to.write(node, &id, offset, data.clone())).await?;
            offset += len;
            counted += len;
            let took = started.elapsed();
            link = slowest(node, from, to);
            pace = if far(link) {
                next_pace(pace.min(PACE_MAX), took)
            } else {
                super::CHUNK
            };
            started = Instant::now();
            let speed = (len as f64 / took.as_secs_f64().max(0.001)) as u64;
            job.update(|p| {
                p.bytes_done = p.bytes_done.saturating_add(len);
                p.link = link.to_string();
                p.speed = if p.speed == 0 {
                    speed
                } else {
                    (p.speed * 3 + speed) / 4
                };
            });
            if offset >= size {
                break;
            }
            chunk = read(offset, pace).await?;
        }
        steady(job, || to.commit(node, &id)).await
    }
    .await;
    match sent {
        Ok(()) => {
            destination.add(target, false).await?;
            job.update(|p| {
                p.files_done += 1;
                // Ход считается по тому, что пришло на самом деле.
                p.bytes_total = p.bytes_total.saturating_sub(listed).saturating_add(counted);
            });
            Ok(Copied::Done)
        }
        Err(e) => {
            // Не дошло — принимающий сам уберёт незаконченное.
            let _ = tokio::time::timeout(Duration::from_secs(5), to.abort(node, &id)).await;
            Err(e)
        }
    }
}
