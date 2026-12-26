//! Runtime TextMate grammars and their file associations.

pub mod highlight;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};
use irosashi::{Highlighter, HighlighterBuilder, Session};
use serde::Deserialize;
use serde_json::Value;

const SUFFIX: &str = ".tmLanguage.json";

#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Selection {
    #[default]
    Auto,
    Plain,
    Grammar(String),
}

#[derive(Default)]
pub struct Catalog {
    highlighter: Option<Highlighter>,
    names: BTreeMap<String, String>,
    extensions: BTreeMap<String, String>,
    filenames: BTreeMap<String, String>,
    filename_patterns: Vec<FilenamePattern>,
}

struct FilenamePattern {
    matcher: GlobMatcher,
    whole_path: bool,
    scope: String,
}

impl Catalog {
    pub fn for_installation(start: &Path) -> Self {
        Self::load(crate::asset_dirs::for_installation("grammars", start))
    }

    pub fn load(roots: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut assets = Assets::default();
        let mut visited = BTreeSet::new();
        for root in roots {
            if let Ok(root) = root.canonicalize() {
                if visited.insert(root.clone()) {
                    assets.read(&root);
                    for path in entries(&root).into_iter().filter(|path| path.is_dir()) {
                        assets.read(&path);
                    }
                }
            }
        }
        assets.build()
    }

    pub fn scope<'a>(
        &'a self,
        selection: &'a Selection,
        path: Option<&Path>,
        first_line: &str,
    ) -> Option<&'a str> {
        match selection {
            Selection::Auto => path
                .and_then(|path| self.scope_for_path(path))
                .or_else(|| {
                    let registry = self.highlighter.as_ref()?.registry();
                    self.names
                        .get_key_value(registry.detect_by_first_line(first_line)?)
                })
                .map(|(scope, _)| scope.as_str()),
            Selection::Plain => None,
            Selection::Grammar(scope) => self.names.contains_key(scope).then_some(scope.as_str()),
        }
    }

    fn scope_for_path(&self, path: &Path) -> Option<(&String, &String)> {
        let name = path.file_name()?.to_str()?;
        let scope = self
            .filenames
            .get(name)
            .or_else(|| {
                self.filename_patterns.iter().rev().find_map(|pattern| {
                    let candidate = if pattern.whole_path {
                        path
                    } else {
                        Path::new(name)
                    };
                    pattern
                        .matcher
                        .is_match(candidate)
                        .then_some(&pattern.scope)
                })
            })
            .or_else(|| {
                let name = name.to_ascii_lowercase();
                name.match_indices('.')
                    .find_map(|(dot, _)| self.extensions.get(&name[dot + 1..]))
            })?;
        self.names.get_key_value(scope)
    }

    pub fn name(&self, scope: Option<&str>) -> &str {
        scope
            .and_then(|scope| self.names.get(scope))
            .map_or("Plain Text", String::as_str)
    }

    pub fn choices(&self) -> impl Iterator<Item = (&str, &str)> {
        self.names
            .iter()
            .map(|(scope, name)| (scope.as_str(), name.as_str()))
    }

    pub fn session(&self, scope: &str) -> Option<Session> {
        match self.highlighter.as_ref()?.session(scope) {
            Ok(session) => Some(session),
            Err(error) => {
                eprintln!("TextMate grammar {scope}: {error}");
                None
            }
        }
    }
}

#[derive(Default)]
struct Assets {
    grammars: BTreeMap<String, Value>,
    names: BTreeMap<String, String>,
    extensions: BTreeMap<String, String>,
    filenames: BTreeMap<String, String>,
    filename_patterns: Vec<FilenamePattern>,
}

impl Assets {
    fn read(&mut self, root: &Path) {
        for path in entries(root).into_iter().filter(|path| is_grammar(path)) {
            self.add(&path, None, &[], None);
        }
        let manifest = root.join("package.json");
        if !manifest.is_file() {
            return;
        }
        let package: Package = match read_json(&manifest) {
            Ok(package) => package,
            Err(error) => {
                eprintln!("TextMate package {}: {error}", manifest.display());
                return;
            }
        };
        for grammar in package.contributes.grammars {
            let path = root.join(&grammar.path);
            if !is_grammar(&path) {
                continue;
            }
            let Ok(path) = path.canonicalize() else {
                eprintln!("TextMate grammar missing: {}", path.display());
                continue;
            };
            if !path.starts_with(root) {
                eprintln!("TextMate grammar outside package: {}", path.display());
                continue;
            }
            let language = package
                .contributes
                .languages
                .iter()
                .find(|language| Some(&language.id) == grammar.language.as_ref());
            self.add(
                &path,
                Some(&grammar.scope_name),
                &grammar.inject_to,
                language,
            );
        }
    }

    fn add(
        &mut self,
        path: &Path,
        expected_scope: Option<&str>,
        inject_to: &[String],
        language: Option<&Language>,
    ) {
        let mut grammar: Value = match read_json(path) {
            Ok(grammar) => grammar,
            Err(error) => {
                eprintln!("TextMate grammar {}: {error}", path.display());
                return;
            }
        };
        let fields = match GrammarFields::deserialize(&grammar) {
            Ok(fields)
                if !fields.scope_name.is_empty()
                    && expected_scope.is_none_or(|scope| scope == fields.scope_name) =>
            {
                fields
            }
            _ => {
                eprintln!("TextMate grammar {} has invalid metadata", path.display());
                return;
            }
        };
        let scope = fields.scope_name;
        let injections: BTreeSet<_> = fields
            .inject_to
            .into_iter()
            .chain(inject_to.iter().cloned())
            .collect();
        let name = language
            .and_then(|lang| lang.aliases.first().cloned())
            .or(fields.name)
            .unwrap_or_else(|| scope.clone());
        let extensions = language
            .into_iter()
            .flat_map(|lang| lang.extensions.iter().cloned());
        let package_entry = expected_scope.is_some();
        if injections.is_empty()
            && (!package_entry || language.is_some() || !fields.file_types.is_empty())
        {
            if let Some(lang) = language {
                for filename in &lang.filenames {
                    self.filenames.insert(filename.clone(), scope.clone());
                }
                for pattern in &lang.filename_patterns {
                    match GlobBuilder::new(pattern).literal_separator(true).build() {
                        Ok(glob) => self.filename_patterns.push(FilenamePattern {
                            matcher: glob.compile_matcher(),
                            whole_path: pattern.contains('/'),
                            scope: scope.clone(),
                        }),
                        Err(error) => eprintln!("TextMate filename pattern {pattern}: {error}"),
                    }
                }
            }
            for ext in fields.file_types.into_iter().chain(extensions) {
                self.extensions.insert(
                    ext.trim_start_matches('.').to_ascii_lowercase(),
                    scope.clone(),
                );
            }
            self.names.insert(scope.clone(), name);
        }
        grammar["injectTo"] = serde_json::json!(injections);
        let first_line = fields
            .first_line_match
            .as_deref()
            .or_else(|| language.and_then(|lang| lang.first_line.as_deref()));
        grammar["firstLineMatch"] = serde_json::json!(first_line);
        self.grammars.insert(scope, grammar);
    }

    fn build(self) -> Catalog {
        let mut builder = HighlighterBuilder::without_bundled_assets();
        for (scope, grammar) in self.grammars {
            let json = grammar.to_string().into_bytes();
            match builder.grammar(&scope, json) {
                Ok(updated) => builder = updated,
                Err(error) => {
                    eprintln!("TextMate catalog: {error}");
                    return Catalog::default();
                }
            }
        }
        match builder.build() {
            Ok(highlighter) => Catalog {
                highlighter: Some(highlighter),
                names: self.names,
                extensions: self.extensions,
                filenames: self.filenames,
                filename_patterns: self.filename_patterns,
            },
            Err(error) => {
                eprintln!("TextMate catalog: {error}");
                Catalog::default()
            }
        }
    }
}

fn entries(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort_unstable();
    paths
}

fn is_grammar(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(SUFFIX))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> std::io::Result<T> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(std::io::Error::other)
}

#[derive(Deserialize)]
struct Package {
    #[serde(default)]
    contributes: Contributions,
}

#[derive(Deserialize, Default)]
struct Contributions {
    #[serde(default)]
    languages: Vec<Language>,
    #[serde(default)]
    grammars: Vec<Grammar>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Language {
    id: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    filenames: Vec<String>,
    #[serde(default)]
    filename_patterns: Vec<String>,
    first_line: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grammar {
    scope_name: String,
    path: PathBuf,
    language: Option<String>,
    #[serde(default)]
    inject_to: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrammarFields {
    scope_name: String,
    name: Option<String>,
    first_line_match: Option<String>,
    #[serde(default)]
    file_types: Vec<String>,
    #[serde(default)]
    inject_to: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use irosashi::TokenizeOptions;

    #[test]
    fn added_syntaxes_are_detected_and_produce_highlighting() {
        use crate::{buffer::Buffer, prefs::Settings, syntax::Scope};
        use std::time::Instant;

        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        let settings = Settings::default();
        let mut uncolored = Vec::new();
        for (file, expected, sample) in [
            ("build.cmd", "source.batchfile", "REM a comment"),
            ("main.clj", "source.clojure", "(def answer 42)"),
            ("main.cs", "source.cs", "class Main {}"),
            ("main.dart", "source.dart", "final n = 42;"),
            ("fix.patch", "source.diff", "+added line"),
            ("ci/Dockerfile.dev", "source.dockerfile", "FROM alpine:3"),
            (".env.local", "source.dotenv", "KEY=\"value\""),
            ("main.fs", "source.fsharp", "let n = 42"),
            (".git/COMMIT_EDITMSG", "text.git-commit", "# Commit message"),
            (
                ".git/rebase-merge/done",
                "text.git-rebase",
                "pick abc123 Message",
            ),
            (".gitignore", "source.ignore", "# Build outputs"),
            ("main.go", "source.go", "package main"),
            ("Jenkinsfile", "source.groovy", "def n = 42"),
            ("Main.java", "source.java", "public class Main {}"),
            ("main.jl", "source.julia", "const n = 42"),
            ("paper.bib", "text.bibtex", "@article{example,"),
            ("paper.tex", "text.tex.latex", r"\section{Example}"),
            ("paper.sty", "text.tex", "% Package comment"),
            ("style.less", "source.css.less", "@primary: #ab12cd;"),
            ("main.lua", "source.lua", "local n = 42"),
            ("Makefile", "source.makefile", "# Build targets"),
            ("main.m", "source.objc", "@interface Main : NSObject"),
            ("main.mm", "source.objcpp", "@interface Main : NSObject"),
            ("main.pl", "source.perl", "my $n = 42;"),
            ("main.raku", "source.perl.6", "my $n = 42;"),
            (
                "index.php",
                "text.html.php",
                "<p><?php echo 'Hello'; ?></p>",
            ),
            ("build.ps1", "source.powershell", "# Build script"),
            ("Gemfile", "source.ruby", "gem 'rake'"),
            ("style.scss", "source.css.scss", "$primary: #ab12cd;"),
            ("query.sql", "source.sql", "SELECT 42;"),
            ("main.swift", "source.swift", "let n = 42"),
            ("Cargo.lock", "source.toml", "version = 4"),
        ] {
            let scope = catalog.scope(&Selection::Auto, Some(Path::new(file)), sample);
            assert_eq!(scope, Some(expected), "{file}");
            let mut highlight = highlight::Highlight::new(catalog.session(expected).unwrap());
            let buffer = Buffer::from_text(sample, &settings);
            let spans = highlight.spans(&buffer, 0, Instant::now(), 1024).unwrap();
            if !spans
                .iter()
                .any(|span| !matches!(span.scope, Scope::Operator | Scope::Punct))
            {
                uncolored.push(file);
            }
        }
        assert!(
            uncolored.is_empty(),
            "No visible highlighting for {uncolored:?}"
        );
    }

    #[test]
    fn starlark_grammar_highlights_plugin_code_and_multiline_help() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        let scope = catalog
            .scope(&Selection::Auto, Some(Path::new("text-tools.STAR")), "")
            .unwrap();
        assert_eq!(scope, "source.starlark");
        assert_eq!(catalog.name(Some(scope)), "Starlark");
        let mut session = catalog.session(scope).unwrap();
        let mut state = session.initial_state();
        for (index, (line, text, expected)) in [
            ("def tidy():", "tidy", "entity.name.function.starlark"),
            (
                r#"    """Help text"#,
                "Help text",
                "string.quoted.triple.starlark",
            ),
            (
                "    # still help",
                "# still help",
                "string.quoted.triple.starlark",
            ),
            (r#"    """"#, r#"""""#, "string.quoted.triple.starlark"),
            (
                "    # now a comment",
                "# now a comment",
                "comment.line.number-sign.starlark",
            ),
            ("    if True:", "if", "keyword.control.starlark"),
            ("        count = 0x10", "0x10", "constant.numeric.starlark"),
            ("        return None", "None", "constant.language.starlark"),
            (
                r#"    run("trim-lines")"#,
                "run",
                "support.function.axtext.starlark",
            ),
            (
                r##"    raw = r"\"# literal"; print(raw)"##,
                "# literal",
                "string.quoted.raw.starlark",
            ),
            (
                "    print(raw)",
                "print",
                "support.function.axtext.starlark",
            ),
            (
                "    set_highlights([((1, 1), (1, 5))])",
                "set_highlights",
                "support.function.axtext.starlark",
            ),
            (
                "    clear_highlights()",
                "clear_highlights",
                "support.function.axtext.starlark",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let result =
                session.tokenize_line(line, &state, index == 0, TokenizeOptions::default());
            assert!(
                result.tokens.iter().any(|token| {
                    token.text(line).contains(text)
                        && session.scope_names(token.scopes).contains(&expected)
                }),
                "{expected} for {text:?} in {line:?}"
            );
            state = result.state;
        }
    }

    #[test]
    fn simulation_grammars_detect_files_and_color_format_fields() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        for (file, scope, line, colored) in [
            (
                "model.PDB",
                "text.pdb",
                "HETATM    1  C1  LIG A   1      -1.200   2.000   3.000  1.00 20.00           C",
                &[
                    ("HETATM", "keyword."),
                    ("C1", "entity."),
                    ("-1.200", "constant.numeric."),
                ][..],
            ),
            (
                "md.resolved.mdp",
                "source.gromacs-mdp",
                "dt = 2e-3 ; in ps",
                &[
                    ("dt", "keyword."),
                    ("2e-3", "constant.numeric."),
                    ("; in ps", "comment."),
                ][..],
            ),
            (
                "molecule.itp",
                "source.gromacs-topology",
                "[ moleculetype ] ; local peptide",
                &[("moleculetype", "entity."), ("; local peptide", "comment.")][..],
            ),
            (
                "system.top",
                "source.gromacs-topology",
                "#include \"molecule.itp\"",
                &[("#include", "keyword."), ("molecule.itp", "string.")][..],
            ),
            (
                "leap.in",
                "source.amber-leap",
                "model = loadpdb \"model #1.pdb\"",
                &[("loadpdb", "keyword."), ("model #1.pdb", "string.")][..],
            ),
            (
                "sample.prmtop",
                "text.amber-topology",
                "%FLAG ATOM_NAME",
                &[("%FLAG", "keyword."), ("ATOM_NAME", "entity.")][..],
            ),
            (
                "packmol_example.inp",
                "source.packmol",
                "  inside box 0 0 0 2D1 20 20 # region",
                &[
                    ("inside", "keyword."),
                    ("box", "support."),
                    ("2D1", "constant.numeric."),
                    ("# region", "comment."),
                ][..],
            ),
            (
                "in.lj",
                "source.lammps",
                "timestep ${step} # integration step",
                &[
                    ("timestep", "keyword."),
                    ("${step}", "variable."),
                    ("# integration step", "comment."),
                ][..],
            ),
            (
                "cp2k_water.inp",
                "source.cp2k",
                "  &END FORCE_EVAL ! block",
                &[
                    ("&END", "keyword."),
                    ("FORCE_EVAL", "entity."),
                    ("! block", "comment."),
                ][..],
            ),
            (
                "sample.namd.conf",
                "source.namd",
                "coordinates \"$root/model#1.pdb\" # input",
                &[
                    ("coordinates", "keyword."),
                    ("$root", "variable."),
                    ("/model#1.pdb", "string."),
                    ("# input", "comment."),
                ][..],
            ),
            (
                "silicon.pw.in",
                "source.quantum-espresso",
                "K_POINTS {automatic}",
                &[("K_POINTS", "keyword."), ("automatic", "support.")][..],
            ),
            (
                "sample.mdin",
                "source.amber-mdin",
                "dt = 2.0D-3, ! ps",
                &[
                    ("dt", "keyword."),
                    ("2.0D-3", "constant.numeric."),
                    ("! ps", "comment."),
                ][..],
            ),
            (
                "sample.GRO",
                "text.gromacs-gro",
                "    1SOL     OW    1   0.123  10.567-123.891",
                &[
                    ("SOL", "entity."),
                    ("OW", "entity."),
                    ("-123.891", "constant.numeric."),
                ][..],
            ),
            (
                "render.PML",
                "source.pymol-pml",
                "select pocket, (polymer.protein and chain A within 4.5 of ligand); save \"a;b.pse\"",
                &[
                    ("select", "keyword."),
                    ("polymer.protein", "support."),
                    ("within", "keyword."),
                    ("4.5", "constant.numeric."),
                    ("save", "keyword."),
                    ("a;b.pse", "string."),
                ][..],
            ),
            (
                "scene.CXC",
                "source.chimerax-cxc",
                "color #1.2/A:10-25@CA red; save \"scene #1.png\"",
                &[
                    ("color", "keyword."),
                    ("#1.2/A:10-25@CA", "variable."),
                    ("save", "keyword."),
                    ("scene #1.png", "string."),
                ][..],
            ),
        ] {
            assert_eq!(
                catalog.scope(&Selection::Auto, Some(Path::new(file)), line),
                Some(scope)
            );
            let mut session = catalog.session(scope).unwrap();
            let tokens = session.tokenize_line(
                line,
                &session.initial_state(),
                true,
                TokenizeOptions::default(),
            );
            for (value, prefix) in colored {
                let start = line.find(value).unwrap();
                assert!(
                    tokens.tokens.iter().any(|token| {
                        token.text(line).contains(value)
                            && session
                                .scope_names(token.scopes)
                                .iter()
                                .any(|scope| scope.starts_with(prefix))
                    }),
                    "{file}: expected {prefix} for {value:?} at {start}",
                );
            }
        }
        for (file, expected) in [
            ("sample.inpcrd", "text.amber-coordinates"),
            ("sample.RST7", "text.amber-coordinates"),
            ("sample.parm7", "text.amber-topology"),
            ("custom.leapin", "source.amber-leap"),
            ("namd.conf", "source.namd"),
            ("system.cp2k.inp", "source.cp2k"),
            ("prod.lammps.in", "source.lammps"),
            ("pw.in", "source.quantum-espresso"),
            ("mdin", "source.amber-mdin"),
        ] {
            assert_eq!(
                catalog.scope(&Selection::Auto, Some(Path::new(file)), ""),
                Some(expected)
            );
        }
        for file in ["other.inp", "other.in", "in.other"] {
            assert_eq!(
                catalog.scope(&Selection::Auto, Some(Path::new(file)), ""),
                None
            );
        }
        assert_eq!(
            catalog.scope(&Selection::Auto, Some(Path::new("in.py")), ""),
            Some("source.python"),
        );
    }

    #[test]
    fn pymol_highlights_embedded_python_and_returns_to_pml() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        let mut session = catalog.session("source.pymol-pml").unwrap();
        let mut state = session.initial_state();
        for (index, (line, value, scope)) in [
            ("python", "python", "keyword.control.pml"),
            ("print('first')", "first", "string.quoted.single.python"),
            ("python end", "python end", "keyword.control.pml"),
            ("python DONE", "python", "keyword.control.pml"),
            ("print('second')", "second", "string.quoted.single.python"),
            ("DONE", "DONE", "keyword.control.pml"),
            ("show cartoon", "show", "keyword.control.pml"),
        ]
        .into_iter()
        .enumerate()
        {
            let result = session.tokenize_line(line, &state, index == 0, TokenizeOptions::default());
            assert!(
                result.tokens.iter().any(|token| {
                    token.text(line).contains(value)
                        && session.scope_names(token.scopes).contains(&scope)
                }),
                "{line}: {scope} for {value:?}"
            );
            state = result.state;
        }
    }

    #[test]
    fn lammps_highlights_triple_quoted_strings_across_lines() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        let mut session = catalog.session("source.lammps").unwrap();
        let mut state = session.initial_state();
        for (index, (line, value, scope)) in [
            (r#"print """first"#, "first", "string.quoted.triple.lammps"),
            (
                "# literal text",
                "# literal text",
                "string.quoted.triple.lammps",
            ),
            (
                r#"closing""" # comment"#,
                "# comment",
                "comment.line.number-sign.lammps",
            ),
            ("run 0", "run", "keyword.control.lammps"),
        ]
        .into_iter()
        .enumerate()
        {
            let result = session.tokenize_line(line, &state, index == 0, TokenizeOptions::default());
            assert!(
                result.tokens.iter().any(|token| {
                    token.text(line).contains(value)
                        && session.scope_names(token.scopes).contains(&scope)
                }),
                "{line}: {scope} for {value:?}"
            );
            state = result.state;
        }
    }

    #[test]
    fn new_associations_respect_detection_priority() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        let shebang = "#!/usr/bin/env ruby";
        for (file, expected) in [
            ("script", Some("source.ruby")),
            ("script.py", Some("source.python")),
            ("Dockerfile.json", Some("source.dockerfile")),
            ("Cargo.lock", Some("source.toml")),
        ] {
            assert_eq!(
                catalog.scope(&Selection::Auto, Some(Path::new(file)), shebang),
                expected
            );
        }
        assert_eq!(
            catalog.scope(&Selection::Auto, Some(Path::new("notes")), "raku example"),
            None,
        );
    }

    #[test]
    fn vscode_grammars_resolve_multiline_rules_embedded_languages_and_injections() {
        let catalog = Catalog::load([Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars")]);
        for (file, expected) in [
            ("test.R", "source.r"),
            ("test.py", "source.python"),
            ("test.rs", "source.rust"),
            ("test.html", "text.html.derivative"),
            ("test.md", "text.html.markdown"),
            ("test.cpp", "source.cpp"),
        ] {
            assert_eq!(
                catalog.scope(&Selection::Auto, Some(Path::new(file)), ""),
                Some(expected)
            );
        }

        let mut r = catalog.session("source.r").unwrap();
        let first = r.tokenize_line(
            "message(\"一",
            &r.initial_state(),
            true,
            TokenizeOptions::default(),
        );
        let second = r.tokenize_line("二\")", &first.state, false, TokenizeOptions::default());
        assert!(second.tokens.iter().any(|token| {
            token.text("二\")").contains('二')
                && r.scope_names(token.scopes)
                    .iter()
                    .any(|scope| scope.starts_with("string."))
        }));

        let mut html = catalog.session("text.html.derivative").unwrap();
        let tag = html.tokenize_line(
            "<script>",
            &html.initial_state(),
            true,
            TokenizeOptions::default(),
        );
        let embedded = html.tokenize_line(
            "const n = 42;",
            &tag.state,
            false,
            TokenizeOptions::default(),
        );
        assert!(embedded.tokens.iter().any(|token| {
            html.scope_names(token.scopes)
                .iter()
                .any(|scope| scope.starts_with("constant.numeric."))
        }));

        let mut markdown = catalog.session("text.html.markdown").unwrap();
        let math = markdown.tokenize_line(
            "Let $x$ be a number.",
            &markdown.initial_state(),
            true,
            TokenizeOptions::default(),
        );
        assert!(math.tokens.iter().any(|token| {
            markdown
                .scope_names(token.scopes)
                .iter()
                .any(|scope| scope.contains("math"))
        }));
    }

    #[test]
    fn loose_grammar_uses_file_types_and_invalid_neighbors_are_ignored() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::write(
            root.join("invalid.tmLanguage.json"),
            r#"{"scopeName":"source.broken","fileTypes":123}"#,
        )
        .unwrap();
        fs::write(
            root.join("example.tmLanguage.json"),
            r#"{
            "scopeName": "source.example", "name": "Example", "fileTypes": ["EX", "custom.json"],
            "patterns": [{"match": "hello", "name": "keyword.example"}]
        }"#,
        )
        .unwrap();
        let catalog = Catalog::load([root.to_owned()]);
        let scope = catalog.scope(&Selection::Auto, Some(Path::new("sample.Ex")), "");
        assert_eq!(scope, Some("source.example"));
        assert_eq!(catalog.name(scope), "Example");
        assert!(catalog.session(scope.unwrap()).is_some());
        assert_eq!(
            catalog.scope(&Selection::Auto, Some(Path::new("test.custom.json")), ""),
            scope
        );
        assert!(catalog
            .scope(&Selection::Plain, Some(Path::new("sample.Ex")), "")
            .is_none());
    }
}
