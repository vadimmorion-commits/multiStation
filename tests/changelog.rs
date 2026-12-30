//! «Что нового» обязано начинаться с текущей версии: иначе выпуск выйдет без описания.

#[test]
fn whats_new_starts_with_current_version() {
    let text = include_str!("../web/src/data/changelog.ts");
    let first = text
        .split("version: '")
        .nth(1)
        .and_then(|rest| rest.split('\'').next());
    assert_eq!(first, Some(env!("CARGO_PKG_VERSION")));
}
