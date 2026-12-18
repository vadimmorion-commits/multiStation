//! Костяк рекламного модуля.
//!
//! В сборку ядра не входит и не выводится в интерфейсе. Фиксирует контракт:
//! кампании, слоты, показы/клики и интерфейс провайдера, совместимый с
//! `dpp::integrations::AdProvider`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Campaign {
    pub id: String,
    pub title: String,
    /// Слот: `banner`, `interstitial`, `feed`.
    pub slot: String,
    pub country: Option<String>,
    pub active: bool,
    pub weight: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdStats {
    pub impressions: u64,
    pub clicks: u64,
    /// Разбивка по дням: `YYYY-MM-DD -> (impressions, clicks)`.
    pub daily: BTreeMap<String, (u64, u64)>,
}

impl AdStats {
    pub fn record(&mut self, day: &str, kind: AdEventKind) {
        let entry = self.daily.entry(day.to_string()).or_default();
        match kind {
            AdEventKind::Impression => {
                self.impressions += 1;
                entry.0 += 1;
            }
            AdEventKind::Click => {
                self.clicks += 1;
                entry.1 += 1;
            }
        }
    }

    pub fn ctr(&self) -> f64 {
        if self.impressions == 0 {
            0.0
        } else {
            self.clicks as f64 / self.impressions as f64
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdEventKind {
    Impression,
    Click,
}

/// Реализация этого трейта подключается к ядру через `dpp::integrations::AdProvider`.
pub trait AdProvider: Send + Sync {
    fn name(&self) -> &str;
    /// Возвращает кампанию для слота; не имеет доступа к личным данным.
    fn pick(&self, slot: &str, country: Option<&str>) -> Option<Campaign>;
    /// Учитывает показ или клик (обезличенно).
    fn record(&self, campaign_id: &str, day: &str, kind: AdEventKind);
}

/// Заглушка, пока реклама не выводится: всегда `None`, статистика копится локально.
/// Внутренняя изменяемость — через `Mutex` (трейт требует `&self`).
#[derive(Default)]
pub struct SkeletonProvider {
    pub campaigns: std::sync::Mutex<Vec<Campaign>>,
    pub stats: std::sync::Mutex<BTreeMap<String, AdStats>>,
}

impl AdProvider for SkeletonProvider {
    fn name(&self) -> &str {
        "skeleton"
    }

    fn pick(&self, slot: &str, country: Option<&str>) -> Option<Campaign> {
        let campaigns = self.campaigns.lock().expect("campaigns lock");
        campaigns.iter().find(|c| {
            c.active
                && c.slot == slot
                && (c.country.is_none() || c.country.as_deref() == country)
        }).cloned()
    }

    fn record(&self, campaign_id: &str, day: &str, kind: AdEventKind) {
        let mut stats = self.stats.lock().expect("stats lock");
        stats
            .entry(campaign_id.to_string())
            .or_default()
            .record(day, kind);
    }
}
