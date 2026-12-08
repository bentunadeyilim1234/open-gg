//! Interface language for engine and window: English source strings, Turkish catalog (`assets/i18n/tr.po`).
use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering};

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale { English, Turkish }

impl fastframe_i18n::Locale for Locale {
    fn catalog(self) -> Option<&'static dyn fastframe_i18n::Translator> {
        match self { Self::English => None, Self::Turkish => Some(&tr::Translator) }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// `setting` is AppSettings::language: "tr", "en" or "system".
pub fn set_language(setting: &str) {
    let l = match setting {
        "tr" => Locale::Turkish,
        "en" => Locale::English,
        _ => fastframe_i18n::detect(|t| (t.language == "tr").then_some(Locale::Turkish)).unwrap_or(Locale::English),
    };
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn current() -> Locale { if CURRENT.load(Ordering::Relaxed) == 1 { Locale::Turkish } else { Locale::English } }

/// Translates an English source string into the current language.
pub fn t(s: &'static str) -> Cow<'static, str> { fastframe_i18n::gettext(current(), s) }

#[cfg(test)]
mod tests {
    #[test]
    fn turkish_catalog_translates() {
        super::set_language("tr");
        assert_eq!(super::t("Quit"), "Çıkış");
        super::set_language("en");
        assert_eq!(super::t("Quit"), "Quit");
    }
}
