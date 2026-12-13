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
