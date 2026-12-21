//! Fluent resources for application UI. Document text does not pass through this module.

use std::borrow::Cow;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub enum Language {
    #[serde(rename = "en-US")]
    English,
    #[serde(rename = "zh-CN")]
    SimplifiedChinese,
    #[default]
    #[serde(rename = "system", other)]
    System,
}

impl Language {
    pub const CHOICES: [Self; 3] = [Self::System, Self::English, Self::SimplifiedChinese];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "language-system",
            Self::English => "language-en-us",
            Self::SimplifiedChinese => "language-zh-cn",
        }
    }

    pub fn resolve(self) -> Locale {
        match self {
            Self::System => choose_system_locale(sys_locale::get_locales()),
            Self::English => Locale::English,
            Self::SimplifiedChinese => Locale::SimplifiedChinese,
        }
    }
}

fn choose_system_locale<T: AsRef<str>>(locales: impl IntoIterator<Item = T>) -> Locale {
    locales
        .into_iter()
        .find_map(|tag| {
            let normalized = tag.as_ref().to_ascii_lowercase();
            let mut parts = normalized.split(['-', '_', '.', '@']);
            match parts.next()? {
                "en" => Some(Locale::English),
                "zh" => {
                    let traditional = parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo"));
                    (!traditional).then_some(Locale::SimplifiedChinese)
                }
                _ => None,
            }
        })
        .unwrap_or(Locale::English)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    English,
    SimplifiedChinese,
}

impl Locale {
    pub fn text(self, id: &'static str) -> Cow<'static, str> {
        self.translate(id, None)
    }

    pub fn with<'a>(
        self,
        id: &'static str,
        args: impl IntoIterator<Item = (&'a str, FluentValue<'a>)>,
    ) -> Cow<'static, str> {
        let args: FluentArgs<'_> = args.into_iter().collect();
        self.translate(id, Some(&args))
    }

    fn translate(self, id: &'static str, args: Option<&FluentArgs<'_>>) -> Cow<'static, str> {
        self.lookup(id, args)
            .or_else(|| Locale::English.lookup(id, args))
            .unwrap_or(Cow::Borrowed(id))
    }

    fn lookup(self, id: &str, args: Option<&FluentArgs<'_>>) -> Option<Cow<'static, str>> {
        type Bundle = FluentBundle<FluentResource>;
        static ENGLISH: OnceLock<Bundle> = OnceLock::new();
        static CHINESE: OnceLock<Bundle> = OnceLock::new();
        let (slot, tag, source) = match self {
            Self::English => (&ENGLISH, "en-US", include_str!("../locales/en-US.ftl")),
            Self::SimplifiedChinese => (&CHINESE, "zh-CN", include_str!("../locales/zh-CN.ftl")),
        };
        let bundle = slot.get_or_init(|| {
            let resource =
                FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, errors)| {
                    eprintln!("Fluent resource {tag}: {errors:?}");
                    resource
                });
            let mut bundle =
                FluentBundle::new_concurrent(vec![tag.parse().expect("valid locale tag")]);
            if let Err(errors) = bundle.add_resource(resource) {
                eprintln!("Fluent resource {tag}: {errors:?}");
            }
            bundle.set_use_isolating(false);
            bundle
        });
        let pattern = bundle.get_message(id)?.value()?;
        let mut errors = Vec::new();
        let value = bundle.format_pattern(pattern, args, &mut errors);
        errors.is_empty().then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_locale_uses_the_first_supported_preference() {
        assert_eq!(
            choose_system_locale(["ja-JP", "zh_Hans_CN.UTF-8", "en-US"]),
            Locale::SimplifiedChinese
        );
        assert_eq!(choose_system_locale(["en-GB", "zh-CN"]), Locale::English);
        assert_eq!(
            choose_system_locale(["zh-Hant-HK", "de-DE"]),
            Locale::English
        );
        assert_eq!(
            Language::SimplifiedChinese.resolve(),
            Locale::SimplifiedChinese
        );
    }

    #[test]
    fn missing_translation_falls_back_to_english() {
        assert!(Locale::SimplifiedChinese.lookup("app-name", None).is_none());
        assert_eq!(Locale::SimplifiedChinese.text("app-name"), "axtext");
        assert_eq!(
            Locale::English.with("find-count", [("total", 1.into())]),
            "1 match"
        );
    }

    #[test]
    fn native_and_window_menu_ids_exist_in_both_languages() {
        use crate::menu::{commands, label, Entry, GROUPS};

        for (id, entries) in GROUPS {
            for locale in [Locale::English, Locale::SimplifiedChinese] {
                assert!(locale.lookup(id, None).is_some(), "{id} in {locale:?}");
                for entry in *entries {
                    if let Entry::Submenu(id, _) = entry {
                        assert!(locale.lookup(id, None).is_some(), "{id} in {locale:?}");
                    }
                }
                for cmd in commands(entries) {
                    let id = label(cmd);
                    assert!(locale.lookup(id, None).is_some(), "{id} in {locale:?}");
                }
            }
        }
    }
}
