//! Git operations with explicit arguments, bounded output and no terminal UI.

#[cfg(test)]
mod tests;
pub mod diff;
pub mod refresh;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(45);
static MUTATIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub original: Option<PathBuf>,
    pub index: char,
    pub worktree: char,
}

impl Change {
    pub fn staged(&self) -> bool {
        !matches!(self.index, ' ' | '?')
    }
    pub fn unstaged(&self) -> bool {
        self.index == '?' || self.worktree != ' '
    }
    pub fn conflicted(&self) -> bool {
        self.index == 'U'
            || self.worktree == 'U'
            || matches!((self.index, self.worktree), ('A', 'A') | ('D', 'D'))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub summary: String,
    pub author: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub root: PathBuf,
    pub branch: String,
    pub head: Option<String>,
    pub tree: Option<String>,
    pub changes: Vec<Change>,
    pub branches: Vec<String>,
    pub history: Vec<Commit>,
    pub user_name: String,
    pub user_email: String,
    pub remotes: Vec<String>,
    pub upstream: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Stage(Option<Change>),
    Unstage(Option<Change>),
    Commit {
        message: String,
        name: String,
        email: String,
    },
    CreateBranch(String),
    SwitchBranch(String),
    Fetch,
    Pull,
    Push,
    AddRemote {
        name: String,
        url: String,
    },
}

impl Action {
    pub fn changes_worktree(&self) -> bool {
        matches!(self, Self::SwitchBranch(_) | Self::Pull)
    }
}

pub struct Git {
    executable: OsString,
    stop: Arc<AtomicBool>,
}

struct Output {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}

impl Git {
    pub fn new(executable: impl Into<OsString>, stop: Arc<AtomicBool>) -> Self {
        Self {
            executable: executable.into(),
            stop,
        }
    }

    fn output(
        &self,
        directory: &Path,
        arguments: &[OsString],
        input: Option<&[u8]>,
    ) -> Result<Output, String> {
        if self.stop.load(Ordering::Relaxed) {
            return Err("Git operation cancelled".into());
        }
        let mut command = Command::new(&self.executable);
        command
            .current_dir(directory)
            .args([
                "--no-pager",
                "--literal-pathspecs",
                "-c",
                "color.ui=false",
                "-c",
                "core.quotepath=false",
            ])
            .args(arguments)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GCM_INTERACTIVE", "Never")
            .env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=15")
            .env("LC_ALL", "C")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn().map_err(|error| format!("Git: {error}"))?;
        let stdout = child.stdout.take().ok_or("Git stdout unavailable")?;
        let stderr = child.stderr.take().ok_or("Git stderr unavailable")?;
        let read_out = std::thread::spawn(move || read_limited(stdout));
        let read_err = std::thread::spawn(move || read_limited(stderr));
        if let Some(input) = input {
            if let Some(mut writer) = child.stdin.take() {
                if let Err(error) = writer.write_all(input) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Git input: {error}"));
                }
            }
        }
        let deadline = Instant::now() + TIMEOUT;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline && !self.stop.load(Ordering::Relaxed) => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(match result {
                        Err(error) => format!("Git: {error}"),
                        _ if self.stop.load(Ordering::Relaxed) => "Git operation cancelled".into(),
                        _ => {
                            "Git operation timed out; refresh to check the repository state".into()
                        }
                    });
                }
            }
        };
        // A hook may leave a descendant holding a pipe. Bound this wait too.
        while !read_out.is_finished() || !read_err.is_finished() {
            if Instant::now() >= deadline {
                return Err("Git output timed out; refresh the repository".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (stdout, out_truncated) =
            read_out.join().map_err(|_| "Git output reader stopped")??;
        let (stderr, err_truncated) = read_err.join().map_err(|_| "Git error reader stopped")??;
        Ok(Output {
            success: status.success(),
            stdout,
            stderr,
            truncated: out_truncated || err_truncated,
        })
    }

    fn run(&self, root: &Path, args: &[OsString], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let output = self.output(root, args, input)?;
        if !output.success {
            let error = String::from_utf8_lossy(&output.stderr);
            let message = if error.trim().is_empty() {
                String::from_utf8_lossy(&output.stdout).into_owned()
            } else {
                error.into_owned()
            };
            return Err(message.trim().chars().take(8192).collect());
        }
        if output.truncated {
            return Err("Git output exceeds the 4 MiB display limit".into());
        }
        Ok(output.stdout)
    }

    fn text(&self, root: &Path, args: &[&str]) -> Result<String, String> {
        self.run(root, &strings(args), None).map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .trim_end_matches(['\n', '\r'])
                .to_owned()
        })
    }

    pub fn discover(&self, directory: &Path) -> Result<PathBuf, String> {
        let bytes = self.run(directory, &strings(&["rev-parse", "--show-toplevel"]), None)?;
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        #[cfg(windows)]
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let path = path_from_bytes(bytes)?;
        path.canonicalize().map_err(|error| error.to_string())
    }

    fn verify_root(&self, root: &Path) -> Result<(), String> {
        if self.discover(root)? != root {
            return Err("Repository changed; refresh before continuing".into());
        }
        Ok(())
    }

    pub fn inspect(&self, directory: &Path) -> Result<Snapshot, String> {
        let root = self.discover(directory)?;
        let status = self.run(
            &root,
            &strings(&["status", "--porcelain=v1", "-z", "--untracked-files=all"]),
            None,
        )?;
        let changes = parse_status(&status)?;
        let head = self.text(&root, &["rev-parse", "--verify", "HEAD"]).ok();
        let branch = self
            .text(&root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .unwrap_or_else(|_| {
                head.as_ref().map_or("HEAD".into(), |head| {
                    format!("HEAD ({})", &head[..head.len().min(8)])
                })
            });
        let tree = if changes.iter().any(Change::conflicted) {
            None
        } else {
            self.text(&root, &["write-tree"]).ok()
        };
        let branches = self
            .text(
                &root,
                &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
            )?
            .lines()
            .map(str::to_owned)
            .collect();
        let history = if head.is_some() {
            let bytes = self.run(
                &root,
                &strings(&["log", "-30", "--format=%H%x00%an%x00%s%x00", "-z"]),
                None,
            )?;
            bytes
                .split(|byte| *byte == 0)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .chunks_exact(3)
                .map(|parts| Commit {
                    id: String::from_utf8_lossy(parts[0]).into_owned(),
                    author: String::from_utf8_lossy(parts[1]).into_owned(),
                    summary: String::from_utf8_lossy(parts[2]).into_owned(),
                })
                .collect()
        } else {
            Vec::new()
        };
        let user_name = self
            .text(&root, &["config", "--get", "user.name"])
            .unwrap_or_default();
        let user_email = self
            .text(&root, &["config", "--get", "user.email"])
            .unwrap_or_default();
        let remotes = self
            .text(&root, &["remote"])?
            .lines()
            .map(str::to_owned)
            .collect();
        let upstream = self
            .text(
                &root,
                &[
                    "rev-parse",
                    "--abbrev-ref",
                    "--symbolic-full-name",
                    "@{upstream}",
                ],
            )
            .ok();
        Ok(Snapshot {
            root,
            branch,
            head,
            tree,
            changes,
            branches,
            history,
            user_name,
            user_email,
            remotes,
            upstream,
        })
    }

    pub fn init(&self, root: &Path) -> Result<Snapshot, String> {
        let _guard = mutation_lock(&self.stop)?;
        if self.discover(root).is_ok() {
            return Err("A repository already exists here or in a parent directory".into());
        }
        self.text(root, &["init"])?;
        self.inspect(root)
    }

    pub fn diff(
        &self,
        snapshot: &Snapshot,
        change: &Change,
        staged: bool,
    ) -> Result<String, String> {
        self.verify_root(&snapshot.root)?;
        validate_path(&change.path)?;
        if change.index == '?' && !staged {
            let path = snapshot.root.join(&change.path);
            let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink() {
                return Ok(format!(
                    "{} → {}",
                    change.path.display(),
                    std::fs::read_link(path)
                        .map_err(|e| e.to_string())?
                        .display()
                ));
            }
            if !metadata.is_file() {
                return Ok("No text preview for this entry".into());
            }
            let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
            let mut bytes = Vec::new();
            file.take(OUTPUT_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            let truncated = bytes.len() > OUTPUT_LIMIT;
            bytes.truncate(OUTPUT_LIMIT);
            if bytes.contains(&0) {
                return Ok("Binary file".into());
            }
            let mut text = format!("+++ {}\n", change.path.display());
            for line in String::from_utf8_lossy(&bytes).lines() {
                text.push('+');
                text.push_str(line);
                text.push('\n');
            }
            if truncated {
                text.push_str("\n… Preview truncated (4 MiB)\n");
            }
            return Ok(text);
        }
        let mut args = strings(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--unified=3",
        ]);
        if staged {
            args.push("--cached".into());
        }
        args.push("--".into());
        append_paths(&mut args, change)?;
        let output = self.output(&snapshot.root, &args, None)?;
        if !output.success {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        let mut diff = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.truncated {
            diff.push_str("\n… Preview truncated (4 MiB)\n");
        }
        Ok(diff)
    }

    pub fn apply(&self, snapshot: &Snapshot, action: &Action) -> Result<Snapshot, String> {
        let _guard = mutation_lock(&self.stop)?;
        self.verify_root(&snapshot.root)?;
        let current = if matches!(action, Action::Stage(_) | Action::Unstage(_)) {
            let mut current = if matches!(action, Action::Unstage(None)) {
                self.refresh(snapshot, &refresh::Invalidation { status: true, ..Default::default() })?
            } else { snapshot.clone() };
            current.head = self.text(&current.root, &["rev-parse", "--verify", "HEAD"]).ok();
            current
        } else { self.inspect(&snapshot.root)? };
        let mut input = None;
        let args = match action {
            Action::Stage(change) => {
                let mut args = strings(&["add", "--all", "--"]);
                if let Some(change) = change {
                    append_paths(&mut args, change)?;
                } else {
                    args.push(".".into());
                }
                args
            }
            Action::Unstage(change) => {
                let mut args = if current.head.is_some() {
                    strings(&["restore", "--staged", "--"])
                } else {
                    strings(&["rm", "--cached", "-f", "--ignore-unmatch", "--"])
                };
                if let Some(change) = change {
                    append_paths(&mut args, change)?;
                } else {
                    for change in current.changes.iter().filter(|change| change.staged()) {
                        append_paths(&mut args, change)?;
                    }
                    if args.last() == Some(&OsString::from("--")) {
                        return Ok(current);
                    }
                }
                args
            }
            Action::Commit {
                message,
                name,
                email,
            } => {
                if message.trim().is_empty() {
                    return Err("A commit message is required".into());
                }
                if message.len() > 64 * 1024 {
                    return Err("Commit message exceeds 64 KiB".into());
                }
                if name.trim().is_empty() || email.trim().is_empty() {
                    return Err("Author name and email are required".into());
                }
                if current.head != snapshot.head || current.tree != snapshot.tree {
                    return Err(
                        "Staged changes or HEAD changed; refresh and review before committing"
                            .into(),
                    );
                }
                if current.tree.is_none() || current.changes.iter().any(Change::conflicted) {
                    return Err("Resolve conflicts before committing".into());
                }
                if !current.changes.iter().any(Change::staged) {
                    return Err("No staged changes to commit".into());
                }
                input = Some(message.as_bytes());
                strings(&[
                    "-c",
                    &format!("user.name={}", name.trim()),
                    "-c",
                    &format!("user.email={}", email.trim()),
                    "commit",
                    "--file=-",
                ])
            }
            Action::CreateBranch(name) | Action::SwitchBranch(name) => {
                if !current.changes.is_empty() {
                    return Err("Save and commit or unstage changes before switching branches; the working tree must be clean".into());
                }
                self.text(&current.root, &["check-ref-format", "--branch", name])?;
                if current.head != snapshot.head {
                    return Err("HEAD changed; refresh before switching branches".into());
                }
                if matches!(action, Action::CreateBranch(_)) {
                    strings(&["switch", "--no-overwrite-ignore", "-c", name])
                } else {
                    strings(&["switch", "--no-overwrite-ignore", "--", name])
                }
            }
            Action::Fetch => strings(&["fetch", "--all"]),
            Action::Pull => {
                if !current.changes.is_empty() {
                    return Err("The working tree must be clean before pulling".into());
                }
                if current.head != snapshot.head {
                    return Err("HEAD changed; refresh before pulling".into());
                }
                if current.upstream.is_none() {
                    return Err("No upstream branch configured; push this branch first".into());
                }
                self.text(&current.root, &["fetch", "--all"])?;
                let refreshed = self.inspect(&current.root)?;
                if refreshed.head != current.head || !refreshed.changes.is_empty() {
                    return Err("Repository changed during fetch; refresh before pulling".into());
                }
                strings(&[
                    "merge",
                    "--ff-only",
                    "--no-autostash",
                    "--no-overwrite-ignore",
                    "--no-edit",
                    "--",
                    "@{upstream}",
                ])
            }
            Action::Push => {
                if current.upstream.is_some() {
                    strings(&["push"])
                } else {
                    let remote = current
                        .remotes
                        .iter()
                        .find(|remote| remote.as_str() == "origin")
                        .or_else(|| (current.remotes.len() == 1).then(|| &current.remotes[0]))
                        .ok_or("No default remote configured for this branch")?;
                    strings(&["push", "--set-upstream", "--", remote, "HEAD"])
                }
            }
            Action::AddRemote { name, url } => {
                if name.trim().is_empty() || name.starts_with('-') || url.trim().is_empty() {
                    return Err("A remote name and URL are required".into());
                }
                strings(&["remote", "add", "--", name.trim(), url.trim()])
            }
        };
        self.run(&current.root, &args, input)?;
        if let Action::Stage(change) | Action::Unstage(change) = action {
            let mut invalidation = refresh::Invalidation::default();
            if let Some(change) = change {
                invalidation.paths.extend(change.original.iter().cloned());
                invalidation.paths.insert(change.path.clone());
            } else { invalidation.status = true; }
            self.refresh(&current, &invalidation)
        } else { self.inspect(&current.root) }
    }
}

fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn mutation_lock(stop: &AtomicBool) -> Result<std::sync::MutexGuard<'static, ()>, String> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match MUTATIONS.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err("A previous Git operation stopped unexpectedly".into())
            }
            Err(_) => {}
        }
        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Err(
                "Git operation cancelled or timed out while waiting for another operation".into(),
            );
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn validate_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        Err("Invalid repository-relative path".into())
    } else {
        Ok(())
    }
}

fn append_paths(args: &mut Vec<OsString>, change: &Change) -> Result<(), String> {
    for path in change.original.iter().chain(std::iter::once(&change.path)) {
        validate_path(path)?;
        args.push(path.as_os_str().to_owned());
    }
    Ok(())
}

fn read_limited(mut reader: impl Read) -> Result<(Vec<u8>, bool), String> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        let keep = count.min(OUTPUT_LIMIT.saturating_sub(bytes.len()));
        bytes.extend_from_slice(&buffer[..keep]);
        truncated |= keep < count;
    }
    Ok((bytes, truncated))
}

fn path_from_bytes(bytes: &[u8]) -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(OsString::from_vec(bytes.to_vec())))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes)
            .map(PathBuf::from)
            .map_err(|error| error.to_string())
    }
}

fn parse_status(bytes: &[u8]) -> Result<Vec<Change>, String> {
    let mut parts = bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty());
    let mut changes = Vec::new();
    while let Some(record) = parts.next() {
        if record.len() < 4 || record[2] != b' ' {
            return Err("Invalid Git status record".into());
        }
        let index = record[0] as char;
        let worktree = record[1] as char;
        let path = path_from_bytes(&record[3..])?;
        validate_path(&path)?;
        let original = if matches!(index, 'R' | 'C') || matches!(worktree, 'R' | 'C') {
            let path = path_from_bytes(parts.next().ok_or("Missing rename source")?)?;
            validate_path(&path)?;
            Some(path)
        } else {
            None
        };
        changes.push(Change {
            path,
            original,
            index,
            worktree,
        });
    }
    Ok(changes)
}
