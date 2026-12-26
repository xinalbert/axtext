use super::{edit_command, ex, COMMANDS, EX_COMMANDS};
use crate::i18n::Locale;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

mod load;
mod script;
pub(super) use load::LoadResult;
pub(super) use script::{PluginOutput, RunResult};
pub(super) use script::Command;

struct BundledCommand {
    id: &'static str,
    name: &'static str,
    label: &'static str,
    help: &'static str,
}

const BUNDLED_COMMANDS: &[BundledCommand] = &[
    BundledCommand {
        id: "plugin.built_in.clean",
        name: "clean",
        label: "plugins-clean",
        help: "plugins-help-clean",
    },
    BundledCommand {
        id: "plugin.built_in.deduplicate",
        name: "dedup",
        label: "plugins-deduplicate",
        help: "plugins-help-dedup",
    },
    BundledCommand {
        id: "plugin.built_in.sort_unique",
        name: "sort-unique",
        label: "plugins-sort-unique",
        help: "plugins-help-sort-unique",
    },
    BundledCommand {
        id: "plugin.built_in.rtrim",
        name: "rtrim",
        label: "plugins-rtrim",
        help: "plugins-help-rtrim",
    },
    BundledCommand {
        id: "plugin.built_in.squeeze",
        name: "squeeze",
        label: "plugins-squeeze",
        help: "plugins-help-squeeze",
    },
    BundledCommand {
        id: "plugin.built_in.line_freq",
        name: "line-freq",
        label: "plugins-line-freq",
        help: "plugins-help-line-freq",
    },
    BundledCommand {
        id: "plugin.built_in.tsv_check",
        name: "tsv-check",
        label: "plugins-tsv-check",
        help: "plugins-help-tsv-check",
    },
    BundledCommand {
        id: "plugin.built_in.tsv_cut",
        name: "tsv-cut",
        label: "plugins-tsv-cut",
        help: "plugins-help-tsv-cut",
    },
    BundledCommand {
        id: "plugin.built_in.tsv_sort",
        name: "tsv-sort",
        label: "plugins-tsv-sort",
        help: "plugins-help-tsv-sort",
    },
    BundledCommand {
        id: "plugin.built_in.tsv_freq",
        name: "tsv-freq",
        label: "plugins-tsv-freq",
        help: "plugins-help-tsv-freq",
    },
    BundledCommand {
        id: "plugin.built_in.md_table",
        name: "md-table",
        label: "plugins-md-table",
        help: "plugins-help-md-table",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_stats",
        name: "fasta_stats",
        label: "plugins-fasta-stats",
        help: "plugins-help-fasta-stats",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_lengths",
        name: "fasta_lengths",
        label: "plugins-fasta-lengths",
        help: "plugins-help-fasta-lengths",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_table",
        name: "fasta_table",
        label: "plugins-fasta-table",
        help: "plugins-help-fasta-table",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_gc",
        name: "fasta_gc",
        label: "plugins-fasta-gc",
        help: "plugins-help-fasta-gc",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_count",
        name: "fasta_count",
        label: "plugins-fasta-count",
        help: "plugins-help-fasta-count",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_revcomp",
        name: "fasta_revcomp",
        label: "plugins-fasta-revcomp",
        help: "plugins-help-fasta-revcomp",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_wrap",
        name: "fasta_wrap",
        label: "plugins-fasta-wrap",
        help: "plugins-help-fasta-wrap",
    },
    BundledCommand {
        id: "plugin.built_in.fasta_filter",
        name: "fasta_filter",
        label: "plugins-fasta-filter",
        help: "plugins-help-fasta-filter",
    },
    BundledCommand {
        id: "plugin.built_in.fastq_stats",
        name: "fastq_stats",
        label: "plugins-fastq-stats",
        help: "plugins-help-fastq-stats",
    },
    BundledCommand {
        id: "plugin.built_in.pdb_check",
        name: "pdb_check",
        label: "plugins-pdb-check",
        help: "plugins-help-pdb-check",
    },
    BundledCommand {
        id: "plugin.built_in.mdp_check",
        name: "mdp_check",
        label: "plugins-mdp-check",
        help: "plugins-help-mdp-check",
    },
    BundledCommand {
        id: "plugin.built_in.leap_check",
        name: "leap_check",
        label: "plugins-leap-check",
        help: "plugins-help-leap-check",
    },
    BundledCommand {
        id: "plugin.built_in.itp_check",
        name: "itp_check",
        label: "plugins-itp-check",
        help: "plugins-help-itp-check",
    },
    BundledCommand {
        id: "plugin.built_in.top_check",
        name: "top_check",
        label: "plugins-top-check",
        help: "plugins-help-top-check",
    },
    BundledCommand {
        id: "plugin.built_in.inpcrd_check",
        name: "inpcrd_check",
        label: "plugins-inpcrd-check",
        help: "plugins-help-inpcrd-check",
    },
    BundledCommand {
        id: "plugin.built_in.prmtop_check",
        name: "prmtop_check",
        label: "plugins-prmtop-check",
        help: "plugins-help-prmtop-check",
    },
    BundledCommand {
        id: "plugin.built_in.packmol_check",
        name: "packmol_check",
        label: "plugins-packmol-check",
        help: "plugins-help-packmol-check",
    },
    BundledCommand {
        id: "plugin.built_in.lammps_check",
        name: "lammps_check",
        label: "plugins-lammps-check",
        help: "plugins-help-lammps-check",
    },
    BundledCommand {
        id: "plugin.built_in.cp2k_check",
        name: "cp2k_check",
        label: "plugins-cp2k-check",
        help: "plugins-help-cp2k-check",
    },
    BundledCommand {
        id: "plugin.built_in.namd_check",
        name: "namd_check",
        label: "plugins-namd-check",
        help: "plugins-help-namd-check",
    },
    BundledCommand {
        id: "plugin.built_in.qe_check",
        name: "qe_check",
        label: "plugins-qe-check",
        help: "plugins-help-qe-check",
    },
    BundledCommand {
        id: "plugin.built_in.gro_check",
        name: "gro_check",
        label: "plugins-gro-check",
        help: "plugins-help-gro-check",
    },
    BundledCommand {
        id: "plugin.built_in.mdin_check",
        name: "mdin_check",
        label: "plugins-mdin-check",
        help: "plugins-help-mdin-check",
    },
    BundledCommand {
        id: "plugin.built_in.pml_check",
        name: "pml_check",
        label: "plugins-pml-check",
        help: "plugins-help-pml-check",
    },
    BundledCommand {
        id: "plugin.built_in.cxc_check",
        name: "cxc_check",
        label: "plugins-cxc-check",
        help: "plugins-help-cxc-check",
    },
];

type Commands = BTreeMap<String, Arc<Command>>;

#[derive(Clone)]
pub(crate) struct Plugins(Arc<Registry>);

#[derive(Default)]
struct Registry {
    commands: Commands,
    aliases: BTreeMap<String, Vec<String>>,
    files: BTreeMap<std::path::PathBuf, Arc<load::CachedPlugin>>,
}

impl Default for Plugins {
    fn default() -> Self {
        static BUNDLED: LazyLock<Plugins> = LazyLock::new(|| {
            let mut registry = Registry::default();
            for (filename, source) in [
                ("basic.star", include_str!("basic.star")),
                ("table.star", include_str!("table.star")),
                ("sequence.star", include_str!("sequence.star")),
                ("simulation.star", include_str!("simulation.star")),
            ] {
                registry.commands.extend(
                    compile("built_in", filename, source).expect("bundled plugins compile"),
                );
            }
            registry.refresh_aliases();
            Plugins(Arc::new(registry))
        });
        BUNDLED.clone()
    }
}

fn compile(file: &str, filename: &str, source: &str) -> anyhow::Result<Commands> {
    Ok(script::compile(filename, source)?
        .into_iter()
        .map(|(name, command)| (format!("plugin.{file}.{name}"), Arc::new(command)))
        .collect())
}

impl Registry {
    fn refresh_aliases(&mut self) {
        for id in self.commands.keys() {
            let name = short_name(id);
            let reserved = COMMANDS.contains(&name)
                || EX_COMMANDS.contains(&name)
                || ex::names().any(|alias| alias == name)
                || edit_command(name).is_some()
                || BUNDLED_COMMANDS.iter().any(|cmd| cmd.name == name && cmd.id != id);
            if !reserved {
                self.aliases
                    .entry(name.to_owned())
                    .or_default()
                    .push(id.clone());
            }
        }
    }
}

impl Plugins {
    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.commands.keys().map(String::as_str)
    }

    pub(crate) fn command_name<'a>(&self, id: &'a str) -> &'a str {
        let short = short_name(id);
        if matches!(self.0.aliases.get(short).map(Vec::as_slice), Some([owner]) if owner == id) {
            short
        } else {
            qualified_name(id)
        }
    }

    pub(crate) fn resolve(&self, name: &str) -> Option<&str> {
        if let Some([id]) = self.0.aliases.get(name).map(Vec::as_slice) {
            return Some(id);
        }
        if let Some((id, _)) = self.0.commands.get_key_value(name) {
            return Some(id);
        }
        if !name.contains('.') {
            return None;
        }
        self.0.commands
            .get_key_value(&format!("plugin.{name}"))
            .map(|(id, _)| id.as_str())
    }

    pub(super) fn command(&self, id: &str) -> Option<&Arc<Command>> {
        self.0.commands.get(id)
    }

    #[cfg(test)]
    pub(in crate::ui) fn shares_command_with(&self, other: &Self, id: &str) -> bool {
        self.command(id).zip(other.command(id)).is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub(super) fn arguments(&self, id: &str) -> Option<&script::Arguments> {
        self.command(id)?.arguments.as_ref()
    }

    pub(super) fn description(&self, id: &str, locale: Locale) -> Option<Cow<'_, str>> {
        if let Some(command) = bundled_command(id) {
            return Some(locale.text(command.help));
        }
        self.0.commands.get(id)?.description(locale).map(Cow::Borrowed)
    }

    pub(super) fn title<'a>(&'a self, id: &'a str, locale: Locale) -> Cow<'a, str> {
        match bundled_command(id) {
            Some(command) => locale.text(command.label),
            None => Cow::Borrowed(
                self.0.commands
                    .get(id)
                    .and_then(|command| command.title(locale))
                    .unwrap_or_else(|| self.command_name(id)),
            ),
        }
    }

    pub(super) fn ambiguity(&self, name: &str, locale: Locale) -> Option<String> {
        let ids = self.0.aliases.get(name)?;
        if ids.len() < 2 {
            return None;
        }
        let commands = ids.iter()
            .map(|id| format!(":{}", qualified_name(id)))
            .collect::<Vec<_>>()
            .join(", ");
        Some(
            locale.with(
                "console-plugin-ambiguous",
                [("name", name.into()), ("commands", commands.into())],
            ).into_owned(),
        )
    }

    pub(super) fn names_matching<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        self.ids().filter_map(move |id| {
            if prefix.contains('.') {
                return [qualified_name(id), id]
                    .into_iter()
                    .find(|name| name.starts_with(prefix));
            }
            let name = self.command_name(id);
            let short = short_name(id);
            let ambiguous = self.0.aliases.get(short).is_some_and(|ids| ids.len() > 1);
            (name.starts_with(prefix) || (ambiguous && short.starts_with(prefix))).then_some(name)
        })
    }
}

fn short_name(id: &str) -> &str {
    bundled_command(id)
        .map(|command| command.name)
        .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id))
}

fn bundled_command(id: &str) -> Option<&'static BundledCommand> {
    BUNDLED_COMMANDS.iter().find(|command| command.id == id)
}

fn qualified_name(id: &str) -> &str {
    id.strip_prefix("plugin.").unwrap_or(id)
}
