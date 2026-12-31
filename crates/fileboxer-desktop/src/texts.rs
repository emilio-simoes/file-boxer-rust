//! The texts of the application, in every language.

use std::{cell::Cell, collections::HashMap, fmt::Display, sync::OnceLock};

use serde::{Deserialize, Serialize};

/// A language that the application has texts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// British English.
    #[default]
    #[serde(rename = "en-GB")]
    English,
    /// European Portuguese.
    #[serde(rename = "pt-PT")]
    Portuguese,
    /// French.
    #[serde(rename = "fr-FR")]
    French,
    /// Spanish.
    #[serde(rename = "es-ES")]
    Spanish,
}

impl Language {
    /// Every language, in the order that the options show them.
    pub const ALL: [Self; 4] = [Self::English, Self::Portuguese, Self::French, Self::Spanish];

    /// The code of the language and region.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en-GB",
            Self::Portuguese => "pt-PT",
            Self::French => "fr-FR",
            Self::Spanish => "es-ES",
        }
    }

    /// The name of the language, in itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English (United Kingdom)",
            Self::Portuguese => "Português (Portugal)",
            Self::French => "Français (France)",
            Self::Spanish => "Español (España)",
        }
    }

    /// The nearest language to a code such as `pt_BR`.
    pub fn nearest(code: &str) -> Self {
        let wanted = code.split(['-', '_', '.']).next().unwrap_or_default();
        Self::ALL.into_iter().find(|language| language.code()[..2].eq_ignore_ascii_case(wanted)).unwrap_or_default()
    }

    /// The nearest language to the one of the operating system.
    pub fn of_system() -> Self {
        sys_locale::get_locale().map(|code| Self::nearest(&code)).unwrap_or_default()
    }

    /// Every text, by its key.
    pub fn texts(self) -> &'static HashMap<String, String> {
        static TEXTS: [OnceLock<HashMap<String, String>>; 4] = [const { OnceLock::new() }; 4];
        TEXTS[self as usize].get_or_init(|| {
            let json = match self {
                Self::English => include_str!("texts/en.json"),
                Self::Portuguese => include_str!("texts/pt.json"),
                Self::French => include_str!("texts/fr.json"),
                Self::Spanish => include_str!("texts/es.json"),
            };
            serde_json::from_str(json).expect("the texts are valid")
        })
    }
}

thread_local! {
    // Only the thread of the interface needs texts, and tests run in many threads.
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

/// The language in use.
pub fn language() -> Language {
    CURRENT.get()
}

/// Changes the language in use. Without one, it follows the operating system.
pub fn set_language(language: Option<Language>) {
    CURRENT.set(language.unwrap_or_else(Language::of_system));
}

/// The text with a key, in the current language.
pub fn tr(key: &'static str) -> &'static str {
    language().texts().get(key).map_or(key, String::as_str)
}

/// The text with a key, with `{0}`, `{1}`... replaced with values.
pub fn tr_with(key: &'static str, values: &[&dyn Display]) -> String {
    let mut result = String::new();
    let mut rest = tr(key);
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("the text closes its braces");
        result.push_str(&rest[..start]);
        let index: usize = rest[start + 1..end].parse().expect("the braces hold a number");
        result.push_str(&values[index].to_string());
        rest = &rest[end + 1..];
    }
    result + rest
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{').skip(1).filter_map(|part| part.split('}').next()).collect()
    }

    #[test]
    fn every_language_has_every_text() {
        let english = Language::English.texts();
        for language in Language::ALL {
            let texts = language.texts();
            assert_eq!(texts.keys().collect::<BTreeSet<_>>(), english.keys().collect::<BTreeSet<_>>(), "{language:?}");
            for (key, text) in texts {
                assert!(!text.trim().is_empty(), "{language:?} {key}");
                assert_eq!(placeholders(text), placeholders(&english[key]), "{language:?} {key}");
            }
        }
    }

    #[test]
    fn every_text_in_the_code_exists_and_none_is_left_over() {
        fn read(folder: &Path, code: &mut String) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    read(&path, code);
                } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("texts.rs") {
                    code.push_str(&fs::read_to_string(path).unwrap());
                }
            }
        }
        let mut code = String::new();
        read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);

        for key in Language::English.texts().keys() {
            assert!(code.contains(&format!("\"{key}\"")), "The text '{key}' is not used.");
        }
        for start in ["tr(\"", "tr_with(\"", "tr_with(\n"] {
            for part in code.split(start).skip(1) {
                let key = part.trim_start_matches([' ', '"']).split('"').next().unwrap();
                assert!(Language::English.texts().contains_key(key), "The text '{key}' does not exist.");
            }
        }
    }

    #[test]
    fn the_nearest_language_is_chosen() {
        for (wanted, expected) in [
            ("pt-PT", Language::Portuguese),
            ("pt_BR.UTF-8", Language::Portuguese),
            ("fr", Language::French),
            ("es-MX", Language::Spanish),
            ("en-US", Language::English),
            ("de-DE", Language::English),
            ("C", Language::English),
        ] {
            assert_eq!(Language::nearest(wanted), expected, "{wanted}");
        }
    }

    #[test]
    fn values_are_put_in_the_texts() {
        assert_eq!(tr_with("SpaceStatus", &[&"1 GB", &"2 GB"]), "1 GB free of 2 GB");
        set_language(Some(Language::French));
        assert_eq!(tr("Yes"), "Oui");
    }
}
