//! Приём файла кусками: пишется временный `*.dpp-part` рядом с местом назначения, готовый переименовывается.
//! Незаконченное удаляется при отмене, ошибке, простое и при следующем запуске.

use super::fsops::{io_error, refused};
use super::paths::{self, PART_SUFFIX};
use super::roots::{Env, Root};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Без новых кусков дольше — отправитель пропал.
const IDLE: Duration = Duration::from_secs(600);
const MAX_PER_OWNER: usize = 8;
const MAX_TOTAL: usize = 32;
const KEEP_DONE: usize = 64;
/// Столько места на диске оставляется свободным.
const RESERVE: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Uploads {
    open: Mutex<HashMap<String, Arc<Upload>>>,
    /// Последние законченные (номер и отправитель): просьбу закончить могут повторить после обрыва связи.
    done: Mutex<VecDeque<(String, String)>>,
    journal: Mutex<()>,
}

pub struct Upload {
    owner: String,
    pub root: String,
    pub parts: Vec<String>,
    part: PathBuf,
    size: u64,
    overwrite: bool,
    mtime: i64,
    state: Mutex<State>,
}

struct State {
    /// `None` — закончено или отменено.
    file: Option<File>,
    written: u64,
    /// Место и длина последнего записанного куска.
    last: Option<(u64, u64)>,
    touched: Instant,
}

/// Что принять: место под корнем, размер и время изменения исходного файла.
pub struct Begin<'a> {
    pub env: &'a Env,
    pub root: &'a Root,
    pub parts: &'a [String],
    pub size: u64,
    pub mtime: i64,
    /// Заменить существующий файл (только по явному согласию и там, где замена разрешена).
    pub overwrite: bool,
    /// Кто присылает: номер устройства или `local`.
    pub owner: &'a str,
}

fn journal_path(node: &Node) -> PathBuf {
    node.data_dir.join("explorer-parts.json")
}

fn read_journal(path: &Path) -> Vec<PathBuf> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn journal(node: &Node, change: impl FnOnce(&mut Vec<PathBuf>)) {
    let _lock = node.explorer.uploads.journal.lock().expect("journal lock");
    let file = journal_path(node);
    let mut list = read_journal(&file);
    change(&mut list);
    if list.is_empty() {
        let _ = std::fs::remove_file(file);
    } else if let Ok(bytes) = serde_json::to_vec(&list) {
        let _ = std::fs::write(file, bytes);
    }
}

fn remove_part(node: &Node, part: &Path) {
    // Если удалить не вышло, запись остаётся: попробуем при следующем запуске.
    if std::fs::remove_file(part).is_ok() || !part.exists() {
        journal(node, |list| list.retain(|p| p != part));
    }
}

/// При запуске: всё, что осталось в журнале от прошлого раза.
pub fn remove_leftovers(node: &Node) {
    let parts = read_journal(&journal_path(node));
    for part in parts {
        // Удаляются только свои временные файлы, что бы ни оказалось в журнале.
        if part
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(PART_SUFFIX))
        {
            remove_part(node, &part);
        } else {
            journal(node, |list| list.retain(|p| p != &part));
        }
    }
}

fn unknown() -> AppError {
    refused("explorer_upload")
}

pub fn begin(node: &Node, request: Begin) -> AppResult<String> {
    let Begin {
        env,
        root,
        parts,
        size,
        mtime,
        overwrite,
        owner,
    } = request;
    if !root.write {
        return Err(refused("explorer_read_only"));
    }
    sweep(node);
    let target = paths::resolve_new(&env.policy, &root.path, parts)?;
    if let Ok(meta) = std::fs::metadata(&target) {
        if meta.is_dir() {
            return Err(refused("explorer_is_folder"));
        }
        if !overwrite || !root.replace {
            return Err(refused("explorer_exists"));
        }
    }
    let (Some(parent), Some(name)) = (target.parent(), parts.last()) else {
        return Err(paths::bad_name());
    };
    crate::organizer::io::check_free_space(parent, size, RESERVE)
        .map_err(|_| refused("explorer_no_space"))?;

    let id = uuid::Uuid::new_v4().simple().to_string();
    // Имя временного файла тоже должно помещаться в предел имени.
    let short: String = name.chars().take(60).collect();
    let part = parent.join(format!("{short}.{id}{PART_SUFFIX}"));
    let mut open = node.explorer.uploads.open.lock().expect("uploads lock");
    if open.len() >= MAX_TOTAL
        || open.values().filter(|u| u.owner == owner).count() >= MAX_PER_OWNER
    {
        return Err(refused("explorer_busy"));
    }
    journal(node, |list| list.push(part.clone()));
    let file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
    {
        Ok(file) => file,
        Err(e) => {
            journal(node, |list| list.retain(|p| p != &part));
            return Err(io_error(e));
        }
    };
    if let Err(e) = paths::opened_inside(&env.policy, &root.path, &file) {
        drop(file);
        remove_part(node, &part);
        return Err(e);
    }
    open.insert(
        id.clone(),
        Arc::new(Upload {
            owner: owner.to_string(),
            root: root.id.clone(),
            parts: parts.to_vec(),
            part,
            size,
            overwrite: overwrite && root.replace,
            mtime,
            state: Mutex::new(State {
                file: Some(file),
                written: 0,
                last: None,
                touched: Instant::now(),
            }),
        }),
    );
    Ok(id)
}

/// Начатый приём этого отправителя.
pub fn get(node: &Node, id: &str, owner: &str) -> AppResult<Arc<Upload>> {
    node.explorer
        .uploads
        .open
        .lock()
        .expect("uploads lock")
        .get(id)
        .filter(|u| u.owner == owner)
        .cloned()
        .ok_or_else(unknown)
}

/// Этот приём уже закончен удачно.
pub fn committed(node: &Node, id: &str, owner: &str) -> bool {
    let done = node.explorer.uploads.done.lock().expect("uploads lock");
    done.iter().any(|(i, o)| i == id && o == owner)
}

/// Следующий кусок: строго по порядку и не больше объявленного размера. Уже записанный последний кусок, присланный
/// ещё раз (ответ на него потерялся при обрыве связи), — не ошибка.
pub fn write(node: &Node, id: &str, owner: &str, offset: u64, data: &[u8]) -> AppResult<u64> {
    let upload = get(node, id, owner)?;
    let result = {
        let mut state = upload.state.lock().expect("upload lock");
        let written = state.written;
        if state.file.is_some()
            && !data.is_empty()
            && state.last == Some((offset, data.len() as u64))
        {
            state.touched = Instant::now();
            return Ok(written);
        }
        let fits = offset == written && written.saturating_add(data.len() as u64) <= upload.size;
        match state.file.as_mut() {
            None => return Err(unknown()),
            Some(_) if !fits => Err(refused("explorer_upload")),
            Some(file) => file.write_all(data).map_err(io_error).map(|()| {
                state.last = Some((offset, data.len() as u64));
                state.written += data.len() as u64;
                state.touched = Instant::now();
                state.written
            }),
        }
    };
    if result.is_err() {
        abort(node, id, owner);
    }
    result
}

fn take(node: &Node, id: &str) {
    node.explorer
        .uploads
        .open
        .lock()
        .expect("uploads lock")
        .remove(id);
}

fn finish(env: &Env, upload: &Upload, file: File) -> AppResult<()> {
    let root = env.root(&upload.root)?;
    // Разрешение добавлять могли забрать, пока шла передача.
    if !root.write {
        return Err(refused("explorer_read_only"));
    }
    file.sync_all().map_err(io_error)?;
    if upload.mtime > 0 {
        let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(upload.mtime as u64));
    }
    drop(file);
    // Заново: пока передавали, папку могли подменить ссылкой.
    let target = paths::resolve_new(&env.policy, &root.path, &upload.parts)?;
    if target.parent() != upload.part.parent() {
        return Err(paths::denied());
    }
    if target.is_dir() {
        return Err(refused("explorer_is_folder"));
    }
    if upload.overwrite && root.replace {
        std::fs::rename(&upload.part, &target).map_err(io_error)
    } else {
        crate::organizer::io::rename_noreplace(&upload.part, &target).map_err(io_error)
    }
}

/// Всё получено — переименовать в настоящее имя. При ошибке временный файл удаляется.
pub fn commit(node: &Node, env: &Env, id: &str, owner: &str) -> AppResult<()> {
    let upload = get(node, id, owner)?;
    let (file, written) = {
        let mut state = upload.state.lock().expect("upload lock");
        (state.file.take(), state.written)
    };
    let Some(file) = file else {
        return Err(unknown());
    };
    take(node, id);
    let result = if written != upload.size {
        drop(file);
        Err(refused("explorer_upload"))
    } else {
        finish(env, &upload, file)
    };
    match &result {
        Ok(()) => {
            journal(node, |list| list.retain(|p| p != &upload.part));
            let mut done = node.explorer.uploads.done.lock().expect("uploads lock");
            if done.len() >= KEEP_DONE {
                done.pop_front();
            }
            done.push_back((id.to_string(), owner.to_string()));
        }
        Err(_) => remove_part(node, &upload.part),
    }
    result
}

/// Отмена; чужой или уже законченный приём не трогается.
pub fn abort(node: &Node, id: &str, owner: &str) {
    let Ok(upload) = get(node, id, owner) else {
        return;
    };
    take(node, id);
    drop(upload.state.lock().expect("upload lock").file.take());
    remove_part(node, &upload.part);
}

/// Убрать брошенные.
pub fn sweep(node: &Node) {
    let stale: Vec<(String, String)> = node
        .explorer
        .uploads
        .open
        .lock()
        .expect("uploads lock")
        .iter()
        .filter(|(_, u)| u.state.lock().expect("upload lock").touched.elapsed() >= IDLE)
        .map(|(id, u)| (id.clone(), u.owner.clone()))
        .collect();
    for (id, owner) in stale {
        abort(node, &id, &owner);
    }
}

/// Пока приём открыт, раз в минуту проверять, не брошен ли он.
pub fn watch(node: &Arc<Node>, id: String, owner: String) {
    let node = Arc::clone(node);
    tokio::spawn(async move {
        while get(&node, &id, &owner).is_ok() {
            tokio::time::sleep(Duration::from_secs(60)).await;
            sweep(&node);
        }
    });
}
