use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("scratchpad-agents-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn call(&self, args: &[&str], env: &[(&str, &str)], ok: bool) -> String {
        let r = Command::new(env!("CARGO_BIN_EXE_scratchpad"))
            .args(args)
            .current_dir(&self.0)
            .env("PATH", "") // Exercise the instructions fallback independently of installed agents.
            .env_remove("SCRATCHPAD_URL")
            .env_remove("SCRATCHPAD_TASK")
            .env_remove("SCRATCHPAD_TEST_ORIGIN")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        let text = String::from_utf8([r.stdout, r.stderr].concat()).unwrap();
        assert_eq!(r.status.success(), ok, "{args:?}: {text}");
        text
    }
    fn init(&self, id: &str) {
        self.call(
            &[
                "init",
                &format!(".scratchpad/{id}.md"),
                "--task",
                id,
                "--objective",
                "Test checkout",
            ],
            &[],
            true,
        );
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn setup_preserves_instructions_and_checks_every_target() {
    let p = Project::new("setup");
    let rules = p.0.join("AGENTS.md");
    fs::write(&rules, "Existing rules\n").unwrap();
    p.call(&["setup", "--agent", "all", "--dry-run"], &[], true);
    assert_eq!(fs::read_to_string(&rules).unwrap(), "Existing rules\n");
    assert!(!p.0.join(".cursor").exists());
    for _ in 0..2 {
        p.call(&["setup", "--agent", "all"], &[], true);
    }
    p.call(&["doctor", "--agent", "all"], &[], true);
    let text = fs::read_to_string(&rules).unwrap();
    assert!(text.starts_with("Existing rules\n"));
    assert_eq!(text.matches("<!-- scratchpad-fleet -->").count(), 1);
    assert!(fs::read_to_string(p.0.join(".cursor/rules/scratchpad.mdc"))
        .unwrap()
        .contains("alwaysApply: true"));
    fs::write(&rules, "<!-- scratchpad-fleet -->").unwrap();
    p.call(&["setup"], &[], false);
    p.call(&["doctor"], &[], false);
    assert_eq!(
        fs::read_to_string(rules).unwrap(),
        "<!-- scratchpad-fleet -->"
    );
}

#[test]
fn independently_invoked_commands_prove_delivery_only_for_current_revision() {
    let p = Project::new("receipt");
    p.init("task");
    let file = ".scratchpad/task.md";
    assert!(p.call(&["doctor"], &[], true).contains("no checkpoint"));
    p.call(
        &["append", "state", file, "--prose", "sensitive fixture"],
        &[],
        true,
    );
    let before = fs::read(p.0.join(file)).unwrap();
    p.call(&["resume", "--record-use", "--budget", "0"], &[], true);
    assert!(p.call(&["doctor"], &[], true).contains("unconfirmed"));
    assert!(p
        .call(&["resume", "--record-use"], &[], true)
        .contains("sensitive fixture"));
    let summary = p.call(&["doctor", "task"], &[], true);
    assert!(!summary.contains("sensitive fixture"));
    assert!(summary.contains("included in a tracked resume"));
    assert_eq!(before, fs::read(p.0.join(file)).unwrap());
    p.call(&["append", "state", file, "--prose", "later"], &[], true);
    assert!(p.call(&["doctor", file], &[], true).contains("unconfirmed"));
}
#[test]
fn refuses_ambiguous_mismatched_malformed_and_failed_cloud_bindings() {
    let p = Project::new("binding");
    p.init("one");
    p.init("two");
    p.call(&["resume"], &[], false);
    let bound = [("SCRATCHPAD_TASK", "one")];
    assert!(p.call(&["resume"], &bound, true).contains("Task: `one`"));
    p.call(&["resume", "two"], &bound, false);
    p.call(&["resume", "--task", "one", "--task", "two"], &[], false);
    p.call(
        &["resume", "--dir", ".scratchpad", "--task", "one"],
        &[],
        true,
    );
    let url = "https://invalid.example/path#private-grant";
    for cmd in ["resume", "doctor"] {
        assert!(!p
            .call(&[cmd, "one"], &[("SCRATCHPAD_URL", url)], false)
            .contains("private-grant"));
    }
    fs::copy(
        p.0.join(".scratchpad/one.md"),
        p.0.join(".scratchpad/two.md"),
    )
    .unwrap();
    p.call(&["resume", "two"], &[], false);
    fs::write(p.0.join(".scratchpad/one.md"), "bad data").unwrap();
    p.call(&["resume", "one"], &[], false);
}
#[cfg(unix)]
#[test]
fn rejects_symlinks_and_insecure_runner_storage() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let p = Project::new("private");
    symlink("other", p.0.join("AGENTS.md")).unwrap();
    p.call(&["setup"], &[], false);
    assert!(!p.0.join("other").exists());
    let dir = p.0.join("storage");
    let s = dir.to_str().unwrap();
    p.call(&["setup", "--agent", "managed-pi", "--dir", s], &[], true);
    p.call(&["doctor", "--agent", "managed-pi", "--dir", s], &[], true);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    p.call(&["doctor", "--agent", "managed-pi", "--dir", s], &[], false);
}

impl Project {
    fn append(&self, kind: &str, note: &str) {
        self.call(
            &[
                "append",
                kind,
                ".scratchpad/work.md",
                "--prose",
                note,
                "--author",
                "builder",
            ],
            &[],
            true,
        );
    }
    fn stats(&self) -> serde_json::Value {
        serde_json::from_str(&self.call(&["stats", "--json"], &[], true)).unwrap()
    }
}

#[test]
fn search_tracks_standing_and_scope() {
    let p = Project::new("search");
    p.init("work");
    p.init("other");
    p.append("dec", "OLD protocol");
    p.append("dec", "new protocol");
    p.append("de", "cache issue");
    p.call(
        &[
            "event",
            "superseded",
            ".scratchpad/work.md",
            "--target",
            "DEC-r01-0001",
            "--replacement",
            "DEC-r01-0002",
            "--prose",
            "changed",
        ],
        &[],
        true,
    );
    p.call(
        &[
            "event",
            "resolved",
            ".scratchpad/work.md",
            "--target",
            "DE-r01-0003",
            "--prose",
            "fixed",
        ],
        &[],
        true,
    );
    assert!(p
        .call(
            &["search", "old", "--task", "work", "--kind", "dec"],
            &[],
            true
        )
        .contains("work DEC-r01-0001 superseded"));
    assert!(p
        .call(&["search", "cache"], &[], true)
        .contains("DE-r01-0003 resolved"));
    assert_eq!(
        p.call(
            &["search", "--kind", "dec"],
            &[("SCRATCHPAD_TASK", "other")],
            true
        ),
        ""
    );
    p.call(
        &["search", "--task", "work"],
        &[("SCRATCHPAD_TASK", "other")],
        false,
    );
    p.call(&["search", "--task", "missing"], &[], false);
    fs::write(p.0.join(".scratchpad/other.md"), "do not print").unwrap();
    let err = p.call(&["search"], &[], false);
    assert!(!err.contains("do not print") && !err.contains("protocol"));
    p.call(&["search", "--task", "work"], &[], true);
    for cmd in ["search", "stats", "compact", "merge"] {
        assert!(!p
            .call(&[cmd], &[("SCRATCHPAD_URL", "private")], false)
            .contains("private"));
    }
}

#[test]
fn compact_is_bounded_lossless_and_auditable() {
    let p = Project::new("compact");
    p.init("work");
    let path = p.0.join(".scratchpad/work.md");
    p.append("dec", "use A");
    p.append("dec", "use B");
    p.append("de", &"過去 ".repeat(1200));
    p.append("state", "inspect retries");
    let before = fs::read(&path).unwrap();
    let args = ["compact", "work", "--budget", "230", "--json"];
    let result = p.call(&args, &[], true);
    assert_eq!(result, p.call(&args, &[], true));
    let out: serde_json::Value = serde_json::from_str(&result).unwrap();
    let content = out["handoff"].as_str().unwrap();
    assert!(
        content.len() <= 230 * 4
            && content.contains("builder")
            && content.contains("inspect retries")
    );
    assert!(content.contains("use A") && content.contains("use B"));
    assert_eq!(out["report"]["omitted"][0], "DE-r01-0003");
    assert!(p
        .call(
            &["search", "--task", "work", "--id", "DE-r01-0003", "--json"],
            &[],
            true
        )
        .contains(&"過去 ".repeat(200)));
    assert_eq!(before, fs::read(&path).unwrap());
    p.call(&["compact", "work", "--budget", "1"], &[], false);
    let secret = format!("ghp_{}", "Q".repeat(36));
    let unsafe_text = String::from_utf8(before)
        .unwrap()
        .replace("inspect retries", &secret);
    fs::write(&path, unsafe_text).unwrap();
    for cmd in ["compact", "stats", "search"] {
        assert!(!p
            .call(&[cmd, "--task", "work"], &[], false)
            .contains(&secret));
    }
}

#[test]
fn merge_checks_ancestry_attribution_and_collisions() {
    let p = Project::new("merge");
    p.init("work");
    let src = p.0.join(".scratchpad/work.md");
    let path = |n: &str| p.0.join(n);
    p.append("dec", "base");
    fs::copy(&src, path("base.md")).unwrap();
    p.append("plan", "audit");
    fs::copy(&src, path("left.md")).unwrap();
    fs::copy(path("base.md"), &src).unwrap();
    p.append("de", "right");
    let right = fs::read_to_string(&src)
        .unwrap()
        .replace("author: builder", "author: reviewer")
        .replacen("author: reviewer", "author: builder", 1);
    fs::write(path("right.md"), &right).unwrap();
    let base = fs::read(path("base.md")).unwrap();
    let left = fs::read(path("left.md")).unwrap();
    let cmd = [
        "merge", "base.md", "left.md", "right.md", "--output", "new.md",
    ];
    p.call(
        &["merge", "base.md", "left.md", "right.md", "--dry-run"],
        &[],
        true,
    );
    assert!(!path("new.md").exists());
    p.call(&cmd, &[], true);
    let merged = fs::read_to_string(path("new.md")).unwrap();
    assert!(
        merged.contains("reviewer")
            && merged.contains("audit")
            && merged.contains("DE-r01-0002\n")
            && merged.contains("seq: 3\n")
    );
    p.call(&cmd, &[], false);
    p.call(
        &[
            "merge", "base.md", "new.md", "right.md", "--output", "again.md",
        ],
        &[],
        true,
    );
    assert_eq!(fs::read_to_string(path("again.md")).unwrap(), merged);
    assert_eq!(fs::read(path("base.md")).unwrap(), base);
    assert_eq!(fs::read(path("left.md")).unwrap(), left);
    for bad in [
        String::from_utf8(left).unwrap().replace("audit", "other"),
        right.replace("base", "edited"),
        "invalid".into(),
    ] {
        fs::write(path("right.md"), bad).unwrap();
        p.call(
            &[
                "merge", "base.md", "left.md", "right.md", "--output", "fail.md",
            ],
            &[],
            false,
        );
        assert!(!path("fail.md").exists());
    }
}

#[test]
fn local_measurements_count_only_delivered_checkpoints() {
    let p = Project::new("stats");
    p.init("work");
    for _ in 0..2 {
        p.call(
            &[
                "append",
                "ver",
                ".scratchpad/work.md",
                "--outcome",
                "fail",
                "--prose",
                "private evidence",
            ],
            &[],
            true,
        );
    }
    p.append("state", "checkpoint");
    p.call(&["resume", "work"], &[], true);
    p.call(
        &["resume", "work", "--record-use", "--budget", "1"],
        &[],
        true,
    );
    assert_eq!(p.stats()["tracked_resumes"], 0);
    for _ in 0..2 {
        p.call(&["resume", "work", "--record-use"], &[], true);
    }
    let s = p.stats();
    assert_eq!(s["tracked_resumes"], 2);
    assert_eq!(s["current_checkpoint_receipts"], 1);
    assert_eq!(s["repeated_failures"], 1);
    assert_eq!(s["checkpoints"], 1);
    assert!(s["estimated_tokens_saved"].as_u64().unwrap() > 0);
    assert!(!fs::read_to_string(p.0.join(".scratchpad/.work.counts"))
        .unwrap()
        .contains("private"));
    p.append("state", "later");
    assert_eq!(p.stats()["current_checkpoint_receipts"], 0);
    assert_eq!(p.stats()["tracked_resumes"], 2);
}

#[cfg(unix)]
#[test]
fn history_rejects_symlinked_files_and_directories() {
    let p = Project::new("links");
    p.init("work");
    std::os::unix::fs::symlink(p.0.join(".scratchpad"), p.0.join("alias")).unwrap();
    p.call(&["stats", "--dir", "alias"], &[], false);
    std::os::unix::fs::symlink(
        p.0.join(".scratchpad/work.md"),
        p.0.join(".scratchpad/other.md"),
    )
    .unwrap();
    p.call(&["search"], &[], false);
}

#[test]
fn different_ids_cannot_silently_replace_concurrent_state() {
    let p = Project::new("conflicting-state");
    p.init("work");
    let file = p.0.join(".scratchpad/work.md");
    let base = p.0.join("base.md");
    fs::copy(&file, &base).unwrap();
    p.append("state", "first");
    fs::copy(&file, p.0.join("left.md")).unwrap();
    fs::copy(&base, &file).unwrap();
    p.append("dec", "extra");
    p.append("state", "second");
    let err = p.call(
        &[
            "merge",
            "base.md",
            "left.md",
            ".scratchpad/work.md",
            "--dry-run",
        ],
        &[],
        false,
    );
    assert!(err.contains("competing changes to STATE"));
}
