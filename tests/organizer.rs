//! Тесты фундамента организатора: безопасный ввод-вывод, карантин, проверка путей, серверное избранное.
//! Всё во временных папках (`tempfile`), которые удаляются сами.

use dpp::organizer::io::{
    self, copy_verified, copy_verified_with, ensure_dir, hash_file, long_path_str, move_verified,
    part_path, quarantine_purge_expired, quarantine_put, quarantine_restore, sanitize_segment,
    strip_long_path_str, unique_name, CopyOptions, CopyStage, IoError, MoveMethod, MoveOptions,
    PathGuard, QuarantineCtx,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

fn db() -> Mutex<Connection> {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(dpp::db::SCHEMA).unwrap();
    dpp::organizer::migrate(&conn).unwrap();
    Mutex::new(conn)
}

/// Содержимое, у которого разные блоки различаются (чтобы порча одного байта меняла хэш).
fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 31 + i / 7) % 251) as u8).collect()
}

fn write_file(p: &Path, data: &[u8]) {
    ensure_dir(p.parent().unwrap()).unwrap();
    fs::write(io::long_path(p), data).unwrap();
}

fn set_mtime(p: &Path, t: SystemTime) {
    let f = fs::OpenOptions::new()
        .write(true)
        .open(io::long_path(p))
        .unwrap();
    f.set_modified(t).unwrap();
}

fn mtime_secs(p: &Path) -> i64 {
    io::unix_secs(fs::metadata(io::long_path(p)).unwrap().modified().unwrap())
}

fn ctx<'a>(db: &'a Mutex<Connection>, batch: &'a str, now: i64) -> QuarantineCtx<'a> {
    QuarantineCtx {
        db,
        batch_id: batch,
        op_id: None,
        now,
        retention_days: 30,
        reason: "",
    }
}

fn past() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000)
}

// ---------- длинные пути ----------

#[test]
fn long_path_prefix_both_ways() {
    assert_eq!(long_path_str(r"C:\Music\a.mp3"), r"\\?\C:\Music\a.mp3");
    assert_eq!(long_path_str("C:/Music/./a.mp3"), r"\\?\C:\Music\a.mp3");
    assert_eq!(long_path_str(r"C:\"), r"\\?\C:\");
    assert_eq!(
        long_path_str(r"\\nas\share\Фото"),
        r"\\?\UNC\nas\share\Фото"
    );
    assert_eq!(long_path_str(r"\\?\C:\x"), r"\\?\C:\x");
    assert_eq!(long_path_str(r"relative\x"), r"relative\x");
    assert_eq!(
        strip_long_path_str(r"\\?\C:\Music\a.mp3"),
        r"C:\Music\a.mp3"
    );
    assert_eq!(
        strip_long_path_str(r"\\?\UNC\nas\share\Фото"),
        r"\\nas\share\Фото"
    );
    assert_eq!(strip_long_path_str(r"C:\x"), r"C:\x");
    for p in [r"C:\a\b c\д.flac", r"\\srv\s\x"] {
        assert_eq!(strip_long_path_str(&long_path_str(p)), p);
    }
}

// ---------- копирование ----------

#[test]
fn copy_verified_copies_hashes_keeps_mtime_and_never_overwrites() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src.bin");
    let data = payload(3 * 1024 * 1024 + 12345);
    write_file(&src, &data);
    set_mtime(&src, past());
    let dst = t.path().join("out").join("dst.bin");
    ensure_dir(dst.parent().unwrap()).unwrap();

    let out = copy_verified(&src, &dst).unwrap();
    assert_eq!(out.size, data.len() as u64);
    assert_eq!(out.sha_src, out.sha_dst);
    assert_eq!(out.sha_src, hash_file(&src).unwrap().0);
    assert_eq!(fs::read(&dst).unwrap(), data);
    assert_eq!(mtime_secs(&dst), 1_600_000_000, "mtime is preserved");
    assert_eq!(out.mtime, 1_600_000_000);
    assert!(!part_path(&dst).exists(), "no leftover part file");
    assert!(src.exists(), "source is untouched");

    // Повторное копирование в существующий приёмник — отказ, содержимое не меняется.
    let other = t.path().join("other.bin");
    write_file(&other, b"other content");
    match copy_verified(&other, &dst) {
        Err(IoError::Exists(p)) => assert_eq!(p, dst),
        r => panic!("expected Exists, got {r:?}"),
    }
    assert_eq!(fs::read(&dst).unwrap(), data);
    assert!(!part_path(&dst).exists());

    // Пустой файл тоже копируется и проверяется.
    let empty = t.path().join("empty.txt");
    write_file(&empty, b"");
    let out = copy_verified(&empty, &t.path().join("empty-copy.txt")).unwrap();
    assert_eq!(out.size, 0);
}

#[test]
fn hash_mismatch_removes_the_part_file() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("song.flac");
    let data = payload(2 * 1024 * 1024 + 7);
    write_file(&src, &data);
    let dst = t.path().join("copy.flac");
    // Хук подменяет данные в приёмнике после записи (как если бы диск или другая программа их испортили).
    let hook = |stage: CopyStage<'_>| {
        if let CopyStage::BeforeVerify { part, .. } = stage {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .open(io::long_path(part))
                .unwrap();
            use std::io::{Seek, SeekFrom, Write};
            f.seek(SeekFrom::Start(1_500_000)).unwrap();
            f.write_all(b"SUBSTITUTED").unwrap();
            f.sync_all().unwrap();
        }
    };
    let r = copy_verified_with(&src, &dst, &CopyOptions { hook: Some(&hook) });
    match r {
        Err(IoError::HashMismatch {
            expected, actual, ..
        }) => assert_ne!(expected, actual),
        other => panic!("expected HashMismatch, got {other:?}"),
    }
    assert!(!dst.exists(), "target is not created");
    assert!(!part_path(&dst).exists(), "part file is removed");
    assert_eq!(fs::read(&src).unwrap(), data, "source is intact");
}

#[cfg(windows)]
#[test]
fn source_is_write_locked_during_copy_and_busy_file_is_reported() {
    use std::cell::Cell;
    use std::os::windows::fs::OpenOptionsExt;
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("movie.mkv");
    let data = payload(3 * 1024 * 1024);
    write_file(&src, &data);
    let dst = t.path().join("movie-copy.mkv");

    // Пока идёт копирование, источник нельзя изменить: попытка записи получает ERROR_SHARING_VIOLATION.
    let blocked = Cell::new(false);
    let hook = |stage: CopyStage<'_>| {
        if let CopyStage::ChunkWritten { source, copied, .. } = stage {
            if copied == 1024 * 1024 {
                let e = fs::OpenOptions::new()
                    .write(true)
                    .open(io::long_path(source))
                    .unwrap_err();
                blocked.set(io::is_busy(&e));
            }
        }
    };
    let out = copy_verified_with(&src, &dst, &CopyOptions { hook: Some(&hook) }).unwrap();
    assert!(blocked.get(), "writers are blocked while copying");
    assert_eq!(out.sha_src, out.sha_dst);

    // Файл, открытый другой программой без общего доступа, — отдельная ошибка Busy, без мусора.
    let locked = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&src)
        .unwrap();
    let dst2 = t.path().join("movie-copy-2.mkv");
    match copy_verified(&src, &dst2) {
        Err(IoError::Busy(p)) => assert_eq!(p, src),
        other => panic!("expected Busy, got {other:?}"),
    }
    assert!(!dst2.exists() && !part_path(&dst2).exists());
    drop(locked);
    copy_verified(&src, &dst2).unwrap();
}

#[cfg(not(windows))]
#[test]
fn source_changed_during_copy_is_detected() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("movie.mkv");
    write_file(&src, &payload(3 * 1024 * 1024));
    let dst = t.path().join("movie-copy.mkv");
    let hook = |stage: CopyStage<'_>| {
        if let CopyStage::ChunkWritten { source, copied, .. } = stage {
            if copied == 1024 * 1024 {
                use std::io::Write;
                let mut f = fs::OpenOptions::new().append(true).open(source).unwrap();
                f.write_all(b"tail").unwrap();
            }
        }
    };
    assert!(matches!(
        copy_verified_with(&src, &dst, &CopyOptions { hook: Some(&hook) }),
        Err(IoError::SourceChanged(_))
    ));
    assert!(!dst.exists() && !part_path(&dst).exists());
}

// ---------- перенос и карантин ----------

#[test]
fn move_between_volumes_keeps_original_in_quarantine() {
    let t = tempfile::tempdir().unwrap();
    let root_a = t.path().join("A");
    let root_b = t.path().join("B");
    let src = root_a.join("Альбом").join("01 трек.mp3");
    let data = payload(1024 * 1024 + 3);
    write_file(&src, &data);
    set_mtime(&src, past());
    ensure_dir(&root_b).unwrap();
    let dst = root_b.join("01 трек.mp3");
    let db = db();
    let now = 1_700_000_000;

    let out = move_verified(
        &src,
        &dst,
        &root_a,
        &ctx(&db, "batch-1", now),
        &MoveOptions {
            force_copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(out.method, MoveMethod::CopyAndQuarantine);
    assert_eq!(fs::read(&dst).unwrap(), data);
    assert_eq!(mtime_secs(&dst), 1_600_000_000);
    assert!(!src.exists(), "original left its place");
    let q = out.quarantine.unwrap();
    let canon_a = io::strip_long_path(&fs::canonicalize(&root_a).unwrap());
    assert_eq!(
        q.quarantine_path,
        canon_a
            .join(".dpp-quarantine")
            .join("batch-1")
            .join("Альбом")
            .join("01 трек.mp3")
    );
    assert_eq!(
        fs::read(&q.quarantine_path).unwrap(),
        data,
        "original is kept byte for byte"
    );
    assert_eq!(q.expires_at, now + 30 * 86_400);
    let (state, sha): (String, String) = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, sha256 FROM org_quarantine WHERE quarantine_id=?1",
            [q.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "held");
    assert_eq!(sha, out.copy.unwrap().sha_src);
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attrs = fs::metadata(canon_a.join(".dpp-quarantine"))
            .unwrap()
            .file_attributes();
        assert!(attrs & 0x2 != 0, "quarantine folder is hidden");
    }

    // Тот же том без принуждения — обычное переименование.
    let src2 = root_a.join("two.mp3");
    write_file(&src2, b"two");
    let dst2 = root_b.join("two.mp3");
    let out2 = move_verified(
        &src2,
        &dst2,
        &root_a,
        &ctx(&db, "batch-1", now),
        &MoveOptions::default(),
    )
    .unwrap();
    assert_eq!(out2.method, MoveMethod::Rename);
    assert!(out2.quarantine.is_none() && !src2.exists() && dst2.exists());

    // Занятое имя приёмника: отказ, ничего не тронуто.
    let src3 = root_a.join("three.mp3");
    write_file(&src3, b"three");
    assert!(matches!(
        move_verified(
            &src3,
            &dst2,
            &root_a,
            &ctx(&db, "batch-1", now),
            &MoveOptions::default()
        ),
        Err(IoError::Exists(_))
    ));
    assert!(matches!(
        move_verified(
            &src3,
            &dst2,
            &root_a,
            &ctx(&db, "batch-1", now),
            &MoveOptions {
                force_copy: true,
                ..Default::default()
            }
        ),
        Err(IoError::Exists(_))
    ));
    assert_eq!(fs::read(&src3).unwrap(), b"three");
    assert_eq!(fs::read(&dst2).unwrap(), b"two");
}

#[test]
fn quarantine_put_restore_and_purge_by_time() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Media");
    let f1 = root.join("Фото").join("1.jpg");
    let f2 = root.join("Фото").join("2.jpg");
    write_file(&f1, b"one");
    write_file(&f2, b"two");
    let db = db();
    let now = 1_000_000;

    let e1 = quarantine_put(&ctx(&db, "b1", now), &root, &f1, None).unwrap();
    let e2 = quarantine_put(&ctx(&db, "b1", now), &root, &f2, None).unwrap();
    assert!(!f1.exists() && !f2.exists());
    assert_eq!(e1.expires_at, now + 30 * 86_400);

    // Повторный файл с тем же путём в том же пакете получает « (2)».
    write_file(&f1, b"one again");
    let e3 = quarantine_put(&ctx(&db, "b1", now), &root, &f1, None).unwrap();
    assert_eq!(
        e3.quarantine_path.file_name().unwrap().to_string_lossy(),
        "1 (2).jpg"
    );

    // Файлы из карантина и служебная папка в карантин не кладутся, пакет с недопустимым именем тоже.
    assert!(quarantine_put(&ctx(&db, "b1", now), &root, &e1.quarantine_path, None).is_err());
    write_file(&root.join("x.jpg"), b"x");
    assert!(quarantine_put(&ctx(&db, "../evil", now), &root, &root.join("x.jpg"), None).is_err());
    assert!(root.join("x.jpg").exists());

    // Восстановление: место свободно — файл возвращается туда же.
    let back = quarantine_restore(&db, e2.id, now + 10).unwrap();
    assert_eq!(back, e2.original_path);
    assert_eq!(fs::read(&back).unwrap(), b"two");
    assert!(
        quarantine_restore(&db, e2.id, now + 11).is_err(),
        "restored entry cannot be restored twice"
    );

    // Место занято новым файлом — он не затирается, восстановленный получает « (2)».
    write_file(&f1, b"newest");
    let back1 = quarantine_restore(&db, e1.id, now + 12).unwrap();
    assert_eq!(back1.file_name().unwrap().to_string_lossy(), "1 (2).jpg");
    assert_eq!(fs::read(&f1).unwrap(), b"newest");
    assert_eq!(fs::read(&back1).unwrap(), b"one");

    // До срока ничего не удаляется, по сроку — удаляется, пустые папки карантина убираются.
    let early = quarantine_purge_expired(&db, e3.expires_at - 1).unwrap();
    assert_eq!(early.purged, 0);
    assert!(e3.quarantine_path.exists());
    let done = quarantine_purge_expired(&db, e3.expires_at).unwrap();
    assert_eq!(done.purged, 1);
    assert_eq!(done.bytes, "one again".len() as u64);
    assert!(done.failed.is_empty());
    assert!(!e3.quarantine_path.exists());
    let canon_root = io::strip_long_path(&fs::canonicalize(&root).unwrap());
    assert!(
        !canon_root.join(".dpp-quarantine").exists(),
        "empty quarantine folder is removed"
    );
    let states: Vec<String> = {
        let conn = db.lock().unwrap();
        let mut st = conn
            .prepare("SELECT state FROM org_quarantine ORDER BY quarantine_id")
            .unwrap();
        let v = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        v
    };
    assert_eq!(states, vec!["restored", "restored", "purged"]);
}

#[test]
fn quarantine_retention_setting() {
    let db = db();
    let conn = db.lock().unwrap();
    assert_eq!(dpp::organizer::quarantine_days(&conn), 30);
    conn.execute(
        "INSERT INTO settings(key, value) VALUES('organizer.quarantine_days', '7')",
        [],
    )
    .unwrap();
    assert_eq!(dpp::organizer::quarantine_days(&conn), 7);
    conn.execute(
        "UPDATE settings SET value='0' WHERE key='organizer.quarantine_days'",
        [],
    )
    .unwrap();
    assert_eq!(dpp::organizer::quarantine_days(&conn), 1);
    conn.execute(
        "UPDATE settings SET value='abc' WHERE key='organizer.quarantine_days'",
        [],
    )
    .unwrap();
    assert_eq!(dpp::organizer::quarantine_days(&conn), 30);
}

// ---------- длинные пути, кириллица и эмодзи ----------

#[test]
fn long_paths_over_300_chars_work() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    ensure_dir(&root).unwrap();
    let mut deep = root.clone();
    for i in 0..6 {
        deep.push(format!(
            "очень-длинное-имя-папки-для-проверки-пути-{i:02}-{}",
            "x".repeat(10)
        ));
    }
    let dst = deep.join("файл с длинным именем 🎵.flac");
    assert!(
        dst.as_os_str().len() > 300,
        "path is {} chars",
        dst.as_os_str().len()
    );
    let guard = PathGuard::new(std::slice::from_ref(&root), None).unwrap();
    let checked = guard.check_target(&dst).unwrap();
    let created = ensure_dir(checked.parent().unwrap()).unwrap();
    assert_eq!(created.len(), 6);

    let src = root.join("short.flac");
    write_file(&src, &payload(200_000));
    let out = copy_verified(&src, &checked).unwrap();
    assert_eq!(out.sha_src, hash_file(&checked).unwrap().0);
    assert_eq!(guard.check_source(&checked).unwrap(), checked);

    // Перенос внутри длинного пути и обратно в карантин.
    let moved = checked.with_file_name("переименован.flac");
    let db = db();
    let r = move_verified(
        &checked,
        &moved,
        &root,
        &ctx(&db, "long", 1),
        &MoveOptions::default(),
    )
    .unwrap();
    assert_eq!(r.method, MoveMethod::Rename);
    let q = quarantine_put(&ctx(&db, "long", 1), &root, &moved, None).unwrap();
    assert!(io::exists(&q.quarantine_path));
    assert!(q.quarantine_path.as_os_str().len() > 300);
    let back = quarantine_restore(&db, q.id, 2).unwrap();
    assert!(io::exists(&back));
}

#[test]
fn cyrillic_and_emoji_names() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("Привет мир 🎵.mp3");
    write_file(&src, "песня".as_bytes());
    let dir = t.path().join("Папка 📁 Ёжик");
    ensure_dir(&dir).unwrap();
    let name = sanitize_segment("Кино — Группа крови 🎸.mp3");
    assert_eq!(name, "Кино — Группа крови 🎸.mp3");
    let dst = dir.join(&name);
    copy_verified(&src, &dst).unwrap();
    assert_eq!(fs::read_to_string(&dst).unwrap(), "песня");
    let again = unique_name(&dir, &name).unwrap();
    assert_eq!(
        again.file_name().unwrap().to_string_lossy(),
        "Кино — Группа крови 🎸 (2).mp3"
    );
}

// ---------- проверка путей ----------

#[test]
fn path_guard_rejects_escapes_system_and_service_paths() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Music");
    let outside = t.path().join("Private");
    let data_dir = root.join("dpp-data");
    write_file(&root.join("a.mp3"), b"a");
    write_file(&outside.join("secret.txt"), b"s");
    write_file(&data_dir.join("platform.db"), b"db");
    let guard = PathGuard::new(std::slice::from_ref(&root), Some(&data_dir)).unwrap();
    let canon_root = guard.roots()[0].clone();

    assert_eq!(
        guard.check_source(&root.join("a.mp3")).unwrap(),
        canon_root.join("a.mp3")
    );
    assert_eq!(
        guard.root_of(&canon_root.join("x").join("y")),
        Some(canon_root.as_path())
    );
    // `..` отклоняется даже если по факту остаётся внутри.
    for bad in [
        root.join("..").join("Private").join("secret.txt"),
        root.join("sub").join("..").join("a.mp3"),
    ] {
        assert!(
            matches!(guard.check_source(&bad), Err(IoError::NotAllowed { .. })),
            "{bad:?}"
        );
        assert!(
            matches!(guard.check_target(&bad), Err(IoError::NotAllowed { .. })),
            "{bad:?}"
        );
    }
    assert!(matches!(
        guard.check_source(&outside.join("secret.txt")),
        Err(IoError::NotAllowed { .. })
    ));
    assert!(matches!(
        guard.check_target(&outside.join("new.txt")),
        Err(IoError::NotAllowed { .. })
    ));
    assert!(matches!(
        guard.check_target(Path::new("relative/x.mp3")),
        Err(IoError::NotAllowed { .. })
    ));
    assert!(
        matches!(guard.check_target(&root), Err(IoError::NotAllowed { .. })),
        "root itself is not a file target"
    );
    // Каталог данных узла внутри корня закрыт.
    assert!(matches!(
        guard.check_source(&data_dir.join("platform.db")),
        Err(IoError::NotAllowed { .. })
    ));
    // Служебные папки и альтернативные потоки NTFS.
    assert!(guard
        .check_target(&root.join(".dpp-quarantine").join("x"))
        .is_err());
    assert!(guard
        .check_target(&root.join("$RECYCLE.BIN").join("x"))
        .is_err());
    assert!(guard.check_target(&root.join("a.mp3:hidden")).is_err());
    #[cfg(windows)]
    assert!(guard
        .check_target(Path::new(r"\\.\PhysicalDrive0"))
        .is_err());
    // Источник обязан быть файлом.
    assert!(guard.check_source(&root.join("dpp-data")).is_err());

    // Корень диска, системная папка, несуществующая папка и файл корнями быть не могут.
    #[cfg(windows)]
    {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        assert!(PathGuard::new(&[PathBuf::from(format!(r"{drive}\"))], None).is_err());
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(PathGuard::new(&[PathBuf::from(&win)], None).is_err());
        assert!(PathGuard::new(&[PathBuf::from(&win).join("System32")], None).is_err());
        if let Ok(pf) = std::env::var("ProgramFiles") {
            assert!(PathGuard::new(&[PathBuf::from(pf)], None).is_err());
        }
    }
    #[cfg(not(windows))]
    {
        assert!(PathGuard::new(&[PathBuf::from("/")], None).is_err());
        assert!(PathGuard::new(&[PathBuf::from("/usr")], None).is_err());
    }
    assert!(PathGuard::new(&[root.join("missing")], None).is_err());
    assert!(PathGuard::new(&[root.join("a.mp3")], None).is_err());
    assert!(PathGuard::new(&[], None).is_err());
    assert!(PathGuard::new(std::slice::from_ref(&data_dir), Some(&data_dir)).is_err());
}

/// Ссылка или junction внутри корня, ведущие наружу, отклоняются после каноникализации.
#[test]
fn links_leading_outside_the_root_are_rejected() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Music");
    let outside = t.path().join("Private");
    write_file(&root.join("a.mp3"), b"a");
    write_file(&outside.join("secret.txt"), b"s");
    let guard = PathGuard::new(std::slice::from_ref(&root), None).unwrap();
    let mut checked = 0;

    #[cfg(windows)]
    {
        // Junction создаётся без прав администратора.
        let link = root.join("junction-out");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            assert!(matches!(
                guard.check_source(&link.join("secret.txt")),
                Err(IoError::NotAllowed { .. })
            ));
            assert!(matches!(
                guard.check_target(&link.join("new.txt")),
                Err(IoError::NotAllowed { .. })
            ));
            fs::remove_dir(&link).unwrap();
            checked += 1;
        } else {
            eprintln!("junction test skipped: mklink /J failed");
        }
        // Символьная ссылка требует режима разработчика или прав администратора.
        match std::os::windows::fs::symlink_dir(&outside, root.join("symlink-out")) {
            Ok(()) => {
                assert!(matches!(
                    guard.check_source(&root.join("symlink-out").join("secret.txt")),
                    Err(IoError::NotAllowed { .. })
                ));
                let _ = fs::remove_dir(root.join("symlink-out"));
                checked += 1;
            }
            Err(e) => eprintln!("symlink test skipped (no privilege): {e}"),
        }
        match std::os::windows::fs::symlink_file(
            outside.join("secret.txt"),
            root.join("file-link.txt"),
        ) {
            Ok(()) => {
                assert!(matches!(
                    guard.check_source(&root.join("file-link.txt")),
                    Err(IoError::NotAllowed { .. })
                ));
                let _ = fs::remove_file(root.join("file-link.txt"));
            }
            Err(e) => eprintln!("file symlink test skipped (no privilege): {e}"),
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, root.join("symlink-out")).unwrap();
        assert!(matches!(
            guard.check_source(&root.join("symlink-out").join("secret.txt")),
            Err(IoError::NotAllowed { .. })
        ));
        checked += 1;
    }
    eprintln!("link escape checks run: {checked}");
}

// ---------- имена ----------

#[test]
fn sanitize_windows_names() {
    const { assert!(!io::NFC_NORMALIZED) };
    assert_eq!(sanitize_segment("CON"), "_CON");
    assert_eq!(sanitize_segment("con.txt"), "_con.txt");
    assert_eq!(sanitize_segment("Nul"), "_Nul");
    assert_eq!(sanitize_segment("LPT9.mp3"), "_LPT9.mp3");
    assert_eq!(sanitize_segment("COM1 .tar.gz"), "_COM1 .tar.gz");
    assert_eq!(sanitize_segment("COM10"), "COM10");
    assert_eq!(sanitize_segment("Console"), "Console");
    assert_eq!(
        sanitize_segment(r#"a<b>c:d"e/f\g|h?i*j"#),
        "a_b_c_d_e_f_g_h_i_j"
    );
    assert_eq!(sanitize_segment("name. . "), "name");
    assert_eq!(sanitize_segment("  lead"), "lead");
    assert_eq!(sanitize_segment("tab\tnew\nline\u{1}"), "tab_new_line_");
    assert_eq!(sanitize_segment(""), "_");
    assert_eq!(sanitize_segment("..."), "_");
    assert_eq!(sanitize_segment("."), "_");
    assert_eq!(sanitize_segment(".hidden"), ".hidden");
    let long = format!("{}.flac", "я".repeat(300));
    let s = sanitize_segment(&long);
    assert_eq!(s.chars().count(), io::MAX_SEGMENT_CHARS);
    assert!(s.ends_with(".flac"));
    let emoji = "🎵".repeat(200);
    assert_eq!(
        sanitize_segment(&emoji).chars().count(),
        io::MAX_SEGMENT_CHARS
    );
    let long_ext = format!("{}.{}", "a".repeat(100), "b".repeat(40));
    assert_eq!(
        sanitize_segment(&long_ext).chars().count(),
        io::MAX_SEGMENT_CHARS
    );
}

#[test]
fn unique_names_get_numbered_suffix() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    assert_eq!(unique_name(dir, "a.mp3").unwrap(), dir.join("a.mp3"));
    write_file(&dir.join("a.mp3"), b"1");
    write_file(&dir.join("a (2).mp3"), b"2");
    assert_eq!(unique_name(dir, "a.mp3").unwrap(), dir.join("a (3).mp3"));
    ensure_dir(&dir.join("Folder")).unwrap();
    assert_eq!(unique_name(dir, "Folder").unwrap(), dir.join("Folder (2)"));
    write_file(&dir.join("x.tar.gz"), b"x");
    assert_eq!(
        unique_name(dir, "x.tar.gz").unwrap(),
        dir.join("x.tar (2).gz")
    );
}

// ---------- место ----------

#[test]
fn free_space_check() {
    let t = tempfile::tempdir().unwrap();
    let avail = io::check_free_space(&t.path().join("not").join("yet"), 1, 0).unwrap();
    assert!(avail > 0);
    match io::check_free_space(t.path(), u64::MAX / 4, io::DEFAULT_SPACE_RESERVE) {
        Err(IoError::NoSpace {
            needed, available, ..
        }) => assert!(needed > available),
        other => panic!("expected NoSpace, got {other:?}"),
    }
}

// ---------- схема ----------

#[test]
fn schema_creates_organizer_tables_idempotently() {
    let t = tempfile::tempdir().unwrap();
    let cfg = || dpp::db::NodeConfig {
        data_dir: t.path().to_path_buf(),
        node_name: "org".into(),
        local_port: 0,
        peer_port: 0,
        advertise_url: None,
    };
    let node = dpp::db::Node::open(cfg()).unwrap();
    drop(node);
    let node = dpp::db::Node::open(cfg()).unwrap();
    let conn = node.db.lock().unwrap();
    let tables: Vec<String> = {
        let mut st = conn.prepare("SELECT name FROM sqlite_master WHERE type='table' AND (name LIKE 'org_%' OR name='media_favorites') ORDER BY name").unwrap();
        let v = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        v
    };
    assert_eq!(
        tables,
        vec![
            "media_favorites",
            "org_batches",
            "org_dirs_created",
            "org_ops",
            "org_profiles",
            "org_quarantine"
        ]
    );
}

// ---------- избранное через API ----------

struct Api {
    base: String,
    client: reqwest::Client,
    _node: Arc<dpp::db::Node>,
    _dir: tempfile::TempDir,
    handle: tokio::task::JoinHandle<()>,
}

impl Api {
    async fn start() -> Api {
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let node = dpp::db::Node::open(dpp::db::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "fav".into(),
            local_port: port,
            peer_port: 0,
            advertise_url: None,
        })
        .unwrap();
        let router = dpp::api::local_router(Arc::clone(&node));
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-dpp-token", node.local_token.parse().unwrap());
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        Api {
            base: format!("http://127.0.0.1:{port}"),
            client,
            _node: node,
            _dir: dir,
            handle,
        }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = self
            .client
            .request(method, format!("{}{}", self.base, path));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.unwrap();
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn favorites_roundtrip(api: &Api) {
    use reqwest::Method;
    let (c, v) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": ["m-1", "m-2", "m-1", "src-9"]})),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["ids"], json!(["m-1", "m-2", "src-9"]));
    assert_eq!(v["count"], 3);
    let (c, v) = api
        .call(Method::POST, "/api/media/favorites/m-3", None)
        .await;
    assert_eq!((c, v["favorite"].clone()), (200, json!(true)));
    let (c, _) = api
        .call(Method::POST, "/api/media/favorites/m-3", None)
        .await;
    assert_eq!(c, 200, "adding twice is fine");
    let (c, v) = api
        .call(Method::DELETE, "/api/media/favorites/m-2", None)
        .await;
    assert_eq!((c, v["favorite"].clone()), (200, json!(false)));
    let (c, _) = api
        .call(Method::DELETE, "/api/media/favorites/never-was", None)
        .await;
    assert_eq!(c, 200);
    let (_, v) = api.call(Method::GET, "/api/media/favorites", None).await;
    assert_eq!(v["ids"], json!(["m-1", "src-9", "m-3"]));
    // Полная замена убирает лишнее и оставляет нужное.
    let (_, v) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": ["m-3", "m-4"]})),
        )
        .await;
    assert_eq!(v["ids"], json!(["m-3", "m-4"]));
    let (_, v) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": []})),
        )
        .await;
    assert_eq!(v["count"], 0);
    // Неверные данные.
    let (c, _) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": "m-1"})),
        )
        .await;
    assert_eq!(c, 400);
    let (c, _) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": [1, 2]})),
        )
        .await;
    assert_eq!(c, 400);
    let (c, _) = api
        .call(
            Method::PUT,
            "/api/media/favorites",
            Some(json!({"ids": ["  "]})),
        )
        .await;
    assert_eq!(c, 400);
}

#[tokio::test]
async fn favorites_api_full_replace_add_remove_and_child_rights() {
    use reqwest::Method;
    let api = Api::start().await;
    let (c, v) = api.call(Method::GET, "/api/media/favorites", None).await;
    assert_eq!(c, 200);
    assert_eq!(v["ids"], json!([]));
    favorites_roundtrip(&api).await;

    // Без токена локального API — отказ, как у остальных данных.
    let anon = reqwest::Client::new();
    let r = anon
        .get(format!("{}/api/media/favorites", api.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let r = anon
        .put(format!("{}/api/media/favorites", api.base))
        .json(&json!({"ids": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);

    // Детское устройство ведёт своё избранное, как позиции воспроизведения (отдельной проверки роли нет).
    let (c, _) = api
        .call(
            Method::POST,
            "/api/parent/password",
            Some(json!({"password": "parent-pass"})),
        )
        .await;
    assert_eq!(c, 200);
    let (c, v) = api
        .call(
            Method::PUT,
            "/api/roles/policy",
            Some(json!({"role": "child"})),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(dpp::location::current_role(&api._node), "child");
    favorites_roundtrip(&api).await;
    let (c, _) = api
        .call(
            Method::POST,
            "/api/media/m-1/position",
            Some(json!({"position": 5.0})),
        )
        .await;
    assert_eq!(c, 200, "positions have the same rights");
}

// =====================================================================================================================
// Шаги 3–5: шаблоны, метаданные, построение плана и API предпросмотра. Предпросмотр ничего не меняет на диске.
// =====================================================================================================================

use dpp::organizer::exif::testdata::{jpeg_with_exif, mp4, tiff};
use dpp::organizer::plan::{self, PlanCtx, Profile};
use std::sync::atomic::AtomicBool;

fn utc_noon(y: i32, m: u32, d: u32) -> SystemTime {
    let secs = chrono::NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs as u64)
}

fn id3_frame(id: &str, text: &str) -> Vec<u8> {
    let mut body = vec![3u8]; // UTF-8
    body.extend_from_slice(text.as_bytes());
    let mut f = id.as_bytes().to_vec();
    let n = body.len();
    f.extend_from_slice(&[
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
    ]);
    f.extend_from_slice(&[0, 0]);
    f.extend(body);
    f
}

/// MP3 с тегами ID3v2.4 и небольшим «звуком».
fn mp3(artist: &str, album: &str, title: &str, track: u32, year: u32) -> Vec<u8> {
    let mut frames = Vec::new();
    frames.extend(id3_frame("TPE1", artist));
    frames.extend(id3_frame("TALB", album));
    frames.extend(id3_frame("TIT2", title));
    frames.extend(id3_frame("TRCK", &track.to_string()));
    frames.extend(id3_frame("TYER", &year.to_string()));
    let n = frames.len();
    let mut out = b"ID3\x04\x00\x00".to_vec();
    out.extend_from_slice(&[
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
    ]);
    out.extend(frames);
    out.extend(vec![0u8; 2048]);
    out
}

/// JPEG без EXIF; `tag` делает содержимое уникальным.
fn plain_jpeg(tag: &str) -> Vec<u8> {
    let mut j = vec![0xFF, 0xD8];
    let com = tag.as_bytes();
    j.extend_from_slice(&[0xFF, 0xFE]);
    j.extend_from_slice(&((com.len() + 2) as u16).to_be_bytes());
    j.extend_from_slice(com);
    j.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0xFF, 0xD9]);
    j
}

fn exif_jpeg(date: &str) -> Vec<u8> {
    jpeg_with_exif(&tiff(true, date, (55, 45, 3000), "N", (37, 37, 1500), "E"))
}

fn mac_secs(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs()
        + dpp::organizer::dates::MAC_EPOCH_OFFSET as u64
}

/// Снимок дерева: путь, размер, время изменения и SHA-256 каждого файла плюс список папок.
fn snapshot(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let mut items: Vec<_> = fs::read_dir(io::long_path(dir))
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let p = io::strip_long_path(&e.path());
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if e.file_type().unwrap().is_dir() {
                out.push(format!("D {rel}"));
                walk(&p, root, out);
            } else {
                let (h, len) = hash_file(&p).unwrap();
                out.push(format!("F {rel} {len} {} {h}", mtime_secs(&p)));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

struct Tree {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    src: PathBuf,
    dest: PathBuf,
}

impl Tree {
    fn new() -> Tree {
        let tmp = tempfile::tempdir().unwrap();
        let root = io::strip_long_path(&fs::canonicalize(tmp.path()).unwrap());
        let src = root.join("src");
        let dest = root.join("dest");
        ensure_dir(&src).unwrap();
        ensure_dir(&dest).unwrap();
        Tree {
            _tmp: tmp,
            root,
            src,
            dest,
        }
    }

    fn put(&self, rel: &str, data: &[u8], mtime: SystemTime) -> PathBuf {
        let p = self.src.join(rel);
        write_file(&p, data);
        set_mtime(&p, mtime);
        p
    }

    fn profile(&self, template: &str) -> Value {
        json!({
            "name": "тест",
            "template": template,
            "sources": [self.src.to_string_lossy()],
            "dest_root": self.dest.to_string_lossy(),
        })
    }

    /// Относительный путь «после» (от папки назначения, через `/`).
    fn rel_dst(&self, op: &Value) -> String {
        let d = op["dst"].as_str().unwrap();
        Path::new(d)
            .strip_prefix(&self.dest)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| d.to_string())
    }
}

/// Предпросмотр с проверкой, что дерево до и после одинаково. Возвращает сводку и все операции.
async fn preview(api: &Api, tree: &Tree, profile: Value) -> (Value, Vec<Value>) {
    let before = snapshot(&tree.root);
    let (c, v) = api
        .call(
            reqwest::Method::POST,
            "/api/organizer/preview",
            Some(profile),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    let after = snapshot(&tree.root);
    assert_eq!(before, after, "предпросмотр не должен менять файлы");
    let id = v["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(api, &id, "all").await;
    assert_eq!(ops.len() as u64, v["summary"]["total"].as_u64().unwrap());
    (v["summary"].clone(), ops)
}

async fn all_ops(api: &Api, batch: &str, filter: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut page = 1;
    loop {
        let (c, v) = api
            .call(
                reqwest::Method::GET,
                &format!("/api/organizer/batches/{batch}/ops?page={page}&filter={filter}"),
                None,
            )
            .await;
        assert_eq!(c, 200, "{v}");
        out.extend(v["ops"].as_array().unwrap().iter().cloned());
        if page >= v["pages"].as_i64().unwrap() {
            break;
        }
        page += 1;
    }
    out
}

fn op_of<'a>(ops: &'a [Value], file: &str) -> &'a Value {
    ops.iter()
        .find(|o| {
            o["src"]
                .as_str()
                .unwrap()
                .replace('\\', "/")
                .ends_with(file)
        })
        .unwrap_or_else(|| panic!("нет операции для {file}: {ops:#?}"))
}

fn warn_codes(op: &Value) -> Vec<String> {
    op["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap().to_string())
        .collect()
}

fn media_tree() -> Tree {
    let t = Tree::new();
    t.put(
        "photos/p1.jpg",
        &exif_jpeg("2024:03:15 10:15:00"),
        utc_noon(2000, 1, 1),
    );
    t.put(
        "photos/p1_copy.jpg",
        &exif_jpeg("2024:03:15 10:15:00"),
        utc_noon(2000, 1, 2),
    );
    t.put(
        "photos/IMG_20230102_101500.jpg",
        &plain_jpeg("name-date"),
        utc_noon(2019, 5, 5),
    );
    t.put(
        "photos/nodate.jpg",
        &plain_jpeg("no-date"),
        utc_noon(2021, 6, 1),
    );
    t.put(
        "video/v1.mp4",
        &mp4(mac_secs(utc_noon(2022, 8, 9)), false),
        utc_noon(2010, 1, 1),
    );
    t.put(
        "video/VID-20190704-WA0001.mp4",
        &mp4(0, false),
        utc_noon(2010, 1, 1),
    );
    t.put(
        "music/a.mp3",
        &mp3(
            "Queen",
            "A Night at the Opera",
            "Bohemian Rhapsody",
            11,
            1975,
        ),
        utc_noon(2015, 1, 1),
    );
    t.put(
        "music/b.mp3",
        &mp3("AC/DC", "Back in Black", "Hells Bells", 1, 1980),
        utc_noon(2015, 1, 2),
    );
    t.put(
        "music/ru.mp3",
        &mp3("Земфира", "Прости меня моя любовь", "Мы разбились", 3, 2000),
        utc_noon(2015, 1, 3),
    );
    t.put("music/untagged.mp3", &vec![0u8; 3000], utc_noon(2015, 1, 4));
    t.put("docs/report.pdf", b"%PDF-1.4 report", utc_noon(2018, 2, 3));
    t.put("docs/notes.txt", b"notes", utc_noon(2018, 2, 3));
    t.put("misc/archive.zip", b"PK\x03\x04", utc_noon(2018, 2, 3));
    t
}

#[tokio::test]
async fn preview_photos_by_year_month_uses_exif_then_name_then_mtime() {
    let api = Api::start().await;
    let t = media_tree();
    let mut p = t.profile("{год}/{месяц}");
    p["types"] = json!(["photo"]);
    let (s, ops) = preview(&api, &t, p).await;
    assert_eq!(s["total"], 4);
    assert_eq!(s["copy"], 3);
    assert_eq!(s["move"], 0);
    assert_eq!(s["skip"], 1);
    assert_eq!(s["duplicates"], 1);

    let p1 = op_of(&ops, "photos/p1.jpg");
    assert_eq!(p1["kind"], "copy");
    assert_eq!(t.rel_dst(p1), "2024/03/p1.jpg");
    assert_eq!(p1["date_source"], "exif");
    assert_eq!(p1["date"], "2024-03-15");
    assert_eq!(p1["state"], "pending");
    assert!(warn_codes(p1).is_empty());

    let dup = op_of(&ops, "photos/p1_copy.jpg");
    assert_eq!(dup["kind"], "skip");
    assert_eq!(dup["reason"], "duplicate");
    assert!(dup["dup_of"].as_str().unwrap().ends_with("p1.jpg"));
    assert_eq!(dup["reason_text"], "Дубликат другого файла");

    let named = op_of(&ops, "IMG_20230102_101500.jpg");
    assert_eq!(t.rel_dst(named), "2023/01/IMG_20230102_101500.jpg");
    assert_eq!(named["date_source"], "name");

    let nodate = op_of(&ops, "nodate.jpg");
    assert_eq!(t.rel_dst(nodate), "2021/06/nodate.jpg");
    assert_eq!(nodate["date_source"], "mtime");
    assert_eq!(warn_codes(nodate), vec!["date_mtime"]);
    assert_eq!(s["warnings"], 1);
    // Остальные типы в источнике в план не попали.
    assert!(s["excluded"].as_u64().unwrap() >= 5);
    assert_eq!(
        s["bytes"].as_u64().unwrap(),
        ops.iter()
            .filter(|o| o["kind"] == "copy")
            .map(|o| o["size"].as_u64().unwrap())
            .sum::<u64>()
    );
}

#[tokio::test]
async fn preview_music_video_and_documents() {
    let api = Api::start().await;
    let t = media_tree();

    // Музыка: исполнитель/альбом с запасными значениями.
    let mut p = t.profile("{исполнитель|Неизвестен}/{альбом|Без альбома}");
    p["types"] = json!(["music"]);
    let (s, ops) = preview(&api, &t, p).await;
    assert_eq!(s["total"], 4);
    assert_eq!(
        t.rel_dst(op_of(&ops, "music/a.mp3")),
        "Queen/A Night at the Opera/a.mp3"
    );
    assert_eq!(
        t.rel_dst(op_of(&ops, "music/b.mp3")),
        "AC_DC/Back in Black/b.mp3"
    );
    assert_eq!(
        t.rel_dst(op_of(&ops, "music/ru.mp3")),
        "Земфира/Прости меня моя любовь/ru.mp3"
    );
    assert_eq!(
        t.rel_dst(op_of(&ops, "music/untagged.mp3")),
        "Неизвестен/Без альбома/untagged.mp3"
    );

    // Без запасных значений у файла без тегов предупреждение «нет тегов», файл идёт в корень.
    let mut p = t.profile("{исполнитель}/{альбом}");
    p["types"] = json!(["music"]);
    let (_, ops) = preview(&api, &t, p).await;
    let u = op_of(&ops, "music/untagged.mp3");
    assert_eq!(t.rel_dst(u), "untagged.mp3");
    assert_eq!(warn_codes(u), vec!["no_tags"]);
    assert!(warn_codes(op_of(&ops, "music/a.mp3")).is_empty());

    // Имя файла из шаблона: «трек - название».
    let mut p = t.profile("{исполнитель}/{трек} - {имя}");
    p["types"] = json!(["music"]);
    let (_, ops) = preview(&api, &t, p).await;
    assert_eq!(t.rel_dst(op_of(&ops, "music/a.mp3")), "Queen/11 - a.mp3");

    // Год из тегов аудио, месяц отсутствует и схлопывается.
    let mut p = t.profile("{год}/{месяц}");
    p["types"] = json!(["music"]);
    let (_, ops) = preview(&api, &t, p).await;
    let a = op_of(&ops, "music/a.mp3");
    assert_eq!(t.rel_dst(a), "1975/a.mp3");
    assert_eq!(a["date_source"], "tags");
    assert_eq!(
        t.rel_dst(op_of(&ops, "music/untagged.mp3")),
        "2015/01/untagged.mp3"
    );

    // Видео по году: mvhd, затем имя, затем mtime.
    let mut p = t.profile("{год}");
    p["types"] = json!(["video"]);
    let (_, ops) = preview(&api, &t, p).await;
    let v1 = op_of(&ops, "video/v1.mp4");
    assert_eq!(
        (t.rel_dst(v1).as_str(), v1["date_source"].as_str().unwrap()),
        ("2022/v1.mp4", "exif")
    );
    let wa = op_of(&ops, "VID-20190704-WA0001.mp4");
    assert_eq!(
        (t.rel_dst(wa).as_str(), wa["date_source"].as_str().unwrap()),
        ("2019/VID-20190704-WA0001.mp4", "name")
    );

    // Документы по типу и расширению.
    let mut p = t.profile("{тип}/{расширение}");
    p["types"] = json!(["document"]);
    let (_, ops) = preview(&api, &t, p).await;
    assert_eq!(
        t.rel_dst(op_of(&ops, "docs/report.pdf")),
        "Документы/pdf/report.pdf"
    );
    assert_eq!(
        t.rel_dst(op_of(&ops, "docs/notes.txt")),
        "Документы/txt/notes.txt"
    );

    // Тип «other» берёт и неизвестные расширения.
    let mut p = t.profile("{тип}");
    p["types"] = json!(["other"]);
    let (s, ops) = preview(&api, &t, p).await;
    assert_eq!(s["total"], 1);
    assert_eq!(t.rel_dst(op_of(&ops, "archive.zip")), "Другое/archive.zip");
}

#[tokio::test]
async fn conflicts_inside_plan_follow_policy() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a/x.jpg", &plain_jpeg("older"), utc_noon(2020, 1, 1));
    t.put("b/x.jpg", &plain_jpeg("newer"), utc_noon(2021, 1, 1));
    t.put("c/x.jpg", &plain_jpeg("newest!"), utc_noon(2022, 1, 1));
    let base = |policy: &str| {
        let mut p = t.profile("{тип}");
        p["conflict_policy"] = json!(policy);
        p
    };

    let (s, ops) = preview(&api, &t, base("rename")).await;
    assert_eq!(s["copy"], 3);
    assert_eq!(s["conflicts"], 2);
    assert_eq!(t.rel_dst(op_of(&ops, "a/x.jpg")), "Фото/x.jpg");
    assert_eq!(op_of(&ops, "a/x.jpg")["conflict"], "");
    assert_eq!(t.rel_dst(op_of(&ops, "b/x.jpg")), "Фото/x (2).jpg");
    assert_eq!(t.rel_dst(op_of(&ops, "c/x.jpg")), "Фото/x (3).jpg");
    assert_eq!(op_of(&ops, "b/x.jpg")["conflict"], "same_target");
    assert_eq!(
        op_of(&ops, "b/x.jpg")["conflict_text"],
        "Несколько файлов получают одно и то же имя"
    );

    let (s, ops) = preview(&api, &t, base("keep_both")).await;
    assert_eq!(
        (s["copy"].as_u64(), s["conflicts"].as_u64()),
        (Some(3), Some(2))
    );
    assert_eq!(t.rel_dst(op_of(&ops, "c/x.jpg")), "Фото/x (3).jpg");

    let (s, ops) = preview(&api, &t, base("skip")).await;
    assert_eq!((s["copy"].as_u64(), s["skip"].as_u64()), (Some(1), Some(2)));
    assert_eq!(op_of(&ops, "a/x.jpg")["kind"], "copy");
    assert_eq!(op_of(&ops, "b/x.jpg")["kind"], "skip");
    assert_eq!(op_of(&ops, "b/x.jpg")["reason"], "conflict_policy");

    let (s, ops) = preview(&api, &t, base("keep_newer")).await;
    assert_eq!((s["copy"].as_u64(), s["skip"].as_u64()), (Some(1), Some(2)));
    assert_eq!(op_of(&ops, "c/x.jpg")["kind"], "copy");
    assert_eq!(t.rel_dst(op_of(&ops, "c/x.jpg")), "Фото/x.jpg");
    assert_eq!(op_of(&ops, "a/x.jpg")["kind"], "skip");

    // Фильтр «конфликты» показывает только такие операции.
    let (c, v) = api
        .call(
            reqwest::Method::POST,
            "/api/organizer/preview",
            Some(base("rename")),
        )
        .await;
    assert_eq!(c, 200);
    let id = v["batch_id"].as_str().unwrap();
    let only = all_ops(&api, id, "conflicts").await;
    assert_eq!(only.len(), 2);
    assert!(only.iter().all(|o| o["conflict"] == "same_target"));
}

#[tokio::test]
async fn conflicts_with_existing_files_follow_policy() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("source"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    let write_existing = |data: &[u8], mtime: SystemTime| {
        write_file(&existing, data);
        set_mtime(&existing, mtime);
    };
    let run = |policy: &'static str| {
        let mut p = t.profile("{тип}");
        p["conflict_policy"] = json!(policy);
        p
    };

    // На диске другой файл, старее источника.
    write_existing(&plain_jpeg("other"), utc_noon(2000, 1, 1));
    let (s, ops) = preview(&api, &t, run("rename")).await;
    assert_eq!(t.rel_dst(&ops[0]), "Фото/x (2).jpg");
    assert_eq!(
        (ops[0]["conflict"].as_str(), s["conflicts"].as_u64()),
        (Some("exists"), Some(1))
    );
    let (_, ops) = preview(&api, &t, run("keep_both")).await;
    assert_eq!(t.rel_dst(&ops[0]), "Фото/x (2).jpg");
    let (_, ops) = preview(&api, &t, run("skip")).await;
    assert_eq!(
        (ops[0]["kind"].as_str(), ops[0]["conflict"].as_str()),
        (Some("skip"), Some("exists"))
    );
    assert_eq!(ops[0]["reason"], "conflict_policy");
    let (_, ops) = preview(&api, &t, run("keep_newer")).await;
    assert_eq!(
        (ops[0]["kind"].as_str(), ops[0]["conflict"].as_str()),
        (Some("copy"), Some("replace"))
    );
    assert_eq!(t.rel_dst(&ops[0]), "Фото/x.jpg");

    // На диске более новый файл.
    write_existing(&plain_jpeg("other"), utc_noon(2030, 1, 1));
    let (_, ops) = preview(&api, &t, run("keep_newer")).await;
    assert_eq!(
        (ops[0]["kind"].as_str(), ops[0]["conflict"].as_str()),
        (Some("skip"), Some("exists_newer"))
    );

    // На диске тот же файл: не конфликт, а «уже есть» (кроме keep_both).
    write_existing(&plain_jpeg("source"), utc_noon(2000, 1, 1));
    let (s, ops) = preview(&api, &t, run("rename")).await;
    assert_eq!(
        (
            ops[0]["kind"].as_str(),
            ops[0]["reason"].as_str(),
            ops[0]["conflict"].as_str()
        ),
        (Some("skip"), Some("identical_exists"), Some(""))
    );
    assert_eq!(s["conflicts"], 0);
    let (_, ops) = preview(&api, &t, run("keep_both")).await;
    assert_eq!(
        (ops[0]["kind"].as_str(), t.rel_dst(&ops[0]).as_str()),
        (Some("copy"), "Фото/x (2).jpg")
    );
}

#[tokio::test]
async fn files_already_in_place_are_skipped() {
    let api = Api::start().await;
    let t = Tree::new();
    // Источник и назначение совпадают: файл уже лежит по шаблону.
    t.put(
        "2024/03/p.jpg",
        &exif_jpeg("2024:03:15 10:15:00"),
        utc_noon(2024, 3, 15),
    );
    t.put(
        "loose/q.jpg",
        &exif_jpeg("2023:01:02 10:15:00"),
        utc_noon(2024, 3, 15),
    );
    let mut p = t.profile("{год}/{месяц}");
    p["dest_root"] = json!(t.src.to_string_lossy());
    let (s, ops) = preview(&api, &t, p).await;
    let placed = op_of(&ops, "2024/03/p.jpg");
    assert_eq!(
        (placed["kind"].as_str(), placed["reason"].as_str()),
        (Some("skip"), Some("in_place"))
    );
    assert_eq!(s["copy"], 1);
    assert_eq!(op_of(&ops, "loose/q.jpg")["kind"], "copy");
}

#[tokio::test]
async fn duplicate_policies() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put(
        "x/song.mp3",
        &mp3("A", "B", "T", 1, 2000),
        utc_noon(2010, 1, 1),
    );
    t.put(
        "y/song-copy.mp3",
        &mp3("A", "B", "T", 1, 2000),
        utc_noon(2011, 1, 1),
    );
    t.put(
        "z/other.mp3",
        &mp3("A", "B", "T2", 2, 2000),
        utc_noon(2012, 1, 1),
    );
    let mut p = t.profile("{исполнитель}");
    p["types"] = json!(["music"]);

    let (s, ops) = preview(&api, &t, p.clone()).await; // по умолчанию skip
    assert_eq!(
        (
            s["copy"].as_u64(),
            s["skip"].as_u64(),
            s["duplicates"].as_u64()
        ),
        (Some(2), Some(1), Some(1))
    );
    assert_eq!(op_of(&ops, "song-copy.mp3")["reason"], "duplicate");
    assert!(op_of(&ops, "song.mp3")["dup_of"]
        .as_str()
        .unwrap()
        .is_empty());

    p["duplicate_policy"] = json!("keep");
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(
        (s["skip"].as_u64(), s["duplicates"].as_u64()),
        (Some(0), Some(1))
    );
    assert_eq!(op_of(&ops, "song-copy.mp3")["kind"], "copy");
    assert!(!op_of(&ops, "song-copy.mp3")["dup_of"]
        .as_str()
        .unwrap()
        .is_empty());

    // Карантин в режиме копирования исходники не трогает: дубль пропускается.
    p["duplicate_policy"] = json!("quarantine");
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(
        (s["quarantine"].as_u64(), s["skip"].as_u64()),
        (Some(0), Some(1))
    );
    assert_eq!(op_of(&ops, "song-copy.mp3")["kind"], "skip");

    // В режиме переноса дубль уходит в карантин.
    p["mode"] = json!("move");
    let (s, ops) = preview(&api, &t, p).await;
    assert_eq!(
        (
            s["move"].as_u64(),
            s["quarantine"].as_u64(),
            s["skip"].as_u64()
        ),
        (Some(2), Some(1), Some(0))
    );
    let q = op_of(&ops, "song-copy.mp3");
    assert_eq!(
        (q["kind"].as_str(), q["dst"].as_str()),
        (Some("quarantine"), Some(""))
    );
    assert_eq!(op_of(&ops, "song.mp3")["kind"], "move");
}

#[tokio::test]
async fn excludes_by_mask_size_and_age() {
    let api = Api::start().await;
    let t = Tree::new();
    let now = SystemTime::now();
    t.put("keep.jpg", &plain_jpeg("keep"), utc_noon(2020, 1, 1));
    t.put(
        "skip_me_draft.jpg",
        &plain_jpeg("draft"),
        utc_noon(2020, 1, 1),
    );
    t.put(
        "sub/черновик 1.jpg",
        &plain_jpeg("rus draft"),
        utc_noon(2020, 1, 1),
    );
    t.put(
        "big.jpg",
        &[plain_jpeg("big"), vec![7u8; 5000]].concat(),
        utc_noon(2020, 1, 1),
    );
    t.put("tiny.jpg", &plain_jpeg("t"), utc_noon(2020, 1, 1));
    t.put("fresh.jpg", &plain_jpeg("fresh file"), now);
    t.put("Thumbs.db", b"x", utc_noon(2020, 1, 1));
    t.put("photo.jpg.dpp-part", b"x", utc_noon(2020, 1, 1));
    let mut p = t.profile("{тип}");
    p["types"] = json!(["photo"]);

    let (_, ops) = preview(&api, &t, p.clone()).await;
    // Служебные Thumbs.db и .dpp-part никогда не попадают в план.
    assert_eq!(ops.len(), 6, "{ops:#?}");

    p["exclude"] = json!({"masks": ["*draft*", "*черновик*"]});
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(s["total"], 4);
    assert!(ops
        .iter()
        .all(|o| !o["src"].as_str().unwrap().contains("draft")
            && !o["src"].as_str().unwrap().contains("черновик")));

    p["exclude"] = json!({"min_size": 1000});
    let (_, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(ops.len(), 1);
    assert!(ops[0]["src"].as_str().unwrap().ends_with("big.jpg"));

    p["exclude"] = json!({"max_size": 100});
    let (s, _) = preview(&api, &t, p.clone()).await;
    assert_eq!(s["total"], 5);

    // Свежие файлы (изменены меньше 7 дней назад) и слишком старые.
    p["exclude"] = json!({"min_age_days": 7});
    let (_, ops) = preview(&api, &t, p.clone()).await;
    assert!(ops
        .iter()
        .all(|o| !o["src"].as_str().unwrap().ends_with("fresh.jpg")));
    assert_eq!(ops.len(), 5);
    p["exclude"] = json!({"max_age_days": 30});
    let (_, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(ops.len(), 1);
    assert!(ops[0]["src"].as_str().unwrap().ends_with("fresh.jpg"));

    // Маска по пути.
    p["exclude"] = json!({"masks": ["sub/*"]});
    let (s, _) = preview(&api, &t, p).await;
    assert_eq!(s["total"], 5);
}

#[tokio::test]
async fn move_mode_and_defaults() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let p = t.profile("{год}");
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(
        (s["copy"].as_u64(), s["move"].as_u64()),
        (Some(1), Some(0)),
        "по умолчанию копирование"
    );
    assert_eq!(ops[0]["kind"], "copy");
    let mut m = p.clone();
    m["mode"] = json!("move");
    let (s, ops) = preview(&api, &t, m).await;
    assert_eq!((s["copy"].as_u64(), s["move"].as_u64()), (Some(0), Some(1)));
    assert_eq!(ops[0]["kind"], "move");
    // Свободное место и сводка.
    assert!(s["enough_space"].as_bool().unwrap());
    assert_eq!(
        s["bytes"].as_u64().unwrap(),
        ops[0]["size"].as_u64().unwrap()
    );
}

#[tokio::test]
async fn limits_depth_files_and_long_paths() {
    let api = Api::start().await;
    let t = Tree::new();
    for i in 0..5 {
        t.put(
            &format!("f{i}.jpg"),
            &plain_jpeg(&format!("n{i}")),
            utc_noon(2020, 1, 1),
        );
    }
    t.put(
        "l1/l2/l3/deep.jpg",
        &plain_jpeg("deep"),
        utc_noon(2020, 1, 1),
    );
    let mut p = t.profile("{год}");

    p["max_files"] = json!(3);
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(ops.len(), 3);
    assert_eq!(s["truncated"], true);
    assert!(s["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("предел")));

    p["max_files"] = json!(1000);
    p["max_depth"] = json!(2);
    let (s, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(ops.len(), 5);
    assert_eq!(s["depth_limited"], true);
    p["max_depth"] = json!(3);
    let (_, ops) = preview(&api, &t, p.clone()).await;
    assert_eq!(ops.len(), 6);

    // Предельные значения профиля отклоняются.
    for bad in [
        json!({"max_files": 0}),
        json!({"max_files": 10_000_000}),
        json!({"max_depth": 0}),
        json!({"max_depth": 99}),
    ] {
        let mut b = p.clone();
        for (k, v) in bad.as_object().unwrap() {
            b[k] = v.clone();
        }
        let (c, _) = api
            .call(reqwest::Method::POST, "/api/organizer/preview", Some(b))
            .await;
        assert_eq!(c, 400);
    }

    // Длинный путь назначения: предупреждение, а не ошибка.
    let long_dest = t
        .root
        .join("a".repeat(80))
        .join("b".repeat(80))
        .join("c".repeat(60));
    ensure_dir(&long_dest).unwrap();
    let mut p = t.profile("{тип}");
    p["dest_root"] = json!(long_dest.to_string_lossy());
    p["sources"] = json!([t.src.join("l1").to_string_lossy()]);
    let (s, ops) = preview(&api, &t, p).await;
    assert_eq!(s["total"], 1);
    assert_eq!(warn_codes(&ops[0]), vec!["long_path"]);
    assert!(ops[0]["dst"].as_str().unwrap().chars().count() > 240);
    assert_eq!(s["warnings"], 1);
}

#[tokio::test]
async fn paging_by_200_and_filters() {
    let api = Api::start().await;
    let t = Tree::new();
    for i in 0..450 {
        t.put(
            &format!("f{i:03}.jpg"),
            &plain_jpeg(&format!("unique-{i}")),
            utc_noon(2020, 1, 1),
        );
    }
    let p = t.profile("{год}");
    let (c, v) = api
        .call(reqwest::Method::POST, "/api/organizer/preview", Some(p))
        .await;
    assert_eq!(c, 200, "{v}");
    let id = v["batch_id"].as_str().unwrap().to_string();
    assert_eq!(v["summary"]["total"], 450);

    let base = format!("/api/organizer/batches/{id}/ops");
    let (_, p1) = api
        .call(reqwest::Method::GET, &format!("{base}?page=1"), None)
        .await;
    assert_eq!(
        (
            p1["ops"].as_array().unwrap().len(),
            p1["pages"].as_i64(),
            p1["total"].as_i64(),
            p1["page_size"].as_i64()
        ),
        (200, Some(3), Some(450), Some(200))
    );
    let (_, p2) = api
        .call(
            reqwest::Method::GET,
            &format!("{base}?page=2&filter=all"),
            None,
        )
        .await;
    assert_eq!(p2["ops"].as_array().unwrap().len(), 200);
    assert_eq!(p2["ops"][0]["seq"], 201);
    let (_, p3) = api
        .call(reqwest::Method::GET, &format!("{base}?page=3"), None)
        .await;
    assert_eq!(p3["ops"].as_array().unwrap().len(), 50);
    let (_, p4) = api
        .call(reqwest::Method::GET, &format!("{base}?page=4"), None)
        .await;
    assert_eq!(p4["ops"].as_array().unwrap().len(), 0);
    // У всех файлов дата берётся из времени изменения, а шаблон её использует: у всех предупреждение.
    let (_, w) = api
        .call(
            reqwest::Method::GET,
            &format!("{base}?filter=warnings"),
            None,
        )
        .await;
    assert_eq!(w["total"], 450);
    let (_, cf) = api
        .call(
            reqwest::Method::GET,
            &format!("{base}?filter=conflicts"),
            None,
        )
        .await;
    assert_eq!(cf["total"], 0);
    let (c, bad) = api
        .call(reqwest::Method::GET, &format!("{base}?filter=weird"), None)
        .await;
    assert_eq!(c, 400);
    assert!(bad["error"]
        .as_str()
        .unwrap()
        .contains("Неизвестный фильтр"));
    let (c, _) = api
        .call(
            reqwest::Method::GET,
            "/api/organizer/batches/nope/ops",
            None,
        )
        .await;
    assert_eq!(c, 404);

    // Сводка пакета и удаление неподтверждённого плана.
    let (c, b) = api
        .call(
            reqwest::Method::GET,
            &format!("/api/organizer/batches/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 200);
    assert_eq!(
        (
            b["state"].as_str(),
            b["ops_total"].as_i64(),
            b["summary"]["total"].as_i64()
        ),
        (Some("planned"), Some(450), Some(450))
    );
    assert_eq!(b["profile"]["template"], "{год}");
    let (c, _) = api
        .call(
            reqwest::Method::DELETE,
            &format!("/api/organizer/batches/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 200);
    let (c, _) = api
        .call(
            reqwest::Method::GET,
            &format!("/api/organizer/batches/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 404);
}

#[tokio::test]
async fn preview_is_deterministic() {
    let api = Api::start().await;
    let t = media_tree();
    t.put("conf/a/x.jpg", &plain_jpeg("older"), utc_noon(2020, 1, 1));
    t.put("conf/b/x.jpg", &plain_jpeg("newer"), utc_noon(2021, 1, 1));
    let mut p = t.profile("{тип}/{год}");
    p["conflict_policy"] = json!("rename");
    let (mut s1, o1) = preview(&api, &t, p.clone()).await;
    let (mut s2, o2) = preview(&api, &t, p).await;
    for s in [&mut s1, &mut s2] {
        s.as_object_mut().unwrap().remove("free_bytes");
    }
    assert_eq!(s1, s2);
    assert_eq!(o1, o2, "два предпросмотра дают одинаковый план");
    assert!(o1.len() > 10);
}

#[tokio::test]
async fn forbidden_roots_and_bad_paths_are_rejected() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let post = |p: Value| {
        let api = &api;
        async move {
            api.call(reqwest::Method::POST, "/api/organizer/preview", Some(p))
                .await
        }
    };

    // Каталог данных узла.
    let mut p = t.profile("{год}");
    p["sources"] = json!([api._node.data_dir.to_string_lossy()]);
    let (c, v) = post(p).await;
    assert_eq!(c, 403, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Источник"));
    // Каталог данных как папка назначения.
    let mut p = t.profile("{год}");
    p["dest_root"] = json!(api._node.data_dir.to_string_lossy());
    assert_eq!(post(p).await.0, 403);
    // Системная папка.
    #[cfg(windows)]
    let sys = std::env::var("SystemRoot").unwrap();
    #[cfg(not(windows))]
    let sys = "/usr".to_string();
    let mut p = t.profile("{год}");
    p["sources"] = json!([sys]);
    let (c, v) = post(p).await;
    assert_eq!(c, 403, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Системная"));
    // Корень диска.
    #[cfg(windows)]
    {
        let mut p = t.profile("{год}");
        p["sources"] = json!(["C:\\"]);
        assert_eq!(post(p).await.0, 403);
    }
    // Не папка, несуществующая, относительная и пустая.
    let mut p = t.profile("{год}");
    p["sources"] = json!([t.src.join("a.jpg").to_string_lossy()]);
    assert_eq!(post(p).await.0, 403);
    let mut p = t.profile("{год}");
    p["sources"] = json!([t.root.join("нет такой").to_string_lossy()]);
    let (c, v) = post(p).await;
    assert_eq!(c, 400);
    assert!(v["error"].as_str().unwrap().contains("не найдена"));
    let mut p = t.profile("{год}");
    p["sources"] = json!(["относительный/путь"]);
    let (c, v) = post(p).await;
    assert_eq!(c, 400);
    assert!(v["error"].as_str().unwrap().contains("полный путь"));
    let mut p = t.profile("{год}");
    p["sources"] = json!([]);
    assert_eq!(post(p).await.0, 400);
    let mut p = t.profile("{год}");
    p["dest_root"] = json!("");
    assert_eq!(post(p).await.0, 400);
    // Некорректные поля профиля.
    let mut p = t.profile("{год");
    let (c, v) = post(p.clone()).await;
    assert_eq!(c, 400);
    assert!(v["error"].as_str().unwrap().contains("не закрыта скобка"));
    p["template"] = json!("{год}");
    p["mode"] = json!("delete");
    assert_eq!(post(p.clone()).await.0, 400);
    p["mode"] = json!("copy");
    p["conflict_policy"] = json!("overwrite");
    assert_eq!(post(p.clone()).await.0, 400);
    p["conflict_policy"] = json!("rename");
    p["max_files"] = json!("много");
    assert_eq!(post(p).await.0, 400);
    // Ничего не создалось.
    assert_eq!(snapshot(&t.root).len(), 3, "{:?}", snapshot(&t.root)); // D dest, D src, F src/a.jpg
}

#[test]
fn compute_honors_cancel_and_never_touches_disk() {
    let t = Tree::new();
    for i in 0..30 {
        let p = t.src.join(format!("f{i}.jpg"));
        write_file(&p, &plain_jpeg(&format!("c{i}")));
    }
    let profile = Profile {
        name: "x".into(),
        template: "{год}".into(),
        sources: vec![t.src.to_string_lossy().to_string()],
        dest_root: t.dest.to_string_lossy().to_string(),
        ..Profile::default()
    };
    let before = snapshot(&t.root);
    let cancel = AtomicBool::new(true);
    let cx = PlanCtx {
        now: 1_700_000_000,
        cancel: &cancel,
        deadline: None,
        data_dir: None,
    };
    assert!(matches!(
        plan::compute(&profile, &cx),
        Err(plan::PlanError::Cancelled)
    ));
    let cancel = AtomicBool::new(false);
    let cx = PlanCtx {
        now: 1_700_000_000,
        cancel: &cancel,
        deadline: None,
        data_dir: None,
    };
    let p = plan::compute(&profile, &cx).unwrap();
    assert_eq!(p.ops.len(), 30);
    assert_eq!(before, snapshot(&t.root));
    // Прошедший срок.
    let cx = PlanCtx {
        now: 0,
        cancel: &cancel,
        deadline: Some(std::time::Instant::now() - Duration::from_secs(1)),
        data_dir: None,
    };
    assert!(matches!(
        plan::compute(&profile, &cx),
        Err(plan::PlanError::Timeout)
    ));
}

fn urlenc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[tokio::test]
async fn profiles_crud_and_builtin_presets() {
    use reqwest::Method;
    let api = Api::start().await;
    let (c, v) = api.call(Method::GET, "/api/organizer/profiles", None).await;
    assert_eq!(c, 200);
    let list = v["profiles"].as_array().unwrap().clone();
    let names: Vec<&str> = list.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "Музыка: исполнитель/альбом",
            "Фото: год/месяц",
            "Фото: год/месяц/день",
            "Видео: год",
            "Документы: по типу"
        ]
    );
    assert!(list
        .iter()
        .all(|p| p["builtin"] == true && p["mode"] == "copy"));
    assert_eq!(
        list[0]["template"],
        "{исполнитель|Неизвестен}/{альбом|Без альбома}"
    );
    assert_eq!(list[0]["types"], json!(["music"]));
    assert_eq!(list[4]["template"], "{тип}/{расширение}");
    // Повторный запрос не дублирует заготовки.
    let (_, v2) = api.call(Method::GET, "/api/organizer/profiles", None).await;
    assert_eq!(v2["profiles"].as_array().unwrap().len(), 5);

    // Каждый готовый шаблон разбирается и работает на примерах.
    for p in &list {
        let tpl = p["template"].as_str().unwrap();
        let (c, ex) = api
            .call(
                Method::GET,
                &format!("/api/organizer/templates/examples?template={}", urlenc(tpl)),
                None,
            )
            .await;
        assert_eq!(c, 200);
        assert_eq!(ex["valid"], true, "{tpl}");
    }

    // Создание, чтение, изменение, удаление.
    let (c, created) = api
        .call(
            Method::POST,
            "/api/organizer/profiles",
            Some(json!({"name": "Свой", "template": "{год}/{месяц_имя}", "sources": ["C:\\Фото"], "mode": "move", "types": ["photo"]})),
        )
        .await;
    assert_eq!(c, 200, "{created}");
    let id = created["profile_id"].as_str().unwrap().to_string();
    assert_eq!(
        (
            created["builtin"].clone(),
            created["mode"].as_str(),
            created["conflict_policy"].as_str()
        ),
        (json!(false), Some("move"), Some("rename"))
    );
    let (c, got) = api
        .call(Method::GET, &format!("/api/organizer/profiles/{id}"), None)
        .await;
    assert_eq!((c, got["sources"].clone()), (200, json!(["C:\\Фото"])));
    let (c, upd) = api
        .call(
            Method::PUT,
            &format!("/api/organizer/profiles/{id}"),
            Some(json!({"name": "Свой 2", "dest_root": "D:\\Архив", "exclude": {"masks": ["*.tmp"], "min_size": 10}})),
        )
        .await;
    assert_eq!(c, 200, "{upd}");
    assert_eq!(
        (
            upd["name"].as_str(),
            upd["template"].as_str(),
            upd["dest_root"].as_str(),
            upd["mode"].as_str()
        ),
        (
            Some("Свой 2"),
            Some("{год}/{месяц_имя}"),
            Some("D:\\Архив"),
            Some("move")
        )
    );
    assert_eq!(upd["exclude"]["masks"], json!(["*.tmp"]));
    assert_eq!(upd["exclude"]["min_size"], 10);

    // Неверные данные.
    let (c, e) = api
        .call(
            Method::POST,
            "/api/organizer/profiles",
            Some(json!({"name": "", "template": "{год}"})),
        )
        .await;
    assert_eq!(c, 400);
    assert!(e["error"].as_str().unwrap().contains("название"));
    let (c, e) = api
        .call(
            Method::POST,
            "/api/organizer/profiles",
            Some(json!({"name": "x", "template": "{nope}"})),
        )
        .await;
    assert_eq!(c, 400);
    assert!(e["error"]
        .as_str()
        .unwrap()
        .contains("неизвестная переменная"));
    let (c, _) = api
        .call(
            Method::PUT,
            &format!("/api/organizer/profiles/{id}"),
            Some(json!({"template": "{год"})),
        )
        .await;
    assert_eq!(c, 400);
    let (c, _) = api
        .call(
            Method::PUT,
            "/api/organizer/profiles/none",
            Some(json!({"name": "x"})),
        )
        .await;
    assert_eq!(c, 404);

    // Удаление, в том числе готового; удалённые не возвращаются.
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/profiles/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 200);
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/profiles/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 404);
    let builtin = list[3]["profile_id"].as_str().unwrap();
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/profiles/{builtin}"),
            None,
        )
        .await;
    assert_eq!(c, 200);
    let (_, v3) = api.call(Method::GET, "/api/organizer/profiles", None).await;
    assert_eq!(v3["profiles"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn preview_by_saved_profile_with_overrides() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put(
        "a.jpg",
        &exif_jpeg("2024:03:15 10:15:00"),
        utc_noon(2020, 1, 1),
    );
    let (_, v) = api.call(Method::GET, "/api/organizer/profiles", None).await;
    let photo = v["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Фото: год/месяц/день")
        .unwrap()
        .clone();
    let before = snapshot(&t.root);
    let (c, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(json!({"profile_id": photo["profile_id"], "sources": [t.src.to_string_lossy()], "dest_root": t.dest.to_string_lossy()})),
        )
        .await;
    assert_eq!(c, 200, "{r}");
    assert_eq!(snapshot(&t.root), before);
    let ops = all_ops(&api, r["batch_id"].as_str().unwrap(), "all").await;
    assert_eq!(t.rel_dst(&ops[0]), "2024/03/15/a.jpg");
    let (c, _) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(json!({"profile_id": "нет"})),
        )
        .await;
    assert_eq!(c, 404);
    // Профиль в обёртке `{profile: {...}}`.
    let (c, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(json!({"profile": t.profile("{год}")})),
        )
        .await;
    assert_eq!(c, 200, "{r}");
}

#[tokio::test]
async fn template_examples_endpoint() {
    use reqwest::Method;
    let api = Api::start().await;
    let (c, v) = api
        .call(
            Method::GET,
            &format!(
                "/api/organizer/templates/examples?template={}",
                urlenc("{год}/{месяц}/{исполнитель}/{альбом}")
            ),
            None,
        )
        .await;
    assert_eq!(c, 200);
    assert_eq!(v["valid"], true);
    let ex = v["examples"].as_array().unwrap();
    assert_eq!(ex.len(), 3);
    assert_eq!(
        ex[0]["result"],
        "1975/10/Queen/A Night at the Opera/Bohemian Rhapsody.mp3"
    );
    assert_eq!(ex[1]["result"], "2024/03/IMG_20240315_101500.jpg");
    assert_eq!(ex[1]["empty_variables"], json!(["исполнитель", "альбом"]));
    assert_eq!(ex[2]["result"], "2023/07/VID_20230702_190000.mp4");
    assert_eq!(v["info"]["uses_date"], true);
    assert_eq!(v["info"]["has_filename"], false);
    assert!(v["variables"].as_array().unwrap().len() >= 11);

    // Имя файла из шаблона.
    let (_, v) = api
        .call(
            Method::GET,
            &format!(
                "/api/organizer/templates/examples?template={}",
                urlenc("{тип}/{год}-{месяц} {имя}")
            ),
            None,
        )
        .await;
    assert_eq!(
        v["examples"][0]["result"],
        "Музыка/1975-10 Bohemian Rhapsody.mp3"
    );
    assert_eq!(v["info"]["has_filename"], true);

    // Ошибка шаблона: 200, но valid=false с позицией и текстом.
    let (c, v) = api
        .call(
            Method::GET,
            &format!(
                "/api/organizer/templates/examples?template={}",
                urlenc("{год}/{foo}")
            ),
            None,
        )
        .await;
    assert_eq!(c, 200);
    assert_eq!(v["valid"], false);
    assert_eq!(v["error"]["position"], 8);
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("неизвестная переменная"));
    assert_eq!(v["examples"], json!([]));
    let (_, v) = api
        .call(Method::GET, "/api/organizer/templates/examples", None)
        .await;
    assert_eq!(v["valid"], false);
    let (_, v) = api
        .call(
            Method::GET,
            &format!(
                "/api/organizer/templates/examples?template={}",
                urlenc("{год")
            ),
            None,
        )
        .await;
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("не закрыта скобка"));
}

#[tokio::test]
async fn apply_copies_files_keeps_sources_and_child_is_forbidden() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let (c, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{год}")),
        )
        .await;
    assert_eq!(c, 200);
    let id = r["batch_id"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            Some(json!({})),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "applied");
    assert_eq!(
        (
            v["done"].as_u64(),
            v["skipped"].as_u64(),
            v["failed"].as_u64()
        ),
        (Some(1), Some(0), Some(0))
    );
    assert!(v["bytes_done"].as_u64().unwrap() > 0);
    // Копия: источник на месте, в назначении тот же файл.
    assert!(t.src.join("a.jpg").exists());
    assert_eq!(
        fs::read(t.dest.join("2020").join("a.jpg")).unwrap(),
        fs::read(t.src.join("a.jpg")).unwrap()
    );
    // Повторно применить уже применённый пакет нельзя; отменить его тоже.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 409, "{v}");
    let (c, _) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/cancel"),
            None,
        )
        .await;
    assert_eq!(c, 409);
    let (c, v) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "applied");

    // Без токена локального API: 401.
    let anon = reqwest::Client::new();
    let r = anon
        .post(format!("{}/api/organizer/preview", api.base))
        .json(&t.profile("{год}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);

    // Детский профиль: все маршруты организатора закрыты (403), план не строится.
    let (c, _) = api
        .call(
            Method::POST,
            "/api/parent/password",
            Some(json!({"password": "parent-pass"})),
        )
        .await;
    assert_eq!(c, 200);
    let (c, v) = api
        .call(
            Method::PUT,
            "/api/roles/policy",
            Some(json!({"role": "child"})),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    let calls: Vec<(Method, String, Option<Value>)> = vec![
        (
            Method::POST,
            "/api/organizer/preview".into(),
            Some(t.profile("{год}")),
        ),
        (Method::POST, "/api/organizer/preview/cancel".into(), None),
        (Method::GET, "/api/organizer/profiles".into(), None),
        (
            Method::POST,
            "/api/organizer/profiles".into(),
            Some(json!({"name": "x", "template": "{год}"})),
        ),
        (
            Method::PUT,
            "/api/organizer/profiles/x".into(),
            Some(json!({"name": "y"})),
        ),
        (Method::DELETE, "/api/organizer/profiles/x".into(), None),
        (Method::GET, format!("/api/organizer/batches/{id}"), None),
        (
            Method::GET,
            format!("/api/organizer/batches/{id}/ops"),
            None,
        ),
        (Method::DELETE, format!("/api/organizer/batches/{id}"), None),
        (
            Method::POST,
            format!("/api/organizer/batches/{id}/apply"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/organizer/batches/{id}/resume"),
            None,
        ),
        (
            Method::POST,
            format!("/api/organizer/batches/{id}/pause"),
            None,
        ),
        (
            Method::POST,
            format!("/api/organizer/batches/{id}/cancel"),
            None,
        ),
        (
            Method::POST,
            format!("/api/organizer/batches/{id}/rollback"),
            None,
        ),
        (Method::GET, "/api/organizer/journal".into(), None),
        (Method::GET, "/api/organizer/quarantine".into(), None),
        (Method::POST, "/api/organizer/quarantine/purge".into(), None),
        (
            Method::POST,
            "/api/organizer/quarantine/1/restore".into(),
            None,
        ),
        (
            Method::GET,
            "/api/organizer/templates/examples?template=%7B%D0%B3%D0%BE%D0%B4%7D".into(),
            None,
        ),
    ];
    for (m, path, body) in calls {
        let (c, v) = api.call(m.clone(), &path, body).await;
        assert_eq!(c, 403, "{m} {path}: {v}");
    }
}

#[tokio::test]
async fn apply_cancel_and_pause_preconditions() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let (_, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{год}")),
        )
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    // Пауза, когда ничего не выполняется: флага нет.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/pause"),
            None,
        )
        .await;
    assert_eq!((c, v["paused"].clone()), (200, json!(false)));
    // Отмена ещё не начатого плана: применяется нельзя, файлы не тронуты.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/cancel"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "cancelled");
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 409, "{v}");
    assert!(!t.dest.join("2020").exists());
    let (c, _) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/cancel"),
            None,
        )
        .await;
    assert_eq!(c, 409);
    let (c, _) = api
        .call(Method::POST, "/api/organizer/batches/nope/apply", None)
        .await;
    assert_eq!(c, 404);
}

#[tokio::test]
async fn apply_move_with_keep_newer_quarantines_replaced_file() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("source"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    p["conflict_policy"] = json!("keep_newer");
    let (c, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p))
        .await;
    assert_eq!(c, 200, "{r}");
    let id = r["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(&api, &id, "all").await;
    assert_eq!(
        (ops[0]["kind"].as_str(), ops[0]["conflict"].as_str()),
        (Some("move"), Some("replace"))
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["done"].as_u64()),
        (Some("applied"), Some(1))
    );
    // Источник перенесён, на месте назначения — новый файл.
    assert!(!t.src.join("one").join("x.jpg").exists());
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("source"));
    // Старый файл не удалён, а лежит в карантине.
    let held: i64 = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM org_quarantine WHERE batch_id=?1 AND state='held' AND original_path=?2",
            rusqlite::params![id, existing.to_string_lossy().to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held, 1);
    let qfile = io::quarantine_dir(&t.dest)
        .join(&id)
        .join("Фото")
        .join("x.jpg");
    assert!(
        qfile.exists(),
        "старый файл должен быть в карантине: {}",
        qfile.display()
    );
    assert_eq!(fs::read(&qfile).unwrap(), plain_jpeg("old"));
}

#[tokio::test]
async fn apply_fails_on_unexpected_existing_file_and_resume_finishes() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("one"), utc_noon(2021, 1, 1));
    t.put("two/y.jpg", &plain_jpeg("two"), utc_noon(2022, 2, 2));
    let (_, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{тип}")),
        )
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    assert_eq!(all_ops(&api, &id, "all").await.len(), 2);
    // После предпросмотра на месте назначения появился чужой файл.
    let blocker = t.dest.join("Фото").join("x.jpg");
    write_file(&blocker, b"someone else's file");
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["error"].as_str()),
        (Some("failed"), Some("exists"))
    );
    assert_eq!(v["failed"].as_u64(), Some(1));
    assert_eq!(
        v["done"].as_u64().unwrap() + v["pending"].as_u64().unwrap(),
        1,
        "{v}"
    );
    assert_eq!(
        fs::read(&blocker).unwrap(),
        b"someone else's file",
        "чужой файл не перезаписан"
    );
    assert!(t.src.join("one").join("x.jpg").exists());
    // Убрали помеху — продолжаем пакет.
    fs::remove_file(&blocker).unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["done"].as_u64(),
            v["failed"].as_u64(),
            v["pending"].as_u64()
        ),
        (Some("applied"), Some(2), Some(0), Some(0))
    );
    assert_eq!(
        fs::read(t.dest.join("Фото").join("x.jpg")).unwrap(),
        plain_jpeg("one")
    );
    assert_eq!(
        fs::read(t.dest.join("Фото").join("y.jpg")).unwrap(),
        plain_jpeg("two")
    );
}

#[cfg(windows)]
#[tokio::test]
async fn apply_defers_busy_source_and_resume_finishes() {
    use reqwest::Method;
    use std::os::windows::fs::OpenOptionsExt;
    let api = Api::start().await;
    let t = Tree::new();
    let a = t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    t.put("b.jpg", &plain_jpeg("b"), utc_noon(2021, 1, 1));
    let (_, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{год}")),
        )
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    let locked = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["busy"].as_u64(), v["done"].as_u64()),
        (Some("paused"), Some(1), Some(1)),
        "{v}"
    );
    assert_eq!(v["error"], "busy");
    assert!(!t.dest.join("2020").join("a.jpg").exists());
    assert!(t.dest.join("2021").join("b.jpg").exists());
    drop(locked);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["busy"].as_u64(), v["done"].as_u64()),
        (Some("applied"), Some(0), Some(2)),
        "{v}"
    );
    assert_eq!(
        fs::read(t.dest.join("2020").join("a.jpg")).unwrap(),
        plain_jpeg("a")
    );
}

#[tokio::test]
async fn apply_move_quarantines_duplicates_when_policy_says_so() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 1));
    t.put("b/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 2));
    let mut p = t.profile("{год}");
    p["mode"] = json!("move");
    p["duplicate_policy"] = json!("quarantine");
    let (c, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p))
        .await;
    assert_eq!(c, 200, "{r}");
    let id = r["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(&api, &id, "all").await;
    let kinds: Vec<&str> = ops.iter().map(|o| o["kind"].as_str().unwrap()).collect();
    assert!(
        kinds.contains(&"move") && kinds.contains(&"quarantine"),
        "{kinds:?}"
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["done"].as_u64()),
        (Some("applied"), Some(2))
    );
    assert!(t.dest.join("2020").join("dup.jpg").exists());
    let held: i64 = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM org_quarantine WHERE batch_id=?1 AND state='held'",
            rusqlite::params![id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held, 1);
    assert!(!t.src.join("a").join("dup.jpg").exists());
    assert!(!t.src.join("b").join("dup.jpg").exists());
}

// ---------- UNC-обход, перепроверка источника, восстановление карантина, пропуск папок, EXIF ----------

#[test]
fn local_unc_paths_and_admin_shares_are_rejected() {
    let mut bad = vec![
        r"\\localhost\C$\Windows".to_string(),
        r"\\127.0.0.1\c$\Users".to_string(),
        r"\\127.0.0.2\share\photos".to_string(),
        r"\\LOCALHOST\share\photos".to_string(),
        r"\\[::1]\share\x".to_string(),
        r"\\?\UNC\localhost\C$\Windows".to_string(),
        r"\\nas\ADMIN$\x".to_string(),
        r"\\nas\D$\photos".to_string(),
        "//localhost/share/photos".to_string(),
        r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\Windows".to_string(),
    ];
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        bad.push(format!(r"\\{name}\share\photos"));
        bad.push(format!(r"\\{}\C$\Windows", name.to_lowercase()));
    }
    for p in &bad {
        let err = PathGuard::new(&[PathBuf::from(p)], None).unwrap_err();
        assert!(matches!(err, IoError::NotAllowed { .. }), "{p}: {err:?}");
        if !p.contains("Volume{") {
            assert!(io::local_unc_reason(p).is_some(), "{p}");
        }
    }
    // Обычная сетевая папка другого компьютера проверкой UNC не отклоняется (дальше решает существование папки).
    assert!(io::local_unc_reason(r"\\nas\photos\2024").is_none());
    assert!(io::local_unc_reason(r"C:\Users\me\Pictures").is_none());
    // Внутри разрешённого корня путь через UNC на этот же ПК тоже отклоняется.
    let t = tempfile::tempdir().unwrap();
    let guard = PathGuard::new(&[t.path().to_path_buf()], None).unwrap();
    assert!(guard
        .check_target(Path::new(r"\\localhost\C$\Windows\x.jpg"))
        .is_err());
}

#[test]
fn move_between_volumes_rechecks_source_before_quarantine() {
    let t = tempfile::tempdir().unwrap();
    let root_a = t.path().join("A");
    let root_b = t.path().join("B");
    ensure_dir(&root_b).unwrap();
    let db = db();
    let now = 1_700_000_000;

    // Источник дописали между копией и карантином: копия удалена, оригинал (уже новый) на месте.
    let src = root_a.join("a.jpg");
    write_file(&src, &payload(100_000));
    set_mtime(&src, past());
    let dst = root_b.join("a.jpg");
    let append = |p: &Path| {
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(io::long_path(p))
            .unwrap();
        std::io::Write::write_all(&mut f, b"tail").unwrap();
    };
    let opts = MoveOptions {
        force_copy: true,
        after_copy: Some(&append),
    };
    let r = move_verified(&src, &dst, &root_a, &ctx(&db, "b-change", now), &opts);
    assert!(matches!(r, Err(IoError::SourceChanged(_))), "{r:?}");
    assert!(!dst.exists(), "копия удалена");
    assert_eq!(
        fs::metadata(&src).unwrap().len(),
        100_004,
        "оригинал на месте и не тронут"
    );
    let n: i64 = db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM org_quarantine", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0, "в карантин ничего не ушло");

    // Тот же размер и прежнее время изменения, но другое содержимое: ловит хэш.
    let src2 = root_a.join("b.jpg");
    let data = payload(50_000);
    write_file(&src2, &data);
    set_mtime(&src2, past());
    let dst2 = root_b.join("b.jpg");
    let swap = |p: &Path| {
        let mut other = data.clone();
        other[10] ^= 0xFF;
        fs::write(io::long_path(p), &other).unwrap();
        set_mtime(p, past());
    };
    let opts = MoveOptions {
        force_copy: true,
        after_copy: Some(&swap),
    };
    let r = move_verified(&src2, &dst2, &root_a, &ctx(&db, "b-change", now), &opts);
    assert!(matches!(r, Err(IoError::SourceChanged(_))), "{r:?}");
    assert!(!dst2.exists());
    assert!(src2.exists());

    // Без вмешательства перенос проходит, предупреждений нет.
    let out = move_verified(
        &src2,
        &dst2,
        &root_a,
        &ctx(&db, "b-ok", now),
        &MoveOptions {
            force_copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(out.method, MoveMethod::CopyAndQuarantine);
    assert!(out.warning.is_none());
    let src3 = root_a.join("c.jpg");
    write_file(&src3, b"same volume");
    let out = move_verified(
        &src3,
        &root_b.join("c.jpg"),
        &root_a,
        &ctx(&db, "b-ok", now),
        &MoveOptions::default(),
    )
    .unwrap();
    assert_eq!(out.method, MoveMethod::Rename);
    assert!(out.warning.is_none());
}

#[test]
fn quarantine_recover_resolves_moving_entries_after_crash() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("R");
    let qdir = root.join(".dpp-quarantine").join("b1");
    let db = db();
    let insert = |orig: &Path, q: &Path| {
        db.lock()
            .unwrap()
            .execute(
                "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, size, sha256, state, created_at, expires_at)
                 VALUES('b1', ?1, ?2, ?3, 1, '', 'moving', 1, 999999)",
                rusqlite::params![root.to_string_lossy(), orig.to_string_lossy(), q.to_string_lossy()],
            )
            .unwrap();
        db.lock().unwrap().last_insert_rowid()
    };
    // 1) перенос не начался: файл на месте источника.
    let o1 = root.join("one.jpg");
    write_file(&o1, b"1");
    let id1 = insert(&o1, &qdir.join("one.jpg"));
    // 2) перенос состоялся: файл в карантине.
    let q2 = qdir.join("two.jpg");
    write_file(&q2, b"2");
    let id2 = insert(&root.join("two.jpg"), &q2);
    // 3) копия между томами без удаления оригинала: есть и там, и там.
    let o3 = root.join("three.jpg");
    let q3 = qdir.join("three.jpg");
    write_file(&o3, b"3");
    write_file(&q3, b"3");
    let id3 = insert(&o3, &q3);
    // 4) нет нигде.
    let id4 = insert(&root.join("four.jpg"), &qdir.join("four.jpg"));
    // 5) есть и там, и там, но на прежнем месте уже другой файл: копия в карантине — единственная, её не удаляем.
    let o5 = root.join("five.jpg");
    let q5 = qdir.join("five.jpg");
    write_file(&o5, b"new file at the old place");
    write_file(&q5, b"the moved original");
    let id5 = insert(&o5, &q5);
    // 6) корень на отключённом томе (флешка, NAS): «нет нигде» ничего не доказывает — запись не трогаем.
    let gone_root = t.path().join("Unplugged");
    db.lock()
        .unwrap()
        .execute(
            "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, size, sha256, state, created_at, expires_at)
             VALUES('b1', ?1, ?2, ?3, 1, '', 'moving', 1, 999999)",
            rusqlite::params![
                gone_root.to_string_lossy(),
                gone_root.join("six.jpg").to_string_lossy(),
                gone_root.join(".dpp-quarantine").join("b1").join("six.jpg").to_string_lossy()
            ],
        )
        .unwrap();
    let id6 = db.lock().unwrap().last_insert_rowid();

    assert_eq!(io::quarantine_recover(&db.lock().unwrap(), 2), 5);
    let state = |id: i64| -> String {
        db.lock()
            .unwrap()
            .query_row(
                "SELECT state FROM org_quarantine WHERE quarantine_id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(state(id1), "cancelled");
    assert_eq!(state(id2), "held");
    assert_eq!(state(id3), "cancelled");
    assert!(
        o3.exists() && !q3.exists(),
        "оригинал остался, недокопированное убрано"
    );
    assert_eq!(state(id4), "cancelled");
    assert_eq!(
        state(id5),
        "held",
        "копия отличается от файла на прежнем месте — остаётся в карантине"
    );
    assert_eq!(fs::read(&q5).unwrap(), b"the moved original");
    assert_eq!(fs::read(&o5).unwrap(), b"new file at the old place");
    assert_eq!(
        state(id6),
        "moving",
        "недоступный корень — запись ждёт возвращения тома"
    );
    // Повторный вызов ничего не делает.
    assert_eq!(io::quarantine_recover(&db.lock().unwrap(), 3), 0);
    // Том вернулся: запись разбирается.
    ensure_dir(&gone_root).unwrap();
    assert_eq!(io::quarantine_recover_db(&db, 4), 1);
    assert_eq!(state(id6), "cancelled");
}

#[test]
fn quarantine_recover_finishes_interrupted_restore_and_purge() {
    let t = tempfile::tempdir().unwrap();
    let root = io::strip_long_path(&fs::canonicalize(t.path()).unwrap()).join("R");
    let db = db();
    let put = |name: &str| {
        let f = root.join(name);
        write_file(&f, name.as_bytes());
        quarantine_put(&ctx(&db, "b1", 1), &root, &f, None).unwrap()
    };
    let set = |id: i64, state: &str, restored_path: &str| {
        db.lock()
            .unwrap()
            .execute(
                "UPDATE org_quarantine SET state=?2, restored_path=?3 WHERE quarantine_id=?1",
                rusqlite::params![id, state, restored_path],
            )
            .unwrap();
    };
    // Возврат оборвался до переноса: файл в карантине — снова `held`.
    let a = put("a.jpg");
    set(a.id, "restoring", &a.original_path.to_string_lossy());
    // Возврат оборвался после переноса: файл на новом месте — `restored`.
    let b = put("b.jpg");
    fs::rename(&b.quarantine_path, &b.original_path).unwrap();
    set(b.id, "restoring", &b.original_path.to_string_lossy());
    // Очистка оборвалась до удаления — снова `held`; после удаления — `purged`.
    let c = put("c.jpg");
    set(c.id, "purging", "");
    let d = put("d.jpg");
    fs::remove_file(&d.quarantine_path).unwrap();
    set(d.id, "purging", "");
    assert_eq!(io::quarantine_recover_db(&db, 5), 4);
    let row = |id: i64| -> (String, String, Option<i64>, Option<i64>) {
        db.lock()
            .unwrap()
            .query_row(
                "SELECT state, restored_path, restored_at, purged_at FROM org_quarantine WHERE quarantine_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
    };
    assert_eq!(row(a.id), ("held".to_string(), String::new(), None, None));
    assert_eq!(row(b.id).0, "restored");
    assert_eq!(row(b.id).2, Some(5));
    assert_eq!(row(c.id).0, "held");
    assert!(c.quarantine_path.exists());
    assert_eq!((row(d.id).0, row(d.id).3), ("purged".to_string(), Some(5)));
}

#[test]
fn purge_and_restore_claim_the_entry_and_refuse_each_other_honestly() {
    let t = tempfile::tempdir().unwrap();
    let root = io::strip_long_path(&fs::canonicalize(t.path()).unwrap()).join("R");
    let db = db();
    let f = root.join("x.jpg");
    write_file(&f, b"x");
    let e = quarantine_put(&ctx(&db, "b1", 1), &root, &f, None).unwrap();
    let set_state = |s: &str| {
        db.lock()
            .unwrap()
            .execute(
                "UPDATE org_quarantine SET state=?2 WHERE quarantine_id=?1",
                rusqlite::params![e.id, s],
            )
            .unwrap();
    };
    // Очистка уже захватила запись (`purging`): возврат — честный отказ «очищается», файл не тронут.
    set_state("purging");
    let err = quarantine_restore(&db, e.id, 2).unwrap_err();
    assert!(
        matches!(
            err,
            IoError::NotAllowed {
                reason: "quarantine entry is being purged",
                ..
            }
        ),
        "{err}"
    );
    assert!(e.quarantine_path.exists() && !f.exists());
    // Возврат захватил запись (`restoring`): очистка по сроку её пропускает и файл не удаляет.
    set_state("restoring");
    let rep = quarantine_purge_expired(&db, e.expires_at + 1).unwrap();
    assert_eq!((rep.purged, rep.failed.len()), (0, 0));
    assert!(e.quarantine_path.exists());
    // Обычная очистка: `held → purging → purged`, файл удалён; возврат после этого — «очищена», а не «нет файла».
    set_state("held");
    let rep = quarantine_purge_expired(&db, e.expires_at + 1).unwrap();
    assert_eq!(rep.purged, 1);
    assert!(!e.quarantine_path.exists());
    let err = quarantine_restore(&db, e.id, 3).unwrap_err();
    assert!(
        matches!(
            err,
            IoError::NotAllowed {
                reason: "quarantine entry was purged",
                ..
            }
        ),
        "{err}"
    );
    // Карантин на отключённом томе по сроку не помечается очищенным.
    let g = root.join("y.jpg");
    write_file(&g, b"y");
    let e2 = quarantine_put(&ctx(&db, "b1", 1), &root, &g, None).unwrap();
    db.lock()
        .unwrap()
        .execute(
            "UPDATE org_quarantine SET root=?2 WHERE quarantine_id=?1",
            rusqlite::params![e2.id, t.path().join("gone").to_string_lossy()],
        )
        .unwrap();
    let rep = quarantine_purge_expired(&db, e2.expires_at + 1).unwrap();
    assert_eq!(rep.purged, 0);
    let st: String = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state FROM org_quarantine WHERE quarantine_id=?1",
            [e2.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(st, "held");
}

#[test]
fn plan_walk_skips_node_data_dir_and_profile_appdata_without_spending_the_limit() {
    let t = Tree::new();
    // Корень похож на профиль Windows: NTUSER.DAT и AppData.
    write_file(&t.src.join("NTUSER.DAT"), b"hive");
    for i in 0..5 {
        write_file(
            &t.src
                .join("AppData")
                .join("Local")
                .join("Cache")
                .join(format!("c{i}.jpg")),
            &plain_jpeg(&format!("a{i}")),
        );
    }
    let data_dir = t.src.join("Documents").join("dpp-data");
    for i in 0..5 {
        write_file(
            &data_dir.join("blobs").join(format!("d{i}.jpg")),
            &plain_jpeg(&format!("d{i}")),
        );
    }
    write_file(
        &t.src.join("Pictures").join("real.jpg"),
        &plain_jpeg("real"),
    );
    let profile = Profile {
        name: "x".into(),
        template: "{год}".into(),
        sources: vec![t.src.to_string_lossy().to_string()],
        dest_root: t.dest.to_string_lossy().to_string(),
        max_files: 1,
        ..Profile::default()
    };
    let cancel = AtomicBool::new(false);
    let cx = PlanCtx {
        now: 1_700_000_000,
        cancel: &cancel,
        deadline: None,
        data_dir: Some(&data_dir),
    };
    let p = plan::compute(&profile, &cx).unwrap();
    let srcs: Vec<String> = p.ops.iter().map(|o| o.src.clone()).collect();
    assert_eq!(srcs.len(), 1, "{srcs:?}");
    assert!(
        srcs[0].ends_with("real.jpg"),
        "лимит в 1 файл не съеден AppData и каталогом данных: {srcs:?}"
    );
}

#[test]
fn exif_is_read_by_segments_and_stops_at_image_data() {
    use dpp::organizer::exif;
    let t = tempfile::tempdir().unwrap();
    // EXIF после большого сегмента APP2 и до данных изображения; за SOS — мегабайты «картинки».
    let tiff_block = tiff(
        true,
        "2019:07:14 10:20:30",
        (55, 45, 3000),
        "N",
        (37, 37, 1500),
        "E",
    );
    let base = jpeg_with_exif(&tiff_block);
    let mut j = vec![0xFF, 0xD8];
    let app2 = vec![0x42u8; 60_000];
    j.extend_from_slice(&[0xFF, 0xE2]);
    j.extend_from_slice(&((app2.len() + 2) as u16).to_be_bytes());
    j.extend_from_slice(&app2);
    j.extend_from_slice(&base[2..]);
    j.extend_from_slice(&vec![0x55u8; 3 * 1024 * 1024]);
    let p = t.path().join("photo.jpg");
    fs::write(&p, &j).unwrap();
    let streamed = exif::read_photo(&p).expect("exif");
    assert_eq!(
        Some(streamed.clone()),
        exif::parse_image(&j[..exif::MAX_PHOTO_BYTES.min(j.len())])
    );
    assert!(streamed.taken().is_some());
    // EXIF за пределом сканирования (после 300 КБ сегментов) не ищется: чтение ограничено.
    let mut far = vec![0xFF, 0xD8];
    for _ in 0..5 {
        far.extend_from_slice(&[0xFF, 0xE3]);
        far.extend_from_slice(&(60_002u16).to_be_bytes());
        far.extend_from_slice(&vec![0u8; 60_000]);
    }
    far.extend_from_slice(&base[2..]);
    let p2 = t.path().join("far.jpg");
    fs::write(&p2, &far).unwrap();
    assert!(exif::read_photo(&p2).is_none());
    // Без EXIF и битые файлы — None без паники.
    let p3 = t.path().join("plain.jpg");
    fs::write(&p3, plain_jpeg("x")).unwrap();
    assert!(exif::read_photo(&p3).is_none());
    for cut in [3usize, 5, 7, 20, 100] {
        let p4 = t.path().join(format!("cut{cut}.jpg"));
        fs::write(&p4, &j[..cut.min(j.len())]).unwrap();
        let _ = exif::read_photo(&p4);
    }
    // TIFF читается с начала файла.
    let p5 = t.path().join("raw.dng");
    fs::write(&p5, &tiff_block).unwrap();
    assert!(exif::read_photo(&p5).and_then(|m| m.taken()).is_some());
}

// ---------- Блок 2 волны 4: откат пакета, журнал, карантин, перенос ссылок медиатеки ----------

fn col1(api: &Api, sql: &str, param: &str) -> Vec<String> {
    let conn = api._node.db.lock().unwrap();
    let mut st = conn.prepare(sql).unwrap();
    let rows = st
        .query_map([param], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    rows
}

fn col0(api: &Api, sql: &str) -> Vec<String> {
    let conn = api._node.db.lock().unwrap();
    let mut st = conn.prepare(sql).unwrap();
    let rows = st
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    rows
}

#[tokio::test]
async fn rollback_copy_restores_tree_exactly_and_journal_shows_it() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let before = snapshot(&t.root);
    let (c, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{тип}")),
        )
        .await;
    assert_eq!(c, 200, "{r}");
    let id = r["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(&api, &id, "all").await;
    assert_eq!(ops.len(), 1);
    let dst = ops[0]["dst"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    assert!(Path::new(&dst).is_file());
    // Откат: копия убрана (в карантин, не удалена), дерево вне карантина совпадает с исходным побайтно
    // (пути, размеры, mtime, SHA-256).
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "rolled_back");
    assert_eq!(
        (v["rolled_back"].as_u64(), v["rollback_skipped"].as_u64()),
        (Some(1), Some(0))
    );
    assert!(!Path::new(&dst).exists());
    assert_eq!(
        without_quarantine(snapshot(&t.root)),
        before,
        "после отката дерево совпадает с исходным"
    );
    assert_eq!(
        held_for(&api, &id, &dst),
        1,
        "убранная откатом копия лежит в карантине"
    );
    // Повторный откат уже откаченного — конфликт.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 409, "{v}");
    // Журнал показывает применённый и откаченный пакет.
    let (c, v) = api
        .call(Method::GET, "/api/organizer/journal?limit=10", None)
        .await;
    assert_eq!(c, 200, "{v}");
    let row = v["batches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["batch_id"] == json!(id))
        .unwrap()
        .clone();
    assert_eq!(row["state"], "rolled_back");
    assert!(!row["rolled_back_at"].is_null());
    assert_eq!(row["ops_done"].as_u64(), Some(0));
}

#[tokio::test]
async fn rollback_move_returns_file_and_remaps_media_links() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put(
        "one/holiday.jpg",
        &plain_jpeg("holiday"),
        utc_noon(2021, 5, 17),
    );
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    let (c, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p))
        .await;
    assert_eq!(c, 200, "{r}");
    let id = r["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(&api, &id, "all").await;
    let op = op_of(&ops, "holiday.jpg");
    let src_str = op["src"].as_str().unwrap().to_string();
    let dst_str = op["dst"].as_str().unwrap().to_string();
    let old_id = dpp::organizer::remap::media_id_for_path(&src_str);
    let new_id = dpp::organizer::remap::media_id_for_path(&dst_str);
    assert_ne!(old_id, new_id);
    // Ссылки медиатеки на старый путь: индекс, избранное, позиция, плейлист, фото-документ.
    {
        let conn = api._node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, 'holiday.jpg', ?2, 'image', 1, 0, '2026-01-01T00:00:00Z')",
            rusqlite::params![old_id, src_str],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media_favorites(media_id, created_at) VALUES(?1, '2026-01-01T00:00:00Z')",
            [&old_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media_positions(media_id, position, updated_at) VALUES(?1, 0.42, '2026-01-01T00:00:00Z')",
            [&old_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO playlist_items(playlist_id, media_id, position) VALUES('pl-1', ?1, 3.0)",
            [&old_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO photo_documents(path, file_id, created_at) VALUES(?1, 'doc-1', '2026-01-01T00:00:00Z')",
            [&src_str],
        )
        .unwrap();
    }
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    assert_eq!(v["media"]["moves"].as_u64(), Some(1));
    assert!(!t.src.join("one").join("holiday.jpg").exists());
    // После применения ссылки переехали на новый путь и новый id.
    assert_eq!(
        col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst_str),
        vec![new_id.clone()]
    );
    assert!(col1(&api, "SELECT id FROM local_media WHERE path=?1", &src_str).is_empty());
    assert_eq!(
        col0(&api, "SELECT media_id FROM media_favorites"),
        vec![new_id.clone()]
    );
    assert_eq!(
        col1(
            &api,
            "SELECT media_id FROM media_positions WHERE position=0.42 AND media_id=?1",
            &new_id
        ),
        vec![new_id.clone()]
    );
    assert_eq!(
        col0(
            &api,
            "SELECT media_id FROM playlist_items WHERE playlist_id='pl-1'"
        ),
        vec![new_id.clone()]
    );
    assert_eq!(
        col0(
            &api,
            "SELECT path FROM photo_documents WHERE file_id='doc-1'"
        ),
        vec![dst_str.clone()]
    );
    // Откат: файл вернулся на место источника, ссылки — на старый путь и старый id.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("rolled_back")));
    assert_eq!(v["media"]["moves"].as_u64(), Some(1));
    assert!(t.src.join("one").join("holiday.jpg").exists());
    assert!(!Path::new(&dst_str).exists());
    assert_eq!(
        col1(&api, "SELECT id FROM local_media WHERE path=?1", &src_str),
        vec![old_id.clone()]
    );
    assert!(col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst_str).is_empty());
    assert_eq!(
        col0(&api, "SELECT media_id FROM media_favorites"),
        vec![old_id.clone()]
    );
    assert_eq!(
        col1(
            &api,
            "SELECT media_id FROM media_positions WHERE position=0.42 AND media_id=?1",
            &old_id
        ),
        vec![old_id.clone()]
    );
    assert_eq!(
        col0(
            &api,
            "SELECT media_id FROM playlist_items WHERE playlist_id='pl-1'"
        ),
        vec![old_id.clone()]
    );
    assert_eq!(
        col0(
            &api,
            "SELECT path FROM photo_documents WHERE file_id='doc-1'"
        ),
        vec![src_str.clone()]
    );
}

#[tokio::test]
async fn rollback_move_restores_replaced_file_from_quarantine() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    p["conflict_policy"] = json!("keep_newer");
    let (_, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p))
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("new"));
    // Откат: новый файл вернулся на источник, заменённый старый — из карантина на прежнее место.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("rolled_back")));
    assert_eq!(
        fs::read(t.src.join("one").join("x.jpg")).unwrap(),
        plain_jpeg("new")
    );
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("old"));
    let held: i64 = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM org_quarantine WHERE batch_id=?1 AND state='held'",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held, 0, "карантин заменённого файла возвращён");
}

#[tokio::test]
async fn rollback_partial_skips_file_changed_after_batch() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    t.put("b.jpg", &plain_jpeg("b"), utc_noon(2020, 1, 2));
    let (_, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{тип}")),
        )
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    // Файл изменён уже после пакета — откат его не трогает.
    let dst_a = t.dest.join("Фото").join("a.jpg");
    write_file(&dst_a, &plain_jpeg("changed"));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "rollback_partial");
    assert_eq!(
        (v["rolled_back"].as_u64(), v["rollback_skipped"].as_u64()),
        (Some(1), Some(1))
    );
    let skipped = v["skipped"].as_array().unwrap();
    assert_eq!(skipped[0]["error"], "changed_after_batch");
    assert_eq!(
        fs::read(&dst_a).unwrap(),
        plain_jpeg("changed"),
        "изменённый файл не затёрт"
    );
    assert!(!t.dest.join("Фото").join("b.jpg").exists());
    assert!(t.src.join("a.jpg").exists());
    assert!(t.src.join("b.jpg").exists());
    let (c, v) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("rollback_partial")));
}

#[tokio::test]
async fn quarantine_list_restore_and_purge_api() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let old = t.dest.join("Фото").join("x.jpg");
    write_file(&old, &plain_jpeg("old"));
    set_mtime(&old, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let (c, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p))
        .await;
    assert_eq!(c, 200, "{r}");
    let id = r["batch_id"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    // Карантин: заменённый старый файл ждёт срока хранения.
    let (c, v) = api
        .call(Method::GET, "/api/organizer/quarantine", None)
        .await;
    assert_eq!(c, 200, "{v}");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let qid = items[0]["quarantine_id"].as_i64().unwrap();
    assert_eq!(items[0]["state"], "held");
    assert!(items[0]["original_path"]
        .as_str()
        .unwrap()
        .replace('\\', "/")
        .ends_with("/Фото/x.jpg"));
    // Очистка без истёкших записей ничего не удаляет.
    let (c, v) = api
        .call(Method::POST, "/api/organizer/quarantine/purge", None)
        .await;
    assert_eq!((c, v["purged"].as_u64()), (200, Some(0)));
    // Возврат файла из карантина на прежнее место (место освобождено: новый файл удалён).
    fs::remove_file(&old).unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/quarantine/{qid}/restore"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        Path::new(v["restored_path"].as_str().unwrap()),
        old.as_path()
    );
    assert_eq!(fs::read(&old).unwrap(), plain_jpeg("old"));
    let (_, v) = api
        .call(Method::GET, "/api/organizer/quarantine", None)
        .await;
    let restored = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["quarantine_id"].as_i64() == Some(qid))
        .unwrap()
        .clone();
    assert_eq!(restored["state"], "restored");
    // Повторно вернуть ту же запись нельзя; несуществующей записи — 404.
    let (c, _) = api
        .call(
            Method::POST,
            &format!("/api/organizer/quarantine/{qid}/restore"),
            None,
        )
        .await;
    assert_eq!(c, 409);
    let (c, _) = api
        .call(
            Method::POST,
            "/api/organizer/quarantine/999999/restore",
            None,
        )
        .await;
    assert_eq!(c, 404);
    // Истёкшая запись чистится вместе с файлом.
    t.put("two/y.jpg", &plain_jpeg("y"), utc_noon(2021, 1, 2));
    let old_y = t.dest.join("Фото").join("y.jpg");
    write_file(&old_y, &plain_jpeg("yold"));
    set_mtime(&old_y, utc_noon(2000, 1, 1));
    let mut p2 = t.profile("{тип}");
    p2["conflict_policy"] = json!("keep_newer");
    let (_, r) = api
        .call(Method::POST, "/api/organizer/preview", Some(p2))
        .await;
    let id2 = r["batch_id"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id2}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    {
        let conn = api._node.db.lock().unwrap();
        let n = conn
            .execute(
                "UPDATE org_quarantine SET expires_at=1 WHERE state='held'",
                [],
            )
            .unwrap();
        assert_eq!(n, 2, "x.jpg и y.jpg заменены и лежат в карантине");
    }
    let (c, v) = api
        .call(Method::POST, "/api/organizer/quarantine/purge", None)
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["purged"].as_u64(), Some(2));
    assert!(v["bytes"].as_u64().unwrap() > 0);
    assert!(!io::quarantine_dir(&t.dest)
        .join(&id2)
        .join("Фото")
        .join("y.jpg")
        .exists());
    let (_, v) = api
        .call(Method::GET, "/api/organizer/quarantine", None)
        .await;
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] != "held"),
        "очищено всё истёкшее: {v}"
    );
}

#[tokio::test]
async fn local_media_scan_follows_apply_and_rollback() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    // В индекс медиатеки попадают видео и аудио от 1 МиБ (photos::media_kind), поэтому здесь mp3 на 1 МиБ.
    t.put(
        "one/song.mp3",
        &vec![0u8; 1024 * 1024 + 16],
        utc_noon(2021, 3, 3),
    );
    let (_, r) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{тип}")),
        )
        .await;
    let id = r["batch_id"].as_str().unwrap().to_string();
    let ops = all_ops(&api, &id, "all").await;
    let op = op_of(&ops, "song.mp3");
    let src_str = op["src"].as_str().unwrap().to_string();
    let dst_str = op["dst"].as_str().unwrap().to_string();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    // Обе копии (источник и назначение) попали в индекс медиатеки.
    assert_eq!(
        col1(
            &api,
            "SELECT title FROM local_media WHERE path=?1",
            &dst_str
        ),
        vec!["song.mp3".to_string()]
    );
    assert_eq!(
        col1(
            &api,
            "SELECT title FROM local_media WHERE path=?1",
            &src_str
        ),
        vec!["song.mp3".to_string()]
    );
    assert_eq!(
        col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst_str),
        vec![dpp::organizer::remap::media_id_for_path(&dst_str)]
    );
    assert_eq!(v["media"]["scan"]["added"].as_u64(), Some(2));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("rolled_back")));
    // Назначение удалено — строка индекса ушла; источник остался.
    assert!(col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst_str).is_empty());
    assert_eq!(
        col1(
            &api,
            "SELECT title FROM local_media WHERE path=?1",
            &src_str
        ),
        vec!["song.mp3".to_string()]
    );
    assert!(v["media"]["scan"]["removed"].as_u64().unwrap() >= 1);
}

// ---------- Исправления по ревью волны 4: сбой посреди пакета, пауза, откат без потерь, замены, гонки ----------

use dpp::organizer::apply::{apply_with, ApplyOptions};
use std::sync::atomic::Ordering;

/// Снимок без служебной папки карантина (откат убирает файлы в карантин, а не удаляет).
fn without_quarantine(snap: Vec<String>) -> Vec<String> {
    snap.into_iter()
        .filter(|l| !l.contains(io::QUARANTINE_DIR))
        .collect()
}

/// Записей карантина `held` пакета с прежним местом `original`.
fn held_for(api: &Api, batch: &str, original: &str) -> i64 {
    let conn = api._node.db.lock().unwrap();
    let mut st = conn
        .prepare("SELECT original_path FROM org_quarantine WHERE batch_id=?1 AND state='held'")
        .unwrap();
    let rows: Vec<String> = st
        .query_map([batch], |r| r.get(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    let key = |p: &str| p.replace('\\', "/").to_lowercase();
    rows.iter().filter(|p| key(p) == key(original)).count() as i64
}

fn held_count(api: &Api, batch: &str) -> i64 {
    api._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM org_quarantine WHERE batch_id=?1 AND state='held'",
            [batch],
            |r| r.get(0),
        )
        .unwrap()
}

/// Операции пакета по порядку: `(op_id, kind, src, dst)`.
fn ops_db(api: &Api, batch: &str) -> Vec<(i64, String, String, String)> {
    let conn = api._node.db.lock().unwrap();
    let mut st = conn
        .prepare(
            "SELECT op_id, kind, src_path, dst_path FROM org_ops WHERE batch_id=?1 ORDER BY seq",
        )
        .unwrap();
    let rows = st
        .query_map([batch], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    rows
}

fn op_state(api: &Api, op_id: i64) -> (String, String) {
    api._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, error FROM org_ops WHERE op_id=?1",
            [op_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn exec(api: &Api, sql: &str, p: &[&dyn rusqlite::ToSql]) -> usize {
    api._node.db.lock().unwrap().execute(sql, p).unwrap()
}

/// Ждёт, пока для пакета не перестанет выполняться задача; возвращает последний ответ `GET` и все `ops_done`.
async fn wait_idle(api: &Api, batch: &str) -> (Value, Vec<i64>) {
    let mut seen = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let (c, v) = api
            .call(
                reqwest::Method::GET,
                &format!("/api/organizer/batches/{batch}"),
                None,
            )
            .await;
        assert_eq!(c, 200, "{v}");
        seen.push(v["ops_done"].as_i64().unwrap());
        let st = v["state"].as_str().unwrap().to_string();
        if !v["running"].as_bool().unwrap() && st != "applying" && st != "rolling_back" {
            return (v, seen);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "пакет не завершился: {v}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn preview_id(api: &Api, profile: Value) -> String {
    let (c, r) = api
        .call(
            reqwest::Method::POST,
            "/api/organizer/preview",
            Some(profile),
        )
        .await;
    assert_eq!(c, 200, "{r}");
    r["batch_id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn crash_mid_batch_resume_finishes_and_rollback_works() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    t.put("b.jpg", &plain_jpeg("b"), utc_noon(2020, 1, 2));
    t.put("c.jpg", &plain_jpeg("c"), utc_noon(2020, 1, 3));
    let id = preview_id(&api, t.profile("{тип}")).await;
    let ops = ops_db(&api, &id);
    assert_eq!(ops.len(), 3);
    // Процесс «упал» посреди пакета: первая копия уже легла на место, но журнал не успел записать `done`;
    // вторая оборвалась на временном файле; третья не начиналась.
    let (op1, _, src1, dst1) = ops[0].clone();
    let (op2, _, _, dst2) = ops[1].clone();
    write_file(Path::new(&dst1), &fs::read(&src1).unwrap());
    write_file(&part_path(Path::new(&dst2)), b"partial");
    exec(
        &api,
        "UPDATE org_ops SET state='in_progress' WHERE op_id IN (?1, ?2)",
        &[&op1, &op2],
    );
    exec(
        &api,
        "UPDATE org_batches SET state='applying', started_at=1 WHERE batch_id=?1",
        &[&id],
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 409, "до перезапуска пакет числится выполняющимся: {v}");
    // Перезапуск узла: `applying` → `paused` с пометкой о прерывании.
    assert_eq!(
        dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 1),
        1
    );
    let (_, v) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(
        (
            v["state"].as_str(),
            v["error"].as_str(),
            v["running"].as_bool()
        ),
        (Some("paused"), Some("interrupted"), Some(false))
    );
    assert_eq!(v["progress"]["in_progress"].as_i64(), Some(2), "{v}");
    // Продолжение доканчивает пакет: готовая копия признана по факту, оборванная повторена.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["done"].as_u64(),
            v["failed"].as_u64()
        ),
        (Some("applied"), Some(3), Some(0)),
        "{v}"
    );
    for (_, _, src, dst) in &ops {
        assert_eq!(fs::read(dst).unwrap(), fs::read(src).unwrap());
    }
    assert!(
        !part_path(Path::new(&dst2)).exists(),
        "временный файл оборванной копии убран"
    );
    // Откат «упал» посреди работы: `rolling_back` → `rollback_interrupted`, повторный откат доводит до конца.
    exec(
        &api,
        "UPDATE org_batches SET state='rolling_back' WHERE batch_id=?1",
        &[&id],
    );
    assert_eq!(
        dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 2),
        1
    );
    let (_, v) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(v["state"], "rollback_interrupted");
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["rolled_back"].as_u64()),
        (Some("rolled_back"), Some(3)),
        "{v}"
    );
    for (_, _, src, dst) in &ops {
        assert!(Path::new(src).exists() && !Path::new(dst).exists());
    }
}

#[tokio::test]
async fn reconcile_does_not_take_foreign_file_of_the_right_size_as_done() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let src = t.put("a.jpg", &plain_jpeg("aaaa"), utc_noon(2020, 1, 1));
    let id = preview_id(&api, t.profile("{тип}")).await;
    let (op, _, _, dst) = ops_db(&api, &id)[0].clone();
    // Хэш источника известен, на приёмнике — чужой файл того же размера.
    let sha = hash_file(&src).unwrap().0;
    let foreign = plain_jpeg("bbbb");
    assert_eq!(foreign.len(), fs::read(&src).unwrap().len());
    write_file(Path::new(&dst), &foreign);
    exec(
        &api,
        "UPDATE org_ops SET state='in_progress', src_sha256=?2 WHERE op_id=?1",
        &[&op, &sha],
    );
    exec(
        &api,
        "UPDATE org_batches SET state='applying' WHERE batch_id=?1",
        &[&id],
    );
    dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 1);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["error"].as_str()),
        (Some("failed"), Some("exists")),
        "{v}"
    );
    assert_eq!(
        fs::read(&dst).unwrap(),
        foreign,
        "чужой файл не перезаписан и не признан копией"
    );
}

#[tokio::test]
async fn pause_between_operations_then_resume_finishes() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    for (i, n) in ["a", "b", "c"].iter().enumerate() {
        t.put(
            &format!("{n}.jpg"),
            &plain_jpeg(n),
            utc_noon(2020, 1, 1 + i as u32),
        );
    }
    let id = preview_id(&api, t.profile("{тип}")).await;
    // Пауза запрошена во время первой операции: она доканчивается, остальные ждут.
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let hook = |_op: i64| cancel.store(true, Ordering::Relaxed);
    let opts = ApplyOptions {
        after_op: Some(&hook),
        ..Default::default()
    };
    let v = apply_with(&api._node, &id, 1, &cancel, Some(3), &opts).unwrap();
    assert_eq!(
        (
            v["state"].as_str(),
            v["done"].as_u64(),
            v["pending"].as_u64()
        ),
        (Some("paused"), Some(1), Some(2)),
        "{v}"
    );
    assert_eq!(v["error"], "");
    let (_, g) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(
        (
            g["state"].as_str(),
            g["ops_done"].as_i64(),
            g["ops_pending"].as_i64()
        ),
        (Some("paused"), Some(1), Some(2)),
        "{g}"
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            Some(json!({})),
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["done"].as_u64()),
        (Some("applied"), Some(3)),
        "{v}"
    );
}

#[tokio::test]
async fn background_apply_reports_live_progress_and_pause_is_per_batch() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let n = 12usize;
    for i in 0..n {
        let mut data = payload(1024 * 1024);
        data[0] = i as u8;
        data[1] = (i >> 8) as u8;
        t.put(&format!("f{i:02}.jpg"), &data, utc_noon(2020, 1, 1));
    }
    let id = preview_id(&api, t.profile("{тип}")).await;
    // Подтверждение с другим числом операций — 409, пакет не тронут.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            Some(json!({"confirm_ops": 5, "background": true})),
        )
        .await;
    assert_eq!(c, 409, "{v}");
    let (_, g) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(g["state"], "planned");
    if !dpp::organizer::api::TEST_HOOKS {
        eprintln!("SKIP background_apply_reports_live_progress: тестовый хук применения не действует в этой сборке (нужна отладочная или --features test-hooks)");
        return;
    }
    // Детерминированная пауза строго посреди пакета: хук после третьей операции останавливает исполнителя,
    // пока тест не проверит живой прогресс и не попросит паузу.
    const STOP_AFTER: usize = 3;
    let (reached_tx, reached_rx) = std::sync::mpsc::channel::<()>();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let (reached_tx, go_rx) = (Mutex::new(reached_tx), Mutex::new(go_rx));
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let hook: dpp::organizer::api::ApplyHook = Arc::new(move |_op| {
        if calls.fetch_add(1, Ordering::SeqCst) + 1 == STOP_AFTER {
            reached_tx.lock().unwrap().send(()).unwrap();
            go_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(60))
                .unwrap();
        }
    });
    dpp::organizer::api::set_apply_hook(&api._node.data_dir, Some(hook));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            Some(json!({"confirm_ops": n, "background": true})),
        )
        .await;
    assert_eq!(c, 202, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["background"].as_bool(),
            v["total"].as_i64()
        ),
        (Some("applying"), Some(true), Some(n as i64))
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while reached_rx.try_recv().is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "исполнитель не дошёл до третьей операции"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Исполнитель стоит после третьей операции: живой прогресс виден в GET.
    let (_, mid) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    for k in [
        "ops_done",
        "ops_pending",
        "ops_busy",
        "ops_failed",
        "bytes_done",
        "running",
        "pause_requested",
        "progress",
        "current_path",
    ] {
        assert!(mid.get(k).is_some(), "в ответе нет {k}: {mid}");
    }
    assert_eq!(
        (
            mid["state"].as_str(),
            mid["running"].as_bool(),
            mid["job"].as_str(),
            mid["ops_done"].as_i64()
        ),
        (
            Some("applying"),
            Some(true),
            Some("apply"),
            Some(STOP_AFTER as i64)
        ),
        "{mid}"
    );
    assert_eq!(
        mid["bytes_done"].as_i64(),
        Some((STOP_AFTER * 1024 * 1024) as i64),
        "{mid}"
    );
    assert!(!mid["current_path"].as_str().unwrap().is_empty(), "{mid}");
    // Пауза другого пакета и отмена построения плана применение не останавливают.
    let (c, v) = api
        .call(
            Method::POST,
            "/api/organizer/batches/other-batch/pause",
            None,
        )
        .await;
    assert_eq!((c, v["paused"].clone()), (200, json!(false)));
    let (c, v) = api
        .call(Method::POST, "/api/organizer/preview/cancel", None)
        .await;
    assert_eq!((c, v["cancelled"].clone()), (200, json!(false)));
    // Пауза этого пакета, пока он стоит посреди работы: остановится перед четвёртой операцией.
    let (c, p) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/pause"),
            None,
        )
        .await;
    assert_eq!((c, p["paused"].clone()), (200, json!(true)), "{p}");
    let (_, g) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(g["pause_requested"], json!(true), "{g}");
    go_tx.send(()).unwrap();
    let (v, seen) = wait_idle(&api, &id).await;
    assert!(
        seen.windows(2).all(|w| w[0] <= w[1]),
        "прогресс не убывает: {seen:?}"
    );
    assert_eq!(
        (v["state"].as_str(), v["error"].as_str()),
        (Some("paused"), Some("")),
        "{v}"
    );
    let done = v["ops_done"].as_i64().unwrap();
    assert_eq!(done, STOP_AFTER as i64, "пауза строго посреди пакета: {v}");
    assert!(done > 0 && done < n as i64);
    assert_eq!(
        v["ops_pending"].as_i64(),
        Some((n - STOP_AFTER) as i64),
        "{v}"
    );
    // Продолжение в фоне доканчивает пакет.
    dpp::organizer::api::set_apply_hook(&api._node.data_dir, None);
    let (c, r) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            Some(json!({"background": true})),
        )
        .await;
    assert_eq!(c, 202, "{r}");
    let (v, _) = wait_idle(&api, &id).await;
    assert_eq!(v["state"], "applied", "{v}");
    let (_, v) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(
        (v["ops_done"].as_i64(), v["bytes_done"].as_i64()),
        (Some(n as i64), Some((n * 1024 * 1024) as i64)),
        "{v}"
    );
    for (_, _, src, dst) in ops_db(&api, &id) {
        assert_eq!(
            hash_file(Path::new(&dst)).unwrap(),
            hash_file(Path::new(&src)).unwrap()
        );
    }
    // Фоновый откат: 202, затем итог в GET.
    let (c, r) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            Some(json!({"background": true})),
        )
        .await;
    assert_eq!((c, r["state"].clone()), (202, json!("rolling_back")), "{r}");
    let (v, _) = wait_idle(&api, &id).await;
    assert_eq!(v["state"], "rolled_back", "{v}");
}

#[tokio::test]
async fn rollback_move_between_volumes_returns_original_first() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let src = t.put("one/x.jpg", &plain_jpeg("x"), utc_noon(2021, 1, 1));
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    let id = preview_id(&api, p).await;
    let dst = ops_db(&api, &id)[0].3.clone();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let v = apply_with(
        &api._node,
        &id,
        1,
        &cancel,
        None,
        &ApplyOptions {
            force_copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(v["state"], "applied", "{v}");
    assert!(!src.exists() && Path::new(&dst).exists());
    assert_eq!(
        held_for(&api, &id, &src.to_string_lossy()),
        1,
        "оригинал переноса между томами в карантине"
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "rolled_back", "{v}");
    assert_eq!(fs::read(&src).unwrap(), plain_jpeg("x"));
    assert!(!Path::new(&dst).exists());
    assert_eq!(held_for(&api, &id, &src.to_string_lossy()), 0);
    assert_eq!(
        held_for(&api, &id, &dst),
        1,
        "копия убрана в карантин, а не удалена"
    );
}

#[tokio::test]
async fn rollback_keeps_copy_when_original_and_quarantine_are_gone() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let src = t.put("one/x.jpg", &plain_jpeg("x"), utc_noon(2021, 1, 1));
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    let id = preview_id(&api, p).await;
    let dst = ops_db(&api, &id)[0].3.clone();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    apply_with(
        &api._node,
        &id,
        1,
        &cancel,
        None,
        &ApplyOptions {
            force_copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    // Файл в карантине пропал (очистили вручную, карту памяти отформатировали): копия — единственная.
    let qpath: String = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT quarantine_path FROM org_quarantine WHERE batch_id=?1 AND state='held'",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    fs::remove_file(&qpath).unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "rollback_partial", "{v}");
    assert_eq!(v["skipped"][0]["error"], "not_found", "{v}");
    assert_eq!(
        fs::read(&dst).unwrap(),
        plain_jpeg("x"),
        "копия осталась на месте"
    );
    assert!(!src.exists());
}

#[tokio::test]
async fn rollback_of_copy_checks_original_and_retries_skipped() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let a = t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let b = t.put("b.jpg", &plain_jpeg("b"), utc_noon(2020, 1, 2));
    let id = preview_id(&api, t.profile("{тип}")).await;
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")));
    let dst_a = t.dest.join("Фото").join("a.jpg");
    let dst_b = t.dest.join("Фото").join("b.jpg");
    // Оригинал `a` пропал, оригинал `b` изменился: копии единственные — откат их не трогает.
    fs::remove_file(&a).unwrap();
    write_file(&b, &plain_jpeg("b-changed"));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["rollback_skipped"].as_u64()),
        (Some("rollback_partial"), Some(2)),
        "{v}"
    );
    let errs: Vec<&str> = v["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["error"].as_str().unwrap())
        .collect();
    assert_eq!(errs, vec!["source_missing", "source_changed"], "{v}");
    assert!(dst_a.exists() && dst_b.exists());
    // Оригинал вернули — повторный откат пробует пропущенные операции снова.
    write_file(&a, &plain_jpeg("a"));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["rolled_back"].as_u64(),
            v["rollback_skipped"].as_u64()
        ),
        (Some("rollback_partial"), Some(1), Some(1)),
        "{v}"
    );
    let (_, g) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(
        g["error"], "source_changed",
        "пока остались пропуски, ошибка не стирается: {g}"
    );
    assert!(!dst_a.exists() && dst_b.exists());
    write_file(&b, &plain_jpeg("b"));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(
        (c, v["state"].clone(), v["rollback_skipped"].clone()),
        (200, json!("rolled_back"), json!(0)),
        "{v}"
    );
    assert!(!dst_b.exists());
}

#[tokio::test]
async fn rollback_without_recorded_hash_leaves_file() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let id = preview_id(&api, t.profile("{тип}")).await;
    api.call(
        Method::POST,
        &format!("/api/organizer/batches/{id}/apply"),
        None,
    )
    .await;
    exec(
        &api,
        "UPDATE org_ops SET dst_sha256='', src_sha256='' WHERE batch_id=?1",
        &[&id],
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["skipped"][0]["error"].as_str()),
        (Some("rollback_partial"), Some("no_hash")),
        "{v}"
    );
    assert!(t.dest.join("Фото").join("a.jpg").exists());
}

#[tokio::test]
async fn rollback_of_duplicates_moved_to_quarantine_via_api() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let a = t.put("a/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 1));
    let b = t.put("b/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 2));
    let mut p = t.profile("{год}");
    p["mode"] = json!("move");
    p["duplicate_policy"] = json!("quarantine");
    let id = preview_id(&api, p).await;
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(
        (c, v["state"].clone(), v["done"].clone()),
        (200, json!("applied"), json!(2)),
        "{v}"
    );
    assert_eq!(held_count(&api, &id), 1);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["rolled_back"].as_u64()),
        (Some("rolled_back"), Some(2)),
        "{v}"
    );
    assert_eq!(fs::read(&a).unwrap(), plain_jpeg("same"));
    assert_eq!(fs::read(&b).unwrap(), plain_jpeg("same"));
    assert!(!t.dest.join("2020").join("dup.jpg").exists());
    assert_eq!(held_count(&api, &id), 0);
}

#[tokio::test]
async fn duplicate_is_not_quarantined_when_it_or_its_original_changed() {
    use reqwest::Method;
    for change_original in [true, false] {
        let api = Api::start().await;
        let t = Tree::new();
        let a = t.put("a/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 1));
        let b = t.put("b/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 2));
        let mut p = t.profile("{год}");
        p["mode"] = json!("move");
        p["duplicate_policy"] = json!("quarantine");
        let id = preview_id(&api, p).await;
        let (dup_op, _, dup_src, _) = ops_db(&api, &id)
            .into_iter()
            .find(|o| o.1 == "quarantine")
            .unwrap();
        assert_eq!(Path::new(&dup_src), b.as_path());
        let changed = plain_jpeg("other");
        if change_original {
            write_file(&a, &changed);
        } else {
            write_file(&b, &changed);
        }
        let (c, v) = api
            .call(
                Method::POST,
                &format!("/api/organizer/batches/{id}/apply"),
                None,
            )
            .await;
        assert_eq!(c, 200, "{v}");
        let expect = if change_original {
            "duplicate_original_changed"
        } else {
            "changed_since_preview"
        };
        assert_eq!(
            op_state(&api, dup_op),
            ("skipped".to_string(), expect.to_string())
        );
        assert!(b.exists(), "дубликат остался на месте");
        assert_eq!(held_count(&api, &id), 0);
    }
}

#[tokio::test]
async fn replaced_file_comes_back_when_copy_fails() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    // Помеха копированию после того, как старый файл ушёл бы в карантин: на месте временного файла — папка.
    let blocker = part_path(&existing);
    ensure_dir(&blocker).unwrap();
    write_file(&blocker.join("inner"), b"x");
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "failed", "{v}");
    assert_eq!(
        fs::read(&existing).unwrap(),
        plain_jpeg("old"),
        "заменяемый файл вернулся на место"
    );
    assert_eq!(held_count(&api, &id), 0);
    fs::remove_dir_all(&blocker).unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")), "{v}");
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("new"));
    assert_eq!(held_count(&api, &id), 1, "старый файл в карантине");
}

#[cfg(windows)]
#[tokio::test]
async fn replaced_file_comes_back_when_source_is_busy() {
    use reqwest::Method;
    use std::os::windows::fs::OpenOptionsExt;
    let api = Api::start().await;
    let t = Tree::new();
    let src = t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    let (op, _, _, _) = ops_db(&api, &id)[0].clone();
    let locked = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&src)
        .unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["busy"].as_u64()),
        (Some("paused"), Some(1)),
        "{v}"
    );
    assert_eq!(
        fs::read(&existing).unwrap(),
        plain_jpeg("old"),
        "заменяемый файл вернулся на место"
    );
    assert_eq!(held_count(&api, &id), 0);
    // Файл действительно прошёл через карантин этой операции и вернулся оттуда: запись `restored` с `op_id`,
    // причиной `replaced` и путём возврата ровно на прежнее место.
    let (qstate, qop, reason, restored_path): (String, Option<i64>, String, String) = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, op_id, reason, restored_path FROM org_quarantine WHERE batch_id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (qstate.as_str(), qop, reason.as_str()),
        ("restored", Some(op), io::Q_REPLACED)
    );
    assert_eq!(
        restored_path.to_lowercase(),
        existing.to_string_lossy().to_lowercase()
    );
    assert_eq!(op_state(&api, op), ("busy".to_string(), "busy".to_string()));
    drop(locked);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")), "{v}");
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("new"));
    assert_eq!(held_count(&api, &id), 1);
}

#[tokio::test]
async fn rollback_after_crash_returns_replaced_file_of_unfinished_operation() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    let (op, _, _, _) = ops_db(&api, &id)[0].clone();
    // Сбой ровно после переноса старого файла в карантин: `org_ops.quarantine_id` записать не успели.
    let q = QuarantineCtx {
        db: &api._node.db,
        batch_id: &id,
        op_id: Some(op),
        now: 1,
        retention_days: 30,
        reason: io::Q_REPLACED,
    };
    quarantine_put(&q, &t.dest, &existing, None).unwrap();
    assert!(!existing.exists());
    exec(
        &api,
        "UPDATE org_ops SET state='in_progress' WHERE op_id=?1",
        &[&op],
    );
    exec(
        &api,
        "UPDATE org_batches SET state='applying' WHERE batch_id=?1",
        &[&id],
    );
    dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 1);
    // Владелец решил не продолжать, а откатить: заменённый файл возвращается на место.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["replaced_restored"].as_u64()),
        (Some("rolled_back"), Some(1)),
        "{v}"
    );
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("old"));
    assert_eq!(held_count(&api, &id), 0);
}

#[tokio::test]
async fn replace_is_skipped_when_target_changed_after_preview() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    write_file(&existing, &plain_jpeg("edited by owner"));
    set_mtime(&existing, utc_noon(2001, 1, 1));
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["skipped"].as_u64(),
            v["done"].as_u64()
        ),
        (Some("applied"), Some(1), Some(0)),
        "{v}"
    );
    let (op, _, _, _) = ops_db(&api, &id)[0].clone();
    assert_eq!(
        op_state(&api, op),
        ("skipped".to_string(), "changed_since_preview".to_string())
    );
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("edited by owner"));
    assert_eq!(held_count(&api, &id), 0);
}

#[tokio::test]
async fn discard_and_cancel_do_not_touch_started_batches() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    t.put("b.jpg", &plain_jpeg("b"), utc_noon(2020, 1, 2));
    let id = preview_id(&api, t.profile("{тип}")).await;
    // Гонка «удалить план» и «начать применение»: пакет уже перешёл дальше `planned` — журнал не удаляется.
    exec(
        &api,
        "UPDATE org_batches SET state='paused' WHERE batch_id=?1",
        &[&id],
    );
    assert!(!dpp::organizer::plan::discard(&api._node.db, &id));
    assert_eq!(ops_db(&api, &id).len(), 2, "операции пакета на месте");
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/batches/{id}"),
            None,
        )
        .await;
    assert_eq!(c, 409);
    let (c, _) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/cancel"),
            None,
        )
        .await;
    assert_eq!(c, 409);
    assert_eq!(ops_db(&api, &id).len(), 2);
    // Неподтверждённый план удаляется вместе с операциями.
    let id2 = preview_id(&api, t.profile("{год}")).await;
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/batches/{id2}"),
            None,
        )
        .await;
    assert_eq!(c, 200);
    assert!(ops_db(&api, &id2).is_empty());
    let (c, _) = api
        .call(
            Method::DELETE,
            &format!("/api/organizer/batches/{id2}"),
            None,
        )
        .await;
    assert_eq!(c, 404);
}

#[tokio::test]
async fn ipv4_mapped_sources_match_blacklist_and_long_routes_have_no_timeout() {
    let api = Api::start().await;
    dpp::knocks::blacklist(&api._node, "::ffff:203.0.113.9", "test").unwrap();
    assert!(dpp::knocks::is_blacklisted(&api._node, "203.0.113.9"));
    assert!(dpp::knocks::is_blacklisted(
        &api._node,
        "::ffff:203.0.113.9"
    ));
    dpp::knocks::blacklist(&api._node, "198.51.100.7", "test").unwrap();
    assert!(
        dpp::knocks::is_blacklisted(&api._node, "::ffff:198.51.100.7"),
        "запись IPv4 ловит адрес из dual-stack сокета"
    );
    assert!(dpp::knocks::is_exempt(&"::ffff:127.0.0.1".parse().unwrap()));
    assert!(dpp::knocks::unblacklist(&api._node, "::ffff:198.51.100.7").unwrap());
    assert!(!dpp::knocks::is_blacklisted(&api._node, "198.51.100.7"));
    for (path, long) in [
        ("/api/organizer/batches/abc/apply", true),
        ("/api/organizer/batches/abc/resume", true),
        ("/api/organizer/batches/abc/rollback", true),
        ("/api/organizer/batches/abc/pause", false),
        ("/api/organizer/batches/abc", false),
        ("/api/organizer/batches//apply", false),
        ("/api/organizer/preview", false),
    ] {
        assert_eq!(dpp::api::is_long_local_route(path), long, "{path}");
    }
    // Сам ограничитель (`dos_guard_impl`): таймаут обработки этого узла почти нулевой. Обычный маршрут, который
    // ждёт фоновую работу (построение плана), получает 504; применение пакета — долгий маршрут — таймаута не
    // получает и доходит до итога.
    use reqwest::Method;
    let t = Tree::new();
    for i in 0..150 {
        t.put(
            &format!("p{i:03}.jpg"),
            &plain_jpeg(&format!("p{i}")),
            utc_noon(2020, 1, 1),
        );
    }
    let id = preview_id(&api, t.profile("{тип}")).await;
    api._node.dos.set_request_timeout(Duration::from_millis(1));
    let (c, v) = api
        .call(
            Method::POST,
            "/api/organizer/preview",
            Some(t.profile("{год}")),
        )
        .await;
    assert_eq!(c, 504, "обычный маршрут ограничен таймаутом: {v}");
    // Брошенное построение плана доделывается в фоне и держит задачу узла — ждём его конца.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while dpp::organizer::api::busy(&api._node.data_dir) {
        assert!(std::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!(c, 200, "применение без таймаута: {v}");
    assert_eq!(
        (v["state"].as_str(), v["done"].as_u64()),
        (Some("applied"), Some(150)),
        "{v}"
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(
        (c, v["state"].clone()),
        (200, json!("rolled_back")),
        "откат без таймаута: {v}"
    );
    api._node
        .dos
        .set_request_timeout(Duration::from_millis(dpp::dos::REQUEST_TIMEOUT_MS));
}

#[tokio::test]
async fn ipv6_knocks_and_blacklist_work_per_64_and_ipv4_entries_still_match() {
    let api = Api::start().await;
    let node = &api._node;
    // Автоблок: попытки с разных адресов одной /64 считаются вместе, запись видна как сеть.
    let limit = dpp::knocks::max_attempts(node);
    let mut last = json!(null);
    for i in 0..limit {
        last =
            dpp::knocks::record_knock(node, &format!("2001:db8:7:7::{:x}", i + 1), "auth_failure")
                .unwrap();
    }
    assert_eq!(last["blocked"], json!(true), "{last}");
    assert!(
        dpp::knocks::is_blacklisted(node, "2001:db8:7:7:ffff::1"),
        "другой адрес той же /64 заблокирован"
    );
    assert!(
        !dpp::knocks::is_blacklisted(node, "2001:db8:7:8::1"),
        "соседняя /64 свободна"
    );
    let list = dpp::knocks::list_blacklist(node).unwrap();
    assert!(
        list.iter()
            .any(|e| e["source"] == json!("2001:db8:7:7::/64")),
        "{list:?}"
    );
    let knocks = dpp::knocks::list_knocks(node, 50).unwrap();
    assert!(
        knocks
            .iter()
            .all(|k| k["source"] == json!("2001:db8:7:7::/64")),
        "{knocks:?}"
    );
    assert!(dpp::knocks::unblacklist(node, "2001:db8:7:7::/64").unwrap());
    assert!(!dpp::knocks::is_blacklisted(node, "2001:db8:7:7::1"));
    // Запись точного IPv6-адреса, сделанная до перехода на /64, по-прежнему ловит этот адрес и снимается.
    exec(
        &api,
        "INSERT INTO peer_blacklist(source, reason, created_at) VALUES('2001:db8:9::5', 'old', 1)",
        &[],
    );
    assert!(dpp::knocks::is_blacklisted(node, "2001:db8:9::5"));
    assert!(dpp::knocks::unblacklist(node, "2001:db8:9::5").unwrap());
    assert!(!dpp::knocks::is_blacklisted(node, "2001:db8:9::5"));
    // IPv4 — как раньше: точный адрес, в том числе пришедший как `::ffff:`.
    dpp::knocks::blacklist(node, "198.51.100.8", "manual").unwrap();
    assert!(dpp::knocks::is_blacklisted(node, "::ffff:198.51.100.8"));
    assert!(!dpp::knocks::is_blacklisted(node, "198.51.100.9"));
    // Устройства своей сети IPv6 (ULA) не делят одну запись.
    dpp::knocks::blacklist(node, "fd00::1", "manual").unwrap();
    assert!(dpp::knocks::is_blacklisted(node, "fd00::1"));
    assert!(!dpp::knocks::is_blacklisted(node, "fd00::2"));
    // Чистка старых попыток.
    exec(
        &api,
        "INSERT INTO knock_attempts(source, action, created_at) VALUES('203.0.113.1', 'x', 1)",
        &[],
    );
    assert!(
        dpp::knocks::prune_attempts(node, dpp::knocks::KNOCK_RETENTION_SECS + 10).unwrap() >= 1
    );
}

#[test]
fn quarantine_restore_is_checked_by_path_guard() {
    let db = db();
    let tmp = tempfile::tempdir().unwrap();
    let base = io::strip_long_path(&fs::canonicalize(tmp.path()).unwrap());
    let root = base.join("root");
    let qfile = io::quarantine_dir(&root).join("b1").join("x.jpg");
    write_file(&qfile, b"held");
    // Запись карантина указывает за пределы своего корня (подмена записи или папки): возврат отклоняется.
    let outside = base.join("outside").join("x.jpg");
    {
        let conn = db.lock().unwrap();
        conn.execute(
            "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, state, created_at, expires_at) \
             VALUES('b1', ?1, ?2, ?3, 'held', 1, 99999999999)",
            rusqlite::params![root.to_string_lossy(), outside.to_string_lossy(), qfile.to_string_lossy()],
        )
        .unwrap();
    }
    let err = quarantine_restore(&db, 1, 2).unwrap_err();
    assert!(matches!(err, IoError::NotAllowed { .. }), "{err}");
    assert!(qfile.exists() && !outside.exists());
    // Режим «точно на место»: занято — отказ без переименования.
    let inside = root.join("x.jpg");
    write_file(&inside, b"someone");
    db.lock()
        .unwrap()
        .execute(
            "UPDATE org_quarantine SET original_path=?1",
            [inside.to_string_lossy()],
        )
        .unwrap();
    let err = io::quarantine_restore_with(
        &db,
        1,
        3,
        io::RestoreOpts {
            data_dir: None,
            exact: true,
        },
    )
    .unwrap_err();
    assert!(matches!(err, IoError::Exists(_)), "{err}");
    assert_eq!(fs::read(&inside).unwrap(), b"someone");
}

#[test]
fn backup_restore_runs_migrations_and_resyncs_organizer() {
    let dir = tempfile::tempdir().unwrap();
    let node = dpp::db::Node::open(dpp::db::NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: "restore".into(),
        local_port: 0,
        peer_port: 0,
        advertise_url: None,
    })
    .unwrap();
    let files = tempfile::tempdir().unwrap();
    let root = io::strip_long_path(&fs::canonicalize(files.path()).unwrap());
    let original = root.join("photo.jpg");
    write_file(&original, b"back in place");
    {
        let conn = node.db.lock().unwrap();
        conn.execute(
            "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, state, created_at, expires_at) \
             VALUES('b1', ?1, ?2, ?3, 'held', 1, 99999999999)",
            rusqlite::params![
                root.to_string_lossy(),
                original.to_string_lossy(),
                io::quarantine_dir(&root).join("b1").join("photo.jpg").to_string_lossy()
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO org_batches(batch_id, state, created_at) VALUES('b-run', 'applying', 1)",
            [],
        )
        .unwrap();
    }
    let b = dpp::backup::create_backup(&node, "before", None).unwrap();
    let backup_id = b["backup_id"].as_str().unwrap().to_string();
    // Копия «старой версии»: в ней нет столбцов, добавленных позже.
    {
        let path = dir
            .path()
            .join("backups")
            .join(b["file_name"].as_str().unwrap());
        let c = Connection::open(&path).unwrap();
        c.execute_batch("ALTER TABLE org_batches DROP COLUMN current_path; ALTER TABLE org_ops DROP COLUMN meta;").unwrap();
        drop(c);
        // Копия «той версии» записана в реестр со своей суммой: изменённый файл иначе не восстановить.
        node.db
            .lock()
            .unwrap()
            .execute(
                "UPDATE backups SET sha256=?2 WHERE backup_id=?1",
                rusqlite::params![
                    backup_id,
                    dpp::crypto::sha256_hex(&fs::read(&path).unwrap())
                ],
            )
            .unwrap();
    }
    // Во время упорядочивания (применение, откат, возврат или очистка карантина) восстановление отклоняется с 409,
    // база не меняется.
    use dpp::organizer::api::{try_begin, Job};
    for job in [Job::Apply, Job::Rollback, Job::Quarantine, Job::Preview] {
        let busy = try_begin(&node.data_dir, job).expect("узел свободен");
        let err = dpp::backup::restore_backup(&node, &backup_id, None).unwrap_err();
        assert_eq!(err.status.as_u16(), 409, "{job:?}: {}", err.message);
        drop(busy);
    }
    let st: String = node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state FROM org_batches WHERE batch_id='b-run'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        st, "applying",
        "база не тронута: разбор после восстановления не выполнялся"
    );
    // И наоборот: пока идёт восстановление, задачи упорядочивания и карантина не начинаются (замок один).
    {
        let restoring = try_begin(&node.data_dir, Job::DbRestore).unwrap();
        assert!(try_begin(&node.data_dir, Job::Quarantine).is_none());
        assert!(try_begin(&node.data_dir, Job::Apply).is_none());
        drop(restoring);
    }
    dpp::backup::restore_backup(&node, &backup_id, None).unwrap();
    assert!(
        !dpp::organizer::api::busy(&node.data_dir),
        "замок восстановления снят"
    );
    let conn = node.db.lock().unwrap();
    let has_col = |table: &str, col: &str| -> bool {
        let mut st = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let cols: Vec<String> = st
            .query_map([], |r| r.get(1))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        cols.iter().any(|c| c == col)
    };
    assert!(
        has_col("org_batches", "current_path"),
        "миграции схемы выполнены после восстановления"
    );
    assert!(has_col("org_ops", "meta"));
    let q: (String, String) = conn
        .query_row("SELECT state, error FROM org_quarantine", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(q.0, "restored", "карантин сверен с диском: {q:?}");
    let st: (String, String) = conn
        .query_row(
            "SELECT state, error FROM org_batches WHERE batch_id='b-run'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(st, ("paused".to_string(), "interrupted".to_string()));
}

#[cfg(windows)]
#[tokio::test]
async fn remap_follows_path_spelled_with_other_case() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put(
        "one/holiday.jpg",
        &plain_jpeg("holiday"),
        utc_noon(2021, 5, 17),
    );
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    let id = preview_id(&api, p).await;
    let (_, _, src, dst) = ops_db(&api, &id)[0].clone();
    // Медиатека знает файл под тем же путём, но в другом регистре и с прямыми слэшами.
    let spelled = src.replace("holiday.jpg", "HOLIDAY.JPG").replace('\\', "/");
    let old_id = dpp::organizer::remap::media_id_for_path(&spelled);
    exec(
        &api,
        "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, 'h', ?2, 'image', 1, 0, '2026-01-01T00:00:00Z')",
        &[&old_id, &spelled],
    );
    exec(
        &api,
        "INSERT INTO media_favorites(media_id, created_at) VALUES(?1, '2026-01-01T00:00:00Z')",
        &[&old_id],
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")), "{v}");
    let new_id = dpp::organizer::remap::media_id_for_path(&dst);
    assert_eq!(
        col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst),
        vec![new_id.clone()]
    );
    assert!(col1(&api, "SELECT id FROM local_media WHERE path=?1", &spelled).is_empty());
    assert_eq!(
        col0(&api, "SELECT media_id FROM media_favorites"),
        vec![new_id]
    );
}

// ---------- Исправления по повторному ревью волны 4 ----------

/// Запись карантина пакета по причине и прежнему месту: `(id, quarantine_path, state)`.
fn q_entry(api: &Api, batch: &str, reason: &str, original: &str) -> (i64, String, String) {
    let conn = api._node.db.lock().unwrap();
    let mut st = conn
        .prepare("SELECT quarantine_id, original_path, quarantine_path, state FROM org_quarantine WHERE batch_id=?1 AND reason=?2 ORDER BY quarantine_id DESC")
        .unwrap();
    let rows: Vec<(i64, String, String, String)> = st
        .query_map([batch, reason], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    let key = |p: &str| p.replace('\\', "/").to_lowercase();
    rows.into_iter()
        .find(|r| key(&r.1) == key(original))
        .map(|r| (r.0, r.2, r.3))
        .unwrap_or_else(|| panic!("нет записи карантина {reason} для {original}"))
}

/// Пакет «упал» посреди отката: `rolling_back` → перезапуск узла → `rollback_interrupted`.
fn crash_during_rollback(api: &Api, batch: &str) {
    exec(
        api,
        "UPDATE org_batches SET state='rolling_back' WHERE batch_id=?1",
        &[&batch],
    );
    assert_eq!(
        dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 2),
        1
    );
}

#[tokio::test]
async fn rollback_after_crash_between_disk_step_and_journal_finishes() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let x = t.put("one/x.jpg", &plain_jpeg("x"), utc_noon(2021, 1, 1));
    let a = t.put("a/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 1));
    let b = t.put("b/dup.jpg", &plain_jpeg("same"), utc_noon(2020, 1, 2));
    let mut p = t.profile("{год}");
    p["mode"] = json!("move");
    p["duplicate_policy"] = json!("quarantine");
    let id = preview_id(&api, p).await;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let v = apply_with(
        &api._node,
        &id,
        1,
        &cancel,
        None,
        &ApplyOptions {
            force_copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (v["state"].as_str(), v["done"].as_u64()),
        (Some("applied"), Some(3)),
        "{v}"
    );
    let ops = ops_db(&api, &id);
    let dst_x = ops
        .iter()
        .find(|o| Path::new(&o.2) == x.as_path())
        .unwrap()
        .3
        .clone();
    let dst_a = ops
        .iter()
        .find(|o| Path::new(&o.2) == a.as_path())
        .unwrap()
        .3
        .clone();
    assert!(!x.exists() && !a.exists() && !b.exists());
    // Откат успел вернуть дубликат `b` и оригинал переноса `x` на место (файлы уже там), но процесс оборвался до
    // записи в БД: записи карантина всё ещё `held`, операции — `done`. `a` откат не трогал.
    let (_, qb, _) = q_entry(&api, &id, io::Q_DUPLICATE, &b.to_string_lossy());
    fs::rename(&qb, &b).unwrap();
    let (_, qx, _) = q_entry(&api, &id, io::Q_MOVE_SOURCE, &x.to_string_lossy());
    fs::rename(&qx, &x).unwrap();
    crash_during_rollback(&api, &id);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["rolled_back"].as_u64(),
            v["rollback_skipped"].as_u64()
        ),
        (Some("rolled_back"), Some(3), Some(0)),
        "{v}"
    );
    assert_eq!(fs::read(&x).unwrap(), plain_jpeg("x"));
    assert_eq!(fs::read(&a).unwrap(), plain_jpeg("same"));
    assert_eq!(fs::read(&b).unwrap(), plain_jpeg("same"));
    assert!(
        !Path::new(&dst_x).exists() && !Path::new(&dst_a).exists(),
        "копии пакета убраны с приёмника"
    );
    // Записи доведены до `restored`, копии пакета лежат в карантине (откат ничего не удаляет).
    assert_eq!(
        q_entry(&api, &id, io::Q_DUPLICATE, &b.to_string_lossy()).2,
        "restored"
    );
    assert_eq!(
        q_entry(&api, &id, io::Q_MOVE_SOURCE, &x.to_string_lossy()).2,
        "restored"
    );
    assert_eq!(q_entry(&api, &id, io::Q_ROLLBACK, &dst_x).2, "held");
    assert_eq!(q_entry(&api, &id, io::Q_ROLLBACK, &dst_a).2, "held");
    // Повторный откат готового пакета — 409, ничего не меняется.
    let (c, _) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 409);
}

#[tokio::test]
async fn rollback_after_crash_does_not_take_its_own_quarantined_copy_for_the_replaced_file() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")), "{v}");
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("new"));
    let (op, _, _, _) = ops_db(&api, &id)[0].clone();
    // Откат убрал копию пакета в карантин и оборвался; ссылка `org_ops.quarantine_id` на заменённый файл потеряна,
    // так что искать придётся по `op_id` — а там самая новая запись как раз копия, созданная откатом.
    let sha = hash_file(&existing).unwrap().0;
    let q = QuarantineCtx {
        db: &api._node.db,
        batch_id: &id,
        op_id: Some(op),
        now: 1,
        retention_days: 30,
        reason: io::Q_ROLLBACK,
    };
    quarantine_put(&q, &t.dest, &existing, Some(&sha)).unwrap();
    exec(
        &api,
        "UPDATE org_ops SET quarantine_id=NULL WHERE op_id=?1",
        &[&op],
    );
    crash_during_rollback(&api, &id);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["rolled_back"].as_u64()),
        (Some("rolled_back"), Some(1)),
        "{v}"
    );
    assert_eq!(
        fs::read(&existing).unwrap(),
        plain_jpeg("old"),
        "вернулся заменённый файл, а не копия пакета"
    );
    let (_, qpath, state) = q_entry(&api, &id, io::Q_ROLLBACK, &existing.to_string_lossy());
    assert_eq!(state, "held");
    assert_eq!(
        fs::read(&qpath).unwrap(),
        plain_jpeg("new"),
        "копия пакета осталась в карантине"
    );
    assert_eq!(
        q_entry(&api, &id, io::Q_REPLACED, &existing.to_string_lossy()).2,
        "restored"
    );
}

#[tokio::test]
async fn rollback_is_partial_when_replaced_file_of_unfinished_operation_cannot_return() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put("one/x.jpg", &plain_jpeg("new"), utc_noon(2021, 1, 1));
    let existing = t.dest.join("Фото").join("x.jpg");
    write_file(&existing, &plain_jpeg("old"));
    set_mtime(&existing, utc_noon(2000, 1, 1));
    let mut p = t.profile("{тип}");
    p["conflict_policy"] = json!("keep_newer");
    let id = preview_id(&api, p).await;
    let (op, _, _, _) = ops_db(&api, &id)[0].clone();
    // Сбой после переноса старого файла в карантин; потом на его место кто-то положил другой файл.
    let q = QuarantineCtx {
        db: &api._node.db,
        batch_id: &id,
        op_id: Some(op),
        now: 1,
        retention_days: 30,
        reason: io::Q_REPLACED,
    };
    quarantine_put(&q, &t.dest, &existing, None).unwrap();
    write_file(&existing, b"someone else's file");
    exec(
        &api,
        "UPDATE org_ops SET state='in_progress' WHERE op_id=?1",
        &[&op],
    );
    exec(
        &api,
        "UPDATE org_batches SET state='applying' WHERE batch_id=?1",
        &[&id],
    );
    dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 1);
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["replaced_restored"].as_u64(),
            v["rollback_skipped"].as_u64()
        ),
        (Some("rollback_partial"), Some(0), Some(1)),
        "заменённый файл не вернулся — откат не полный: {v}"
    );
    assert_eq!(
        (
            v["skipped"][0]["op_id"].as_i64(),
            v["skipped"][0]["error"].as_str()
        ),
        (Some(op), Some("replaced_target_busy")),
        "{v}"
    );
    let (_, g) = api
        .call(Method::GET, &format!("/api/organizer/batches/{id}"), None)
        .await;
    assert_eq!(
        (g["state"].as_str(), g["error"].as_str()),
        (Some("rollback_partial"), Some("replaced_target_busy")),
        "{g}"
    );
    assert_eq!(
        fs::read(&existing).unwrap(),
        b"someone else's file",
        "чужой файл не тронут"
    );
    assert_eq!(held_count(&api, &id), 1);
    // Место освободили — повторный откат возвращает заменённый файл и завершается.
    fs::remove_file(&existing).unwrap();
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["replaced_restored"].as_u64()),
        (Some("rolled_back"), Some(1)),
        "{v}"
    );
    assert_eq!(fs::read(&existing).unwrap(), plain_jpeg("old"));
}

#[tokio::test]
async fn reconcile_accepts_finished_rename_even_if_file_changed_and_rehashes_target() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    let x = t.put("one/x.jpg", &plain_jpeg("x"), utc_noon(2021, 1, 1));
    let y = t.put("two/y.jpg", &plain_jpeg("y"), utc_noon(2021, 1, 2));
    let mut p = t.profile("{тип}");
    p["mode"] = json!("move");
    let id = preview_id(&api, p).await;
    let ops = ops_db(&api, &id);
    let (op_x, _, _, dst_x) = ops
        .iter()
        .find(|o| Path::new(&o.2) == x.as_path())
        .unwrap()
        .clone();
    let (op_y, _, _, dst_y) = ops
        .iter()
        .find(|o| Path::new(&o.2) == y.as_path())
        .unwrap()
        .clone();
    // Хэши предпросмотра записаны; после предпросмотра оба файла изменились (другой размер и содержимое).
    for (op, f) in [(op_x, &x), (op_y, &y)] {
        let sha = hash_file(f).unwrap().0;
        exec(
            &api,
            "UPDATE org_ops SET src_sha256=?2 WHERE op_id=?1",
            &[&op, &sha],
        );
    }
    write_file(&x, &plain_jpeg("x changed after preview"));
    write_file(&y, &plain_jpeg("y changed after preview"));
    // `x`: процесс оборвался сразу после переименования (на том же томе), до записи `done`.
    ensure_dir(Path::new(&dst_x).parent().unwrap()).unwrap();
    fs::rename(&x, &dst_x).unwrap();
    exec(
        &api,
        "UPDATE org_ops SET state='in_progress' WHERE op_id=?1",
        &[&op_x],
    );
    exec(
        &api,
        "UPDATE org_batches SET state='applying' WHERE batch_id=?1",
        &[&id],
    );
    dpp::organizer::startup_recover(&api._node.db.lock().unwrap(), 1);
    // `y` переносится обычным применением.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/resume"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (
            v["state"].as_str(),
            v["done"].as_u64(),
            v["failed"].as_u64()
        ),
        (Some("applied"), Some(2), Some(0)),
        "{v}"
    );
    let row = |op: i64| -> (String, String, String) {
        api._node
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT state, dst_sha256, warnings FROM org_ops WHERE op_id=?1",
                [op],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    };
    let (st, sha, warns) = row(op_x);
    assert_eq!(st, "done");
    assert_eq!(
        sha,
        hash_file(Path::new(&dst_x)).unwrap().0,
        "хэш приёмника пересчитан"
    );
    assert!(warns.contains("changed_since_preview"), "{warns}");
    let (st, sha, _) = row(op_y);
    assert_eq!(st, "done");
    assert_eq!(
        sha,
        hash_file(Path::new(&dst_y)).unwrap().0,
        "после переименования хэш не взят из устаревшего предпросмотра"
    );
    // Откат возможен для обоих: файлы возвращаются на место с изменённым содержимым.
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/rollback"),
            None,
        )
        .await;
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        (v["state"].as_str(), v["rolled_back"].as_u64()),
        (Some("rolled_back"), Some(2)),
        "{v}"
    );
    assert_eq!(fs::read(&x).unwrap(), plain_jpeg("x changed after preview"));
    assert_eq!(fs::read(&y).unwrap(), plain_jpeg("y changed after preview"));
    assert!(!Path::new(&dst_x).exists() && !Path::new(&dst_y).exists());
}

#[tokio::test]
async fn journal_times_are_taken_when_written_not_from_request_start() {
    let api = Api::start().await;
    let t = Tree::new();
    t.put("a.jpg", &plain_jpeg("a"), utc_noon(2020, 1, 1));
    let id = preview_id(&api, t.profile("{тип}")).await;
    let before = dpp::crypto::now_unix();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    // `now = 1`: так тесты управляют сроками карантина; время в журнале от него не зависит.
    let v = apply_with(&api._node, &id, 1, &cancel, None, &ApplyOptions::default()).unwrap();
    assert_eq!(v["state"], "applied", "{v}");
    let (finished, progress): (Option<i64>, Option<i64>) = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT finished_at, progress_at FROM org_batches WHERE batch_id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(
        finished.unwrap() >= before && progress.unwrap() >= before,
        "{finished:?} {progress:?}"
    );
    let (op_started, op_finished): (Option<i64>, Option<i64>) = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT started_at, finished_at FROM org_ops WHERE batch_id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(op_started.unwrap() >= before && op_finished.unwrap() >= before);
    let v = dpp::organizer::apply::rollback(&api._node, &id, 1).unwrap();
    assert_eq!(v["state"], "rolled_back", "{v}");
    let (batch_rb, op_rb, q_created): (Option<i64>, Option<i64>, i64) = api
        ._node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT b.rolled_back_at, o.rolled_back_at, q.created_at FROM org_batches b \
             JOIN org_ops o ON o.batch_id=b.batch_id JOIN org_quarantine q ON q.batch_id=b.batch_id WHERE b.batch_id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!(batch_rb.unwrap() >= before && op_rb.unwrap() >= before);
    assert_eq!(
        q_created, 1,
        "срок карантина считается от переданного `now`"
    );
}

#[test]
fn second_process_and_info_do_not_run_startup_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || dpp::db::NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: "owner".into(),
        local_port: 0,
        peer_port: 0,
        advertise_url: None,
    };
    let owner = dpp::db::Node::open(cfg()).unwrap();
    assert!(owner.is_owner());
    // У живого владельца идёт применение и перенос в карантин (файлов «нет нигде», корень доступен).
    let root = dir.path().join("media");
    ensure_dir(&root).unwrap();
    {
        let conn = owner.db.lock().unwrap();
        conn.execute(
            "INSERT INTO org_batches(batch_id, state, created_at) VALUES('live', 'applying', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, state, created_at, expires_at) \
             VALUES('live', ?1, ?2, ?3, 'moving', 1, 99999999999)",
            rusqlite::params![
                root.to_string_lossy(),
                root.join("a.jpg").to_string_lossy(),
                root.join(".dpp-quarantine").join("live").join("a.jpg").to_string_lossy()
            ],
        )
        .unwrap();
    }
    let states = |node: &dpp::db::Node| -> (String, String) {
        let conn = node.db.lock().unwrap();
        (
            conn.query_row(
                "SELECT state FROM org_batches WHERE batch_id='live'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
            conn.query_row(
                "SELECT state FROM org_quarantine WHERE batch_id='live'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
        )
    };
    // Второй процесс (тот же каталог, владелец жив) и подкоманда `info` разбор не запускают.
    let second = dpp::db::Node::open(cfg()).unwrap();
    assert!(!second.is_owner());
    let info = dpp::db::Node::open_with(cfg(), false).unwrap();
    assert!(!info.is_owner());
    assert_eq!(
        states(&owner),
        ("applying".to_string(), "moving".to_string()),
        "чужое живое применение не принято за оборванное"
    );
    drop(second);
    drop(info);
    drop(owner);
    // Владелец завершился (или упал): следующий запуск — владелец и разбирает.
    let next = dpp::db::Node::open(cfg()).unwrap();
    assert!(next.is_owner());
    assert_eq!(
        states(&next),
        ("paused".to_string(), "cancelled".to_string())
    );
}

#[test]
fn sync_after_restore_skips_unplugged_roots_and_fixes_available_ones() {
    let db = db();
    let tmp = tempfile::tempdir().unwrap();
    let base = io::strip_long_path(&fs::canonicalize(tmp.path()).unwrap());
    let here = base.join("here");
    ensure_dir(&here).unwrap();
    write_file(&here.join("back.jpg"), b"back");
    let gone = base.join("unplugged");
    {
        let conn = db.lock().unwrap();
        // Много записей на отключённом корне (проверяется один раз) и две на доступном.
        for i in 0..50 {
            conn.execute(
                "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, state, created_at, expires_at) \
                 VALUES('b1', ?1, ?2, ?3, 'held', 1, 99999999999)",
                rusqlite::params![
                    gone.to_string_lossy(),
                    gone.join(format!("{i}.jpg")).to_string_lossy(),
                    gone.join(".dpp-quarantine").join(format!("{i}.jpg")).to_string_lossy()
                ],
            )
            .unwrap();
        }
        for name in ["back.jpg", "lost.jpg"] {
            conn.execute(
                "INSERT INTO org_quarantine(batch_id, root, original_path, quarantine_path, state, created_at, expires_at) \
                 VALUES('b1', ?1, ?2, ?3, 'held', 1, 99999999999)",
                rusqlite::params![
                    here.to_string_lossy(),
                    here.join(name).to_string_lossy(),
                    here.join(".dpp-quarantine").join(name).to_string_lossy()
                ],
            )
            .unwrap();
        }
    }
    assert_eq!(io::quarantine_sync_after_restore(&db.lock().unwrap(), 7), 2);
    let count = |state: &str| -> i64 {
        db.lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM org_quarantine WHERE state=?1",
                [state],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(
        (count("held"), count("restored"), count("purged")),
        (50, 1, 1)
    );
}

#[cfg(windows)]
#[tokio::test]
async fn remap_follows_cyrillic_folder_spelled_in_other_case() {
    use reqwest::Method;
    let api = Api::start().await;
    let t = Tree::new();
    t.put(
        "Фото Лето/море.jpg",
        &plain_jpeg("sea"),
        utc_noon(2021, 7, 1),
    );
    let mut p = t.profile("{год}");
    p["mode"] = json!("move");
    let id = preview_id(&api, p).await;
    let (_, _, src, dst) = ops_db(&api, &id)[0].clone();
    // Медиатека знает файл под тем же путём, но кириллица в другом регистре (SQLite `LIKE` такое не сравнивает).
    let spelled = src
        .replace("Фото Лето", "фото лето")
        .replace("море.jpg", "МОРЕ.jpg");
    assert_ne!(spelled, src);
    let old_id = dpp::organizer::remap::media_id_for_path(&spelled);
    exec(
        &api,
        "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, 'm', ?2, 'image', 1, 0, '2026-01-01T00:00:00Z')",
        &[&old_id, &spelled],
    );
    exec(
        &api,
        "INSERT INTO media_favorites(media_id, created_at) VALUES(?1, '2026-01-01T00:00:00Z')",
        &[&old_id],
    );
    let (c, v) = api
        .call(
            Method::POST,
            &format!("/api/organizer/batches/{id}/apply"),
            None,
        )
        .await;
    assert_eq!((c, v["state"].clone()), (200, json!("applied")), "{v}");
    let new_id = dpp::organizer::remap::media_id_for_path(&dst);
    assert_eq!(
        col1(&api, "SELECT id FROM local_media WHERE path=?1", &dst),
        vec![new_id.clone()]
    );
    assert!(col1(&api, "SELECT id FROM local_media WHERE path=?1", &spelled).is_empty());
    assert_eq!(
        col0(&api, "SELECT media_id FROM media_favorites"),
        vec![new_id]
    );
}

#[tokio::test]
async fn quarantine_routes_answer_409_while_database_is_being_restored() {
    use reqwest::Method;
    let api = Api::start().await;
    let busy =
        dpp::organizer::api::try_begin(&api._node.data_dir, dpp::organizer::api::Job::DbRestore)
            .unwrap();
    let (c, v) = api
        .call(Method::POST, "/api/organizer/quarantine/purge", None)
        .await;
    assert_eq!(c, 409, "{v}");
    let (c, v) = api
        .call(Method::POST, "/api/organizer/quarantine/1/restore", None)
        .await;
    assert_eq!(c, 409, "{v}");
    drop(busy);
    let (c, v) = api
        .call(Method::POST, "/api/organizer/quarantine/purge", None)
        .await;
    assert_eq!((c, v["purged"].clone()), (200, json!(0)), "{v}");
}
