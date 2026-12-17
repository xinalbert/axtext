use super::key_bindings::Shortcut;
use egui::{os::OperatingSystem, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, ffi::OsString, path::Path};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(try_from = "Vec<Definition>", into = "Vec<Definition>")]
pub(crate) struct Commands(Vec<Definition>);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extensions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcut: Option<String>,
    #[serde(skip)]
    pub binding: Option<Shortcut>,
}

impl Commands {
    pub fn iter(&self) -> impl Iterator<Item = &Definition> {
        self.0.iter()
    }

    pub fn get(&self, name: &str) -> Option<&Definition> {
        self.iter().find(|definition| definition.name == name)
    }

    pub fn for_key(&self, key: Key, modifiers: Modifiers, mac: bool) -> Option<&Definition> {
        let os = if mac {
            OperatingSystem::Mac
        } else {
            OperatingSystem::Windows
        };
        let key = Shortcut::capture(key, modifiers, os).ok()?;
        self.iter()
            .find(|definition| definition.binding == Some(key))
    }
}

impl Definition {
    pub fn matches_file(&self, file: Option<&Path>) -> bool {
        self.extensions.is_empty()
            || file
                .and_then(Path::extension)
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    self.extensions
                        .iter()
                        .any(|wanted| wanted.trim_start_matches('.').eq_ignore_ascii_case(ext))
                })
    }
}

impl TryFrom<Vec<Definition>> for Commands {
    type Error = String;

    fn try_from(mut definitions: Vec<Definition>) -> Result<Self, Self::Error> {
        let mut names = HashSet::new();
        let mut shortcuts = HashSet::new();
        for definition in &mut definitions {
            let name = definition.name.trim();
            let program = Path::new(&definition.command);
            if name.is_empty()
                || name.chars().any(char::is_control)
                || !names.insert(name.to_lowercase())
            {
                return Err(format!(
                    "invalid or duplicate external command name {name:?}"
                ));
            }
            if definition.command.trim().is_empty()
                || definition.command.contains('\0')
                || !(program.is_absolute()
                    || program
                        .file_name()
                        .is_some_and(|file| file == program.as_os_str()))
            {
                return Err(format!(
                    "{name}: expected an executable name or absolute path"
                ));
            }
            #[cfg(windows)]
            if program
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd")
                })
            {
                return Err(format!("{name}: specify a Windows executable"));
            }
            for value in definition.args.iter().chain(definition.cwd.iter()) {
                if value.contains('\0') {
                    return Err(format!(
                        "{name}: arguments and working directory cannot contain NUL"
                    ));
                }
                expand(value, |_| Some(Path::new("")))
                    .map_err(|token| format!("{name}: invalid placeholder {token:?}"))?;
            }
            if definition
                .cwd
                .as_deref()
                .is_some_and(|cwd| cwd.trim().is_empty())
            {
                return Err(format!("{name}: working directory cannot be empty"));
            }
            definition.name = name.to_owned();
            if let Some(text) = &definition.shortcut {
                let normalized = text
                    .strip_prefix("Ctrl+")
                    .or_else(|| text.strip_prefix("Cmd+"))
                    .map(|rest| format!("Primary+{rest}"));
                let shortcut =
                    Shortcut::parse(normalized.as_deref().unwrap_or(text)).map_err(|_| {
                        format!("{}: invalid or reserved shortcut {text:?}", definition.name)
                    })?;
                if !shortcuts.insert(shortcut) {
                    return Err(format!("{}: duplicate shortcut {text:?}", definition.name));
                }
                definition.binding = Some(shortcut);
            }
        }
        Ok(Self(definitions))
    }
}

impl From<Commands> for Vec<Definition> {
    fn from(commands: Commands) -> Self {
        commands.0
    }
}

/// Expand paths into an OS string so substitution preserves both argument
/// boundaries and file names that are not valid UTF-8.
pub(crate) fn expand<'a>(
    value: &str,
    path: impl Fn(&str) -> Option<&'a Path>,
) -> Result<OsString, String> {
    let mut result = OsString::new();
    let mut rest = value;
    while let Some((prefix, suffix)) = rest.split_once("${") {
        result.push(prefix);
        let (token, tail) = suffix.split_once('}').ok_or_else(|| suffix.to_owned())?;
        if !matches!(token, "file" | "file_dir" | "project_dir") {
            return Err(token.to_owned());
        }
        result.push(path(token).ok_or_else(|| token.to_owned())?);
        rest = tail;
    }
    result.push(rest);
    Ok(result)
}
