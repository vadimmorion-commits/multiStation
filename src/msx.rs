//! Порталы Media Station X в «Кинотеатре»: пользователь сохраняет свой адрес (как на телевизоре), а запуск идёт
//! через стороннюю веб-версию MSX в отдельном окне без доступа к узлу.
//!
//! Адрес запрашивается только по нажатию «Смотреть», только по https и только на публичные серверы (в том числе после
//! переадресаций). Адрес и ответ сервера не попадают в ошибки и журналы: в них могут быть ключи доступа.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, State};
use axum::Json;
use reqwest::Url;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

const WEB_APP: &str = "https://msx.benzac.de/";
const MAX_BYTES: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Deserialize)]
pub struct LaunchBody {
    /// Открыть своим окном на этом компьютере (иначе вернуть адрес интерфейсу).
    #[serde(default)]
    window: bool,
}

fn not_portal() -> AppError {
    AppError::bad_request("the address is not a Media Station X portal").with_code("video_not_msx")
}

fn unreachable_portal() -> AppError {
    AppError::bad_request("the portal did not answer").with_code("video_msx_unreachable")
}

pub(crate) fn public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => crate::reach::is_public_v4(&v4),
        // Только глобальные адреса 2000::/3: всё остальное — своя сеть или служебное.
        IpAddr::V6(v6) => (v6.segments()[0] & 0xe000) == 0x2000,
    }
}

/// Адреса сервера; отказ, если хотя бы один из них не публичный.
async fn public_addrs(url: &Url) -> AppResult<Vec<SocketAddr>> {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(not_portal());
    }
    let host = url.host_str().ok_or_else(not_portal)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> =
        tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| unreachable_portal())?
            .map_err(|_| unreachable_portal())?
            .collect();
    if addrs.is_empty() || !addrs.iter().all(|a| public_ip(a.ip())) {
        return Err(not_portal());
    }
    Ok(addrs)
}

async fn fetch_json(mut url: Url) -> AppResult<Value> {
    for _ in 0..=MAX_REDIRECTS {
        let addrs = public_addrs(&url).await?;
        // Соединение идёт ровно по проверенным адресам: прокси и повторный DNS не участвуют.
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(url.host_str().unwrap_or_default(), &addrs)
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| AppError::internal("portal client"))?;
        let mut resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| unreachable_portal())?;
        if resp.status().is_redirection() {
            let next = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok())
                .ok_or_else(unreachable_portal)?;
            url = next;
            continue;
        }
        if !resp.status().is_success() {
            return Err(not_portal());
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| unreachable_portal())? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BYTES {
                return Err(not_portal());
            }
        }
        let text = String::from_utf8_lossy(&body);
        return serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| not_portal());
    }
    Err(unreachable_portal())
}

/// Ссылка веб-версии MSX для параметра запуска вида `menu:https://…` или `content:https://…`.
fn web_link(parameter: &str) -> Option<String> {
    let (kind, target) = parameter.split_once(':')?;
    if !matches!(kind, "menu" | "content")
        || parameter
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let url = Url::parse(target).ok()?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return None;
    }
    // Двоеточия и косые черты веб-версия ждёт как есть; кодируется только то, что разорвало бы параметр.
    let safe = parameter
        .replace('%', "%25")
        .replace('&', "%26")
        .replace('#', "%23")
        .replace('+', "%2B");
    Some(format!("{WEB_APP}?start={safe}"))
}

/// Что запросить по сохранённому адресу: сам домен — его `/msx/start.json`, файл `.json` — его самого.
fn config_url(url: &Url) -> Option<Url> {
    if url.path() == "/" && url.query().is_none() {
        return url.join("/msx/start.json").ok();
    }
    url.path()
        .to_ascii_lowercase()
        .ends_with(".json")
        .then(|| url.clone())
}

/// Ссылка запуска по содержимому настроечного файла или меню.
fn link_from_config(config: &Url, body: &Value) -> Option<String> {
    if let Some(parameter) = body.get("parameter").and_then(Value::as_str) {
        return web_link(parameter.trim());
    }
    if body.get("menu").is_some() {
        return web_link(&format!("menu:{config}"));
    }
    None
}

async fn resolve(address: &str) -> AppResult<String> {
    let mut url = Url::parse(address).map_err(|_| not_portal())?;
    // Готовая ссылка веб-версии открывается как есть.
    if url.scheme() == "https" && url.host_str() == Some("msx.benzac.de") {
        return Ok(url.to_string());
    }
    // Как на телевизоре: адрес без схемы или с http — пробуем https.
    if url.scheme() == "http" {
        url.set_scheme("https").map_err(|_| not_portal())?;
    }
    let config = config_url(&url).ok_or_else(not_portal)?;
    let body = fetch_json(config.clone()).await?;
    link_from_config(&config, &body).ok_or_else(not_portal)
}

pub async fn launch(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Json(body): Json<LaunchBody>,
) -> AppResult<Json<Value>> {
    let address: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT url FROM video_sources WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("source not found"))?
    };
    let url = resolve(&address).await?;
    let opened = body.window
        && cfg!(windows)
        && crate::desktop::open_portal_window(&url, &node.data_dir.join("portal-profile"));
    Ok(Json(json!({ "url": url, "opened": opened })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn builds_the_web_link_only_from_https_start_parameters() {
        assert_eq!(
            web_link("menu:https://example.com/msx/menu.json").unwrap(),
            "https://msx.benzac.de/?start=menu:https://example.com/msx/menu.json"
        );
        assert_eq!(
            web_link("content:https://example.com/c.json?a=1&b=2").unwrap(),
            "https://msx.benzac.de/?start=content:https://example.com/c.json?a=1%26b=2"
        );
        for bad in [
            "menu:http://example.com/menu.json",
            "menu:javascript:alert(1)",
            "video:https://example.com/a.mp4",
            "menu:https://example.com/a b",
            "https://example.com/menu.json",
        ] {
            assert!(web_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_start_and_menu_files() {
        assert_eq!(
            config_url(&url("https://example.com")).unwrap().as_str(),
            "https://example.com/msx/start.json"
        );
        assert!(config_url(&url("https://example.com/page.html")).is_none());
        let at = url("https://example.com/menu.json");
        assert_eq!(
            link_from_config(&at, &json!({"menu": []})).unwrap(),
            "https://msx.benzac.de/?start=menu:https://example.com/menu.json"
        );
        assert!(link_from_config(&at, &json!({"name": "x"})).is_none());
    }

    #[tokio::test]
    async fn refuses_addresses_of_the_own_network() {
        for bad in [
            "https://127.0.0.1/a.json",
            "https://localhost/a.json",
            "https://192.168.1.1/a.json",
            "https://10.0.0.1/a.json",
            "https://169.254.169.254/a.json",
            "https://[::1]/a.json",
            "https://[fe80::1]/a.json",
            "https://[::ffff:127.0.0.1]/a.json",
            "http://8.8.8.8/a.json",
            "https://user:pw@8.8.8.8/a.json",
        ] {
            assert!(public_addrs(&url(bad)).await.is_err(), "{bad}");
        }
        assert!(public_addrs(&url("https://8.8.8.8/a.json")).await.is_ok());
    }
}
