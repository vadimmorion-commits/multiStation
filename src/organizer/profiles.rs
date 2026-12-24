//! Профили упорядочивания (`org_profiles`) и готовые заготовки.
//!
//! В столбцах таблицы лежат название, режим, источники (`roots`, JSON), шаблон и политика конфликтов; остальные поля
//! профиля (папка назначения, исключения, типы, политика дубликатов, проект, пределы, признак заготовки) — в `settings`.

use super::plan::{Excludes, Profile};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Mutex;

/// Ключ настройки «готовые профили уже созданы» (создаются один раз, потом пользователь может их удалить).
pub const SEEDED_KEY: &str = "organizer.builtin_profiles_seeded";

/// Профиль вместе со служебными полями.
#[derive(Debug, Clone)]
pub struct Stored {
    pub id: String,
    pub profile: Profile,
    pub builtin: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Stored {
    pub fn to_json(&self) -> Value {
        let mut v = serde_json::to_value(&self.profile).unwrap_or_else(|_| json!({}));
        if let Some(o) = v.as_object_mut() {
            o.insert("profile_id".into(), json!(self.id));
            o.insert("builtin".into(), json!(self.builtin));
            o.insert("created_at".into(), json!(self.created_at));
            o.insert("updated_at".into(), json!(self.updated_at));
        }
        v
    }
}

/// Готовые профили: (идентификатор, профиль). Папки источников и назначения пользователь задаёт сам.
pub fn presets() -> Vec<(&'static str, Profile)> {
    let base = |name: &str, principle: &str, template: &str, types: &[&str]| Profile {
        name: name.into(),
        principle: principle.into(),
        template: template.into(),
        types: types.iter().map(|t| t.to_string()).collect(),
        ..Profile::default()
    };
    vec![
        (
            "builtin-music-artist-album",
            base(
                "Музыка: исполнитель/альбом",
                "music_artist_album",
                "{исполнитель|Неизвестен}/{альбом|Без альбома}",
                &["music"],
            ),
        ),
        (
            "builtin-photo-year-month",
            base(
                "Фото: год/месяц",
                "photo_year_month",
                "{год}/{месяц}",
                &["photo"],
            ),
        ),
        (
            "builtin-photo-year-month-day",
            base(
                "Фото: год/месяц/день",
                "photo_year_month_day",
                "{год}/{месяц}/{день}",
                &["photo"],
            ),
        ),
        (
            "builtin-video-year",
            base("Видео: год", "video_year", "{год}", &["video"]),
        ),
        (
            "builtin-documents-by-type",
            base(
                "Документы: по типу",
                "documents_by_type",
                "{тип}/{расширение}",
                &["document"],
            ),
        ),
    ]
}

fn settings_json(p: &Profile, builtin: bool) -> String {
    json!({
        "principle": p.principle,
        "dest_root": p.dest_root,
        "exclude": p.exclude,
        "types": p.types,
        "duplicate_policy": p.duplicate_policy,
        "project": p.project,
        "max_depth": p.max_depth,
        "max_files": p.max_files,
        "builtin": builtin,
    })
    .to_string()
}

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Stored> {
    let id: String = r.get(0)?;
    let name: String = r.get(1)?;
    let mode: String = r.get(2)?;
    let roots: String = r.get(3)?;
    let template: String = r.get(4)?;
    let conflict_policy: String = r.get(5)?;
    let settings: String = r.get(6)?;
    let created_at: i64 = r.get(7)?;
    let updated_at: i64 = r.get(8)?;
    let s: Value = serde_json::from_str(&settings).unwrap_or(Value::Null);
    let d = Profile::default();
    let profile = Profile {
        name,
        principle: s["principle"].as_str().unwrap_or("").to_string(),
        template,
        sources: serde_json::from_str(&roots).unwrap_or_default(),
        dest_root: s["dest_root"].as_str().unwrap_or("").to_string(),
        exclude: serde_json::from_value::<Excludes>(s["exclude"].clone()).unwrap_or_default(),
        types: serde_json::from_value(s["types"].clone()).unwrap_or_default(),
        mode,
        conflict_policy,
        duplicate_policy: s["duplicate_policy"]
            .as_str()
            .unwrap_or(&d.duplicate_policy)
            .to_string(),
        project: s["project"].as_str().unwrap_or("").to_string(),
        max_depth: s["max_depth"]
            .as_u64()
            .map(|v| v as usize)
            .unwrap_or(d.max_depth),
        max_files: s["max_files"]
            .as_u64()
            .map(|v| v as usize)
            .unwrap_or(d.max_files),
    };
    Ok(Stored {
        id,
        profile,
        builtin: s["builtin"].as_bool().unwrap_or(false),
        created_at,
        updated_at,
    })
}

const COLS: &str =
    "profile_id, name, mode, roots, template, conflict_policy, settings, created_at, updated_at";

fn insert_row(
    conn: &Connection,
    id: &str,
    p: &Profile,
    builtin: bool,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO org_profiles (profile_id, name, mode, roots, template, conflict_policy, settings, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            id,
            p.name,
            p.mode,
            serde_json::to_string(&p.sources).unwrap_or_else(|_| "[]".into()),
            p.template,
            p.conflict_policy,
            settings_json(p, builtin),
            now
        ],
    )?;
    Ok(())
}

/// Создаёт готовые профили один раз (при первом обращении). Удалённые пользователем не возвращаются.
pub fn seed_builtin(db: &Mutex<Connection>, now: i64) {
    let conn = db.lock().expect("db lock");
    let seeded: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [SEEDED_KEY],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if seeded.is_some() {
        return;
    }
    for (id, p) in presets() {
        let _ = insert_row(&conn, id, &p, true, now);
    }
    let _ = conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, '1')",
        [SEEDED_KEY],
    );
}

pub fn list(db: &Mutex<Connection>) -> rusqlite::Result<Vec<Stored>> {
    let conn = db.lock().expect("db lock");
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM org_profiles ORDER BY created_at, rowid"
    ))?;
    let rows = st.query_map([], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(db: &Mutex<Connection>, id: &str) -> rusqlite::Result<Option<Stored>> {
    let conn = db.lock().expect("db lock");
    conn.query_row(
        &format!("SELECT {COLS} FROM org_profiles WHERE profile_id=?1"),
        [id],
        from_row,
    )
    .optional()
}

pub fn create(db: &Mutex<Connection>, p: &Profile, now: i64) -> rusqlite::Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let conn = db.lock().expect("db lock");
    insert_row(&conn, &id, p, false, now)?;
    Ok(id)
}

/// Обновляет профиль; признак заготовки сохраняется. `false`, если профиля нет.
pub fn update(
    db: &Mutex<Connection>,
    id: &str,
    p: &Profile,
    builtin: bool,
    now: i64,
) -> rusqlite::Result<bool> {
    let conn = db.lock().expect("db lock");
    let n = conn.execute(
        "UPDATE org_profiles SET name=?2, mode=?3, roots=?4, template=?5, conflict_policy=?6, settings=?7, updated_at=?8
         WHERE profile_id=?1",
        params![
            id,
            p.name,
            p.mode,
            serde_json::to_string(&p.sources).unwrap_or_else(|_| "[]".into()),
            p.template,
            p.conflict_policy,
            settings_json(p, builtin),
            now
        ],
    )?;
    Ok(n > 0)
}

pub fn delete(db: &Mutex<Connection>, id: &str) -> rusqlite::Result<bool> {
    let conn = db.lock().expect("db lock");
    Ok(conn.execute("DELETE FROM org_profiles WHERE profile_id=?1", [id])? > 0)
}
