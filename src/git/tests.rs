use super::*;
use std::fs;

struct Repository {
    directory: tempfile::TempDir,
    git: Git,
}

impl Repository {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let repo = Self {
            directory,
            git: Git::new("git", Arc::new(AtomicBool::new(false))),
        };
        repo.command(&["init", "--initial-branch=main"]);
        for (key, value) in [
            ("user.name", "Axtext Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/axtext-no-hooks"),
            ("core.autocrlf", "false"),
        ] {
            repo.command(&["config", key, value]);
        }
        repo
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }
    fn command(&self, args: &[&str]) -> String {
        self.git.text(self.root(), args).unwrap()
    }
    fn inspect(&self) -> Snapshot {
        self.git.inspect(self.root()).unwrap()
    }
    fn write(&self, path: &str, text: &str) {
        fs::write(self.root().join(path), text).unwrap();
    }
    fn apply(&self, action: Action) -> Snapshot {
        self.git.apply(&self.inspect(), &action).unwrap()
    }
    fn commit(&self, message: &str) -> Snapshot {
        self.apply(Action::Commit {
            message: message.into(),
            name: "Axtext Test".into(),
            email: "test@example.invalid".into(),
        })
    }
    fn initial(&self) {
        self.write("sample.txt", "original\n");
        self.apply(Action::Stage(None));
        self.commit("initial");
    }
}

#[test]
fn initialize_stage_unstage_and_first_commit_without_a_terminal() {
    let directory = tempfile::tempdir().unwrap();
    let git = Git::new("git", Arc::new(AtomicBool::new(false)));
    let snapshot = git.init(directory.path()).unwrap();
    assert!(snapshot.head.is_none());
    assert!(git.init(directory.path()).is_err());
    let repo = Repository::new();
    repo.write("你好 file [1].txt", "first\n");
    repo.write("-option.txt", "second\n");
    repo.write("ignored", "do not stage\n");
    repo.write(".gitignore", "ignored\n");
    let snapshot = repo.inspect();
    assert_eq!(snapshot.changes.len(), 3);
    let change = snapshot
        .changes
        .iter()
        .find(|change| change.path == Path::new("你好 file [1].txt"))
        .unwrap();
    assert!(repo
        .git
        .diff(&snapshot, change, false)
        .unwrap()
        .contains("+first"));
    let staged = repo.apply(Action::Stage(Some(change.clone())));
    assert_eq!(
        staged
            .changes
            .iter()
            .filter(|change| change.staged())
            .count(),
        1
    );
    repo.apply(Action::Unstage(None));
    assert!(repo.inspect().changes.iter().all(|change| !change.staged()));
    assert_eq!(
        fs::read_to_string(repo.root().join("你好 file [1].txt")).unwrap(),
        "first\n"
    );
    repo.apply(Action::Stage(None));
    let committed = repo.commit("first commit\n\n中文说明\n");
    assert!(committed.changes.is_empty());
    assert_eq!(committed.history[0].summary, "first commit");
    assert_eq!(committed.history[0].author, "Axtext Test");
    assert!(committed.head.is_some());
}

#[test]
fn commit_uses_only_the_staged_version_and_keeps_later_edits() {
    let repo = Repository::new();
    repo.initial();
    repo.write("sample.txt", "staged version\n");
    repo.apply(Action::Stage(None));
    repo.write("sample.txt", "later working version\n");
    repo.write("untracked.txt", "must not commit\n");
    let snapshot = repo.inspect();
    let change = snapshot
        .changes
        .iter()
        .find(|change| change.path == Path::new("sample.txt"))
        .unwrap();
    assert!(change.staged() && change.unstaged());
    let staged = repo.git.diff(&snapshot, change, true).unwrap();
    let working = repo.git.diff(&snapshot, change, false).unwrap();
    assert!(staged.contains("+staged version") && !staged.contains("later working"));
    assert!(working.contains("+later working version"));
    repo.commit("reviewed staged version");
    assert_eq!(repo.command(&["show", "HEAD:sample.txt"]), "staged version");
    assert_eq!(
        fs::read_to_string(repo.root().join("sample.txt")).unwrap(),
        "later working version\n"
    );
    assert!(!repo
        .command(&["ls-tree", "--name-only", "HEAD"])
        .contains("untracked"));
}

#[test]
fn rename_delete_and_unstage_keep_the_working_tree() {
    let repo = Repository::new();
    repo.initial();
    fs::rename(
        repo.root().join("sample.txt"),
        repo.root().join("renamed.txt"),
    )
    .unwrap();
    let staged = repo.apply(Action::Stage(None));
    let change = staged
        .changes
        .iter()
        .find(|change| change.index == 'R')
        .unwrap();
    assert_eq!(change.original.as_deref(), Some(Path::new("sample.txt")));
    let diff = repo.git.diff(&staged, change, true).unwrap();
    assert!(diff.contains("sample.txt") && diff.contains("renamed.txt"));
    repo.apply(Action::Unstage(Some(change.clone())));
    assert!(!repo.root().join("sample.txt").exists());
    assert!(repo.root().join("renamed.txt").exists());
    repo.apply(Action::Stage(None));
    repo.commit("rename");
    fs::remove_file(repo.root().join("renamed.txt")).unwrap();
    let staged = repo.apply(Action::Stage(None));
    assert_eq!(staged.changes[0].index, 'D');
    repo.apply(Action::Unstage(None));
    assert!(!repo.root().join("renamed.txt").exists());
    assert_eq!(repo.inspect().changes[0].worktree, 'D');
}

#[test]
fn external_staging_invalidates_a_reviewed_commit() {
    let repo = Repository::new();
    repo.initial();
    repo.write("sample.txt", "reviewed\n");
    let snapshot = repo.apply(Action::Stage(None));
    repo.write("extra.txt", "external staging\n");
    repo.command(&["add", "extra.txt"]);
    let result = repo.git.apply(
        &snapshot,
        &Action::Commit {
            message: "stale".into(),
            name: "Test".into(),
            email: "test@example.invalid".into(),
        },
    );
    assert!(result.unwrap_err().contains("refresh"));
    assert_eq!(repo.inspect().head, snapshot.head);
    assert_eq!(
        repo.inspect()
            .changes
            .iter()
            .filter(|change| change.staged())
            .count(),
        2
    );
}

#[test]
fn branches_require_a_clean_tree_and_linked_worktrees_are_discovered() {
    let repo = Repository::new();
    repo.initial();
    repo.apply(Action::CreateBranch("feature/native-ui".into()));
    assert_eq!(repo.inspect().branch, "feature/native-ui");
    repo.apply(Action::SwitchBranch("main".into()));
    repo.write("sample.txt", "unsaved on disk\n");
    assert!(repo
        .git
        .apply(
            &repo.inspect(),
            &Action::SwitchBranch("feature/native-ui".into())
        )
        .is_err());
    assert_eq!(repo.inspect().branch, "main");
    fs::create_dir(repo.root().join("nested")).unwrap();
    assert_eq!(
        repo.git.discover(&repo.root().join("nested")).unwrap(),
        repo.root().canonicalize().unwrap()
    );
    let linked = tempfile::tempdir().unwrap();
    let path = linked.path().join("worktree");
    repo.command(&["worktree", "add", "-b", "linked", path.to_str().unwrap()]);
    assert_eq!(repo.git.inspect(&path).unwrap().branch, "linked");
}

#[test]
fn merge_conflicts_are_visible_and_block_commits() {
    let repo = Repository::new();
    repo.initial();
    repo.apply(Action::CreateBranch("other".into()));
    repo.write("sample.txt", "other\n");
    repo.apply(Action::Stage(None));
    repo.commit("other");
    repo.apply(Action::SwitchBranch("main".into()));
    repo.write("sample.txt", "main\n");
    repo.apply(Action::Stage(None));
    repo.commit("main");
    assert!(repo.git.text(repo.root(), &["merge", "other"]).is_err());
    let snapshot = repo.inspect();
    assert!(snapshot.changes.iter().any(Change::conflicted));
    assert!(snapshot.tree.is_none());
    assert!(repo
        .git
        .apply(
            &snapshot,
            &Action::Commit {
                message: "conflict".into(),
                name: "Test".into(),
                email: "test@example.invalid".into()
            }
        )
        .is_err());
}

#[test]
fn remote_fetch_push_and_fast_forward_pull_use_a_local_bare_remote() {
    let repo = Repository::new();
    repo.initial();
    let remote = tempfile::tempdir().unwrap();
    let bare = remote.path().join("remote.git");
    repo.command(&["init", "--bare", bare.to_str().unwrap()]);
    repo.apply(Action::AddRemote {
        name: "origin".into(),
        url: bare.to_str().unwrap().into(),
    });
    let pushed = repo.apply(Action::Push);
    assert_eq!(pushed.upstream.as_deref(), Some("origin/main"));
    repo.apply(Action::Fetch);
    let other = Repository::new();
    other.command(&["remote", "add", "origin", bare.to_str().unwrap()]);
    other.command(&["fetch", "origin"]);
    other.command(&["reset", "--hard", "origin/main"]);
    other.write("remote.txt", "from remote\n");
    other.apply(Action::Stage(None));
    other.commit("remote commit");
    other.apply(Action::Push);
    repo.apply(Action::Pull);
    assert_eq!(
        fs::read_to_string(repo.root().join("remote.txt")).unwrap(),
        "from remote\n"
    );
    // Divergence must fail without creating a merge commit or rewriting history.
    other.write("remote-next.txt", "second remote change\n");
    other.apply(Action::Stage(None));
    other.commit("remote next");
    other.apply(Action::Push);
    repo.write("local.txt", "local change\n");
    repo.apply(Action::Stage(None));
    let local = repo.commit("local divergence");
    assert!(repo.git.apply(&local, &Action::Pull).is_err());
    assert_eq!(repo.inspect().head, local.head);
    assert!(!repo.root().join("remote-next.txt").exists());
}

#[test]
fn branch_switch_never_overwrites_ignored_local_files() {
    let repo = Repository::new();
    repo.initial();
    repo.apply(Action::CreateBranch("feature".into()));
    repo.write("cache.txt", "tracked on feature\n");
    repo.apply(Action::Stage(None));
    repo.commit("add cache");
    repo.apply(Action::SwitchBranch("main".into()));
    repo.write(".gitignore", "cache.txt\n");
    repo.apply(Action::Stage(None));
    repo.commit("ignore cache");
    repo.write("cache.txt", "local cache must survive\n");
    assert!(repo.inspect().changes.is_empty());
    assert!(repo
        .git
        .apply(&repo.inspect(), &Action::SwitchBranch("feature".into()))
        .is_err());
    assert_eq!(
        fs::read_to_string(repo.root().join("cache.txt")).unwrap(),
        "local cache must survive\n"
    );
}

#[test]
fn nul_status_preserves_special_paths_and_rejects_traversal() {
    let changes =
        parse_status(b" M spaced [1].txt\0R  new\nname.txt\0old.txt\0?? -flag.txt\0").unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[1].path, Path::new("new\nname.txt"));
    assert_eq!(changes[1].original.as_deref(), Some(Path::new("old.txt")));
    assert!(parse_status(b"?? ../outside\0").is_err());
    assert!(parse_status(b"R  new\0").is_err());
    assert!(validate_path(Path::new("/absolute")).is_err());
    #[cfg(unix)]
    assert!(parse_status(b"?? non-utf8-\xff.txt\0").is_ok());
}

#[test]
fn binary_previews_and_cancelled_jobs_do_not_hang() {
    let repo = Repository::new();
    fs::write(repo.root().join("data.bin"), [0, 1, 2, 3]).unwrap();
    let snapshot = repo.inspect();
    assert_eq!(
        repo.git
            .diff(&snapshot, &snapshot.changes[0], false)
            .unwrap(),
        "Binary file"
    );
    let cancelled = Git::new("git", Arc::new(AtomicBool::new(true)));
    assert!(cancelled
        .inspect(repo.root())
        .unwrap_err()
        .contains("cancelled"));
}

#[test]
fn targeted_refresh_keeps_unrelated_status_and_clears_restored_files() {
    let repo = Repository::new();
    repo.initial();
    repo.write("other.txt", "untracked\n");
    let old = repo.inspect();
    repo.write("sample.txt", "changed\n");
    let path = refresh::Invalidation {
        paths: [PathBuf::from("sample.txt")].into(),
        ..Default::default()
    };
    let updated = repo.git.refresh(&old, &path).unwrap();
    assert_eq!(updated.changes.len(), 2);
    assert_eq!(updated.history, old.history);
    assert_eq!(updated.branches, old.branches);
    assert_eq!(updated.user_name, old.user_name);
    repo.write("sample.txt", "original\n");
    let clean = repo.git.refresh(&updated, &path).unwrap();
    assert_eq!(clean.changes.len(), 1);
    assert_eq!(clean.changes[0].path, Path::new("other.txt"));
    repo.write(".gitignore", "other.txt\n");
    let ignored = repo
        .git
        .refresh(
            &clean,
            &refresh::Invalidation {
                status: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(ignored
        .changes
        .iter()
        .all(|change| change.path != Path::new("other.txt")));
    repo.command(&["add", ".gitignore"]);
    repo.command(&["commit", "-m", "ignore"]);
    let committed = repo
        .git
        .refresh(
            &ignored,
            &refresh::Invalidation {
                refs: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_ne!(committed.head, old.head);
    assert_eq!(committed.history[0].summary, "ignore");
}

#[test]
fn native_watcher_reports_file_and_index_changes() {
    let repo = Repository::new();
    repo.initial();
    let root = repo.root().canonicalize().unwrap();
    let watch = refresh::Watch::new(&repo.git, &root, || {}).unwrap();
    watch.take();
    repo.write("sample.txt", "native change\n");
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut pending = refresh::Invalidation::default();
    loop {
        pending.merge(watch.take());
        if pending.status || pending.paths.contains(Path::new("sample.txt")) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no file invalidation: {pending:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let updated = repo.git.refresh(&repo.inspect(), &pending).unwrap();
    assert!(updated
        .changes
        .iter()
        .any(|change| change.path == Path::new("sample.txt") && change.worktree == 'M'));
    pending = refresh::Invalidation::default();
    watch.take();
    repo.command(&["add", "sample.txt"]);
    loop {
        pending.merge(watch.take());
        if pending.status {
            break;
        }
        assert!(Instant::now() < deadline, "no index invalidation");
        std::thread::sleep(Duration::from_millis(20));
    }
    let staged = repo.git.refresh(&updated, &pending).unwrap();
    assert!(staged.changes[0].staged());
}

#[test]
fn partial_refresh_does_not_accept_an_unseen_external_index_change() {
    let repo = Repository::new();
    repo.initial();
    let reviewed = repo.inspect();
    repo.write("external.txt", "external stage\n");
    repo.command(&["add", "external.txt"]);
    repo.write("sample.txt", "file event\n");
    let updated = repo
        .git
        .refresh(
            &reviewed,
            &refresh::Invalidation {
                paths: [PathBuf::from("sample.txt")].into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_ne!(updated.tree, reviewed.tree);
    assert!(updated
        .changes
        .iter()
        .any(|change| change.path == Path::new("external.txt") && change.staged()));
    assert!(updated
        .changes
        .iter()
        .any(|change| change.path == Path::new("sample.txt") && change.unstaged()));
    assert_eq!(updated.history, reviewed.history);
}
