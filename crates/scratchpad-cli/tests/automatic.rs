#![cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    os::unix::fs::{symlink, PermissionsExt},
    path::PathBuf,
    process::{Command, Stdio},
};
const CLI: &str = env!("CARGO_BIN_EXE_scratchpad");

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sp ' auto-{}-{name}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for name in ["codex", "claude", "pi"] {
            symlink("/bin/sh", root.join(name)).unwrap();
        }
        Self(root)
    }
    fn cli(&self) -> Command {
        let mut c = Command::new(CLI);
        c.env_clear()
            .env("PATH", &self.0)
            .env("HOME", self.0.join("profile"))
            .current_dir(&self.0);
        c
    }
    fn setup(&self) {
        let o = self.cli().arg("setup").output().unwrap();
        assert!(o.status.success(), "{:?}", o);
    }
    fn hook(&self, agent: &str, event: &str, session: &str, msg: &str, ok: bool) -> String {
        let file = if agent == "codex" {
            ".codex/hooks.json"
        } else {
            ".claude/settings.local.json"
        };
        let cfg: Value = serde_json::from_slice(&fs::read(self.0.join(file)).unwrap()).unwrap();
        let cmd = cfg["hooks"][event].as_array().unwrap().last().unwrap()["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let mut child = Command::new("/bin/sh")
            .args(["-c", cmd])
            .env_clear()
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = json!({"session_id":session,"hook_event_name":event,"last_assistant_message":msg,"transcript_path":"/never/read","prompt":"not persisted"});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        let r = child.wait_with_output().unwrap();
        assert_eq!(r.status.success(), ok, "{:?}", r);
        String::from_utf8(r.stdout).unwrap()
    }
}
#[test]
fn discovered_hooks_transfer_only_explicit_notes() {
    let p = Project::new("roundtrip");
    fs::create_dir(p.0.join(".codex")).unwrap();
    let cfg = p.0.join(".codex/hooks.json");
    fs::write(
        &cfg,
        r#"{"extra":42,"hooks":{"Stop":[{"hooks":[{"type":"command","command":"other"}]}]}}"#,
    )
    .unwrap();
    assert!(p
        .cli()
        .args(["setup", "--dry-run"])
        .status()
        .unwrap()
        .success());
    assert!(!p.0.join(".claude").exists());
    p.setup();
    let before = fs::read_to_string(&cfg).unwrap();
    assert!(before.contains("other") && before.contains("42"));
    p.setup();
    assert_eq!(before, fs::read_to_string(&cfg).unwrap());
    assert!(p.0.join(".pi/extensions/scratchpad.ts").exists());
    assert!(p
        .cli()
        .args(["doctor", "--agent", "auto"])
        .status()
        .unwrap()
        .success());
    let first = p.hook("claude", "SessionStart", "one", "", true);
    assert!(first.contains("SCRATCHPAD_NEXT:"));
    let msg="private response\nSCRATCHPAD_STATE: Button debounce missed retries.\nSCRATCHPAD_NEXT: Test server deduplication.";
    p.hook("claude", "Stop", "one", msg, true);
    let path = p.0.join(".scratchpad/current.md");
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("private response") && !text.contains("not persisted"));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    let second: Value =
        serde_json::from_str(&p.hook("codex", "SessionStart", "two", "", true)).unwrap();
    let report = p.cli().arg("doctor").output().unwrap();
    assert!(String::from_utf8_lossy(&report.stdout).contains("included in a tracked resume"));
    let note = second["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(
        note.contains("Button debounce missed retries.")
            && note.contains("Test server deduplication")
    );
    assert!(text.contains("STATE-") && text.contains("PLAN-") && !text.contains("DE-r"));
    p.hook("codex", "Stop", "two", "normal answer", true);
    p.hook(
        "codex",
        "Stop",
        "two",
        "SCRATCHPAD_STATE: token=private\nSCRATCHPAD_NEXT: do this",
        false,
    );
    assert_eq!(text, fs::read_to_string(&path).unwrap());
    p.hook(
        "codex",
        "Stop",
        "two",
        "SCRATCHPAD_STATE: Tested.\nSCRATCHPAD_NEXT: Ship.",
        true,
    );
    p.hook("claude", "Stop", "one", msg, false);
    assert_eq!(
        fs::read_to_string(&path)
            .unwrap()
            .matches("Button debounce missed retries.")
            .count(),
        1
    );
}
#[test]
fn refuses_unsafe_or_ambiguous_bindings() {
    let p = Project::new("ambiguous");
    p.setup();
    let pad = p.0.join(".scratchpad");
    p.hook("codex", "SessionStart", "one", "", true);
    fs::copy(pad.join("current.md"), pad.join("second.md")).unwrap();
    p.hook("codex", "SessionStart", "two", "", false);
    for (key, value) in [
        ("SCRATCHPAD_TASK", "../outside"),
        ("SCRATCHPAD_URL", "broken"),
    ] {
        let r = p
            .cli()
            .env(key, value)
            .args(["hook", "codex"])
            .arg(&p.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(|mut c| {
                c.stdin
                    .take()
                    .unwrap()
                    .write_all(br#"{"hook_event_name":"SessionStart","session_id":"x"}"#)
                    .unwrap();
                c.wait_with_output().unwrap()
            })
            .unwrap();
        assert!(!r.status.success());
    }
    assert!(!p.0.join("outside.md").exists());
}
#[test]
fn refuses_bad_configuration_before_any_write() {
    let p = Project::new("unsafe");
    fs::create_dir_all(p.0.join(".pi/extensions")).unwrap();
    let ext = p.0.join(".pi/extensions/scratchpad.ts");
    fs::write(&ext, "user extension").unwrap();
    assert!(!p.cli().arg("setup").status().unwrap().success());
    assert!(!p.0.join(".codex/hooks.json").exists());
    assert_eq!(fs::read_to_string(ext).unwrap(), "user extension");
}

#[test]
fn detects_only_present_clients_and_preserves_existing_fleet_setup() {
    let p = Project::new("one");
    for tool in ["claude", "pi"] {
        fs::remove_file(p.0.join(tool)).unwrap()
    }
    let profile = p.0.join("profile/.codex");
    fs::create_dir_all(&profile).unwrap();
    let hooks = profile.join("hooks.json");
    fs::write(&hooks,r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"scratchpad-handoff hook codex end"}]}]}}"#).unwrap();
    p.setup();
    assert!(!p.0.join(".codex").exists());
    fs::remove_file(hooks).unwrap();
    p.setup();
    assert!(p.0.join(".codex/hooks.json").exists());
    assert!(!p.0.join(".claude").exists() && !p.0.join(".pi").exists());
}

#[test]
fn malformed_settings_and_symlinks_stay_untouched() {
    let p = Project::new("invalid");
    fs::create_dir(p.0.join(".codex")).unwrap();
    let cfg = p.0.join(".codex/hooks.json");
    for invalid in [
        "{",
        r#"{"hooks":{"SessionStart":3}}"#,
        r#"{"disableAllHooks":true}"#,
    ] {
        fs::write(&cfg, invalid).unwrap();
        assert!(!p.cli().arg("setup").output().unwrap().status.success());
        assert_eq!(fs::read_to_string(&cfg).unwrap(), invalid);
        assert!(!p.0.join(".claude").exists());
    }
    fs::remove_file(&cfg).unwrap();
    symlink("other", &cfg).unwrap();
    assert!(!p.cli().arg("setup").output().unwrap().status.success());
    assert!(!p.0.join(".codex/other").exists());
}
