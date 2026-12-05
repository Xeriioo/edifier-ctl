//! User-facing language: French when the system's messages locale is French, English otherwise.
//!
//! Texts are written as French/English pairs where they are used, so neither language can be
//! forgotten: [`tr`] for fixed text, [`trf!`](crate::trf) for formatted text.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    French,
    English,
}

/// The language of user-facing text, read once from the environment.
pub fn lang() -> Lang {
    static LANG: OnceLock<Lang> = OnceLock::new();
    *LANG.get_or_init(|| from_env(|name| std::env::var(name).ok()))
}

/// Follows the POSIX precedence for messages: `LC_ALL`, then `LC_MESSAGES`, then `LANG`.
fn from_env(var: impl Fn(&str) -> Option<String>) -> Lang {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().filter_map(var).find(|v| !v.is_empty());
    match locale {
        Some(l) if l.starts_with("fr") => Lang::French,
        _ => Lang::English,
    }
}

/// Picks the text for the current language.
pub fn tr(french: &'static str, english: &'static str) -> &'static str {
    match lang() {
        Lang::French => french,
        Lang::English => english,
    }
}

/// `format!` with a French and an English template: `trf!("{n} appareils", "{n} devices")`.
#[macro_export]
macro_rules! trf {
    ($french:literal, $english:literal $(, $arg:expr)* $(,)?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::French => format!($french $(, $arg)*),
            $crate::i18n::Lang::English => format!($english $(, $arg)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::{Lang, from_env};

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn messages_locale_wins_over_lang() {
        assert_eq!(from_env(env(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "fr_FR.UTF-8")])), Lang::French);
        assert_eq!(from_env(env(&[("LANG", "fr_FR.UTF-8"), ("LC_ALL", "C")])), Lang::English);
        assert_eq!(from_env(env(&[("LANG", "fr_FR.UTF-8"), ("LC_ALL", "")])), Lang::French);
    }

    #[test]
    fn anything_but_french_is_english() {
        assert_eq!(from_env(env(&[("LANG", "de_DE.UTF-8")])), Lang::English);
        assert_eq!(from_env(env(&[])), Lang::English);
    }
}
