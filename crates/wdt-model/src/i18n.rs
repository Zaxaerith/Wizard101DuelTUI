// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct I18nCatalogData {
    pub schema_version: u8,
    pub locales: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I18nCatalog {
    pub locales: BTreeMap<String, BTreeMap<String, String>>,
}

impl I18nCatalog {
    pub fn embedded() -> Self {
        let d: I18nCatalogData =
            serde_json::from_str(include_str!("../../../assets/i18n/i18n.v1.json"))
                .expect("valid embedded i18n data");
        Self { locales: d.locales }
    }

    pub fn t<'a>(&'a self, lang: &str, key: &'a str) -> &'a str {
        self.locales
            .get(lang)
            .and_then(|table| table.get(key))
            .or_else(|| self.locales.get("zh-CN").and_then(|table| table.get(key)))
            .or_else(|| self.locales.get("en").and_then(|table| table.get(key)))
            .map(String::as_str)
            .unwrap_or(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_falls_back_through_zh_cn_en_and_key() {
        let catalog = I18nCatalog::embedded();
        assert_eq!(
            catalog.t("en", "spell.item_fire_prism_charm"),
            "Fire Prism Charm"
        );
        assert_eq!(
            catalog.t("en", "spell.item_minion_aid_charm"),
            "Minion Aid Charm"
        );
        assert_eq!(
            catalog.t("fr", "world.wizard_city"),
            catalog.t("zh-CN", "world.wizard_city")
        );
        assert_eq!(catalog.t("en", "nonexistent.key"), "nonexistent.key");
    }
}
