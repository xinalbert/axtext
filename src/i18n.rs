//! Fluent resources for application UI. Document text does not pass through this module.

use std::borrow::Cow;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use serde::{Deserialize, Serialize};

type Bundle = FluentBundle<FluentResource>;

// Each row supplies the preference variant, stored tag, and Fluent display name.
macro_rules! register_locales {
    ($($name:ident, $tag:literal, $label:literal;)+) => {
        #[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
        pub enum Language {
            $(#[serde(rename = $tag)] $name,)+
            #[default]
            #[serde(rename = "system", other)]
            System,
        }

        impl Language {
            pub const CHOICES: &'static [Self] = &[Self::System, $(Self::$name,)+];

            pub fn tag(self) -> &'static str {
                match self {
                    Self::System => "system",
                    $(Self::$name => $tag,)+
                }
            }

            pub fn label(self) -> &'static str {
                match self {
                    Self::System => "language-system",
                    $(Self::$name => $label,)+
                }
            }

            pub fn resolve(self) -> Locale {
                match self {
                    Self::System => choose_system_locale(sys_locale::get_locales()),
                    $(Self::$name => Locale::$name,)+
                }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Locale {
            $($name,)+
        }

        impl Locale {
            const REGISTERED: &'static [(Self, &'static str)] = &[$((Self::$name, $tag),)+];

            pub(crate) fn tag(self) -> &'static str {
                match self {
                    $(Self::$name => $tag,)+
                }
            }

            fn bundle(self) -> &'static Bundle {
                match self {
                    $(Self::$name => {
                        static BUNDLE: OnceLock<Bundle> = OnceLock::new();
                        BUNDLE.get_or_init(|| {
                            load_bundle($tag, include_str!(concat!("../locales/", $tag, ".ftl")))
                        })
                    })+
                }
            }
        }
    };
}

register_locales! {
    English, "en-US", "language-en-us";
    SimplifiedChinese, "zh-CN", "language-zh-cn";
}

fn choose_system_locale<T: AsRef<str>>(locales: impl IntoIterator<Item = T>) -> Locale {
    locales
        .into_iter()
        .find_map(|tag| {
            let normalized = tag.as_ref().replace('_', "-").to_ascii_lowercase();
            if let Some(&(locale, _)) = Locale::REGISTERED
                .iter()
                .find(|(_, supported)| supported.eq_ignore_ascii_case(&normalized))
            {
                return Some(locale);
            }
            let mut parts = normalized.split(['-', '.', '@']);
            let language = parts.next()?;
            if language == "zh" && parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo")) {
                return None;
            }
            Locale::REGISTERED.iter().find_map(|&(locale, tag)| {
                (tag.split('-').next() == Some(language)).then_some(locale)
            })
        })
        .unwrap_or(Locale::English)
}

impl Locale {
    pub fn text(self, id: &str) -> Cow<'_, str> {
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

    fn translate<'a>(self, id: &'a str, args: Option<&FluentArgs<'_>>) -> Cow<'a, str> {
        self.lookup(id, args)
            .or_else(|| Locale::English.lookup(id, args))
            .unwrap_or(Cow::Borrowed(id))
    }

    fn lookup(self, id: &str, args: Option<&FluentArgs<'_>>) -> Option<Cow<'static, str>> {
        let bundle = self.bundle();
        let pattern = bundle.get_message(id)?.value()?;
        let mut errors = Vec::new();
        let value = bundle.format_pattern(pattern, args, &mut errors);
        errors.is_empty().then_some(value)
    }
}

fn load_bundle(tag: &str, source: &str) -> Bundle {
    let resource =
        FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, errors)| {
            eprintln!("Fluent resource {tag}: {errors:?}");
            resource
        });
    let mut bundle = FluentBundle::new_concurrent(vec![tag.parse().expect("valid locale tag")]);
    if let Err(errors) = bundle.add_resource(resource) {
        eprintln!("Fluent resource {tag}: {errors:?}");
    }
    bundle.set_use_isolating(false);
    bundle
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
            choose_system_locale(["zh-Hant-HK", "zh_CN.UTF-8@hant", "de-DE"]),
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
    fn settings_message_ids_exist_in_english_and_simplified_chinese() {
        use crate::prefs::form::GROUPS;
        use crate::theme::Palette;

        let mut palette = Palette::preset("Default");
        let colors = palette.colors();
        let mut ids: Vec<&str> = colors.iter().map(|(_, id, _)| *id).collect();
        for group in GROUPS.iter() {
            ids.push(&group.title);
            for rule in &group.settings {
                ids.push(&rule.title);
                ids.extend(rule.description.as_deref());
                ids.extend(
                    rule.choices
                        .iter()
                        .filter_map(|choice| choice.label.as_deref()),
                );
            }
        }
        for id in ids {
            for locale in [Locale::English, Locale::SimplifiedChinese] {
                assert!(locale.lookup(id, None).is_some(), "{id} in {locale:?}");
            }
        }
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
