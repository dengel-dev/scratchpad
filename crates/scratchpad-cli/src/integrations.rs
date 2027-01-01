//! Project-local integration with Claude Code, Codex and pi. No profile writes.
use super::{
    agents::{flags, regular, replace, safe_parents},
    Args,
};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
const PI: &str = include_str!("pi.ts");
const AGENTS: [(&str, &str); 3] = [
    ("claude", ".claude/settings.local.json"),
    ("codex", ".codex/hooks.json"),
    ("pi", ".pi/extensions/scratchpad.ts"),
];

fn installed(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|p| {
            let Ok(m) = p.join(name).metadata() else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if m.permissions().mode() & 0o111 == 0 {
                    return false;
                }
            }
            m.is_file()
        })
    })
}

fn external(agent: &str, root: &Path) -> bool {
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    let files = match agent {
        "claude" => vec![
            env::var_os("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".claude"))
                .join("settings.json"),
            root.join(".claude/settings.json"),
        ],
        "codex" => {
            let dir = env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex"));
            vec![
                dir.join("hooks.json"),
                dir.join("config.toml"),
                root.join(".codex/config.toml"),
            ]
        }
        _ => vec![env::var_os("PI_CODING_AGENT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".pi/agent"))
            .join("extensions/scratchpad.ts")],
    };
    files.iter().any(|file| {
        file.is_file()
            && fs::read_to_string(file).is_ok_and(|s| {
                s.contains("scratchpad-handoff")
                    || s.contains("scratchpad hook ")
                    || s.contains("scratchpad' hook ")
                    || s.contains("Scratchpad project integration")
            })
    })
}

fn quoted(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}
fn hooks(old: &str, command: &str) -> Result<String> {
    let mut cfg: Value = serde_json::from_str(old).map_err(|_| "invalid JSON in agent settings")?;
    if cfg.get("disableAllHooks") == Some(&Value::Bool(true)) {
        return Err("hooks disabled by project settings".into());
    }
    let invalid = "unexpected hook configuration; existing settings left alone";
    let hooks = cfg
        .as_object_mut()
        .ok_or(invalid)?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(invalid)?;
    for event in ["SessionStart", "Stop"] {
        let entries = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or(invalid)?;
        let entry = json!({"hooks":[{"type":"command","command":command}]});
        if entries.contains(&entry) {
            continue;
        }
        if entries.iter().any(|e| {
            e.to_string().contains("scratchpad-handoff")
                || e.to_string().contains("scratchpad' hook ")
        }) {
            return Err("another Scratchpad hook exists; review it before installing".into());
        }
        entries.push(entry);
    }
    Ok(serde_json::to_string_pretty(&cfg).unwrap() + "\n")
}

pub(super) fn configure(a: &Args, setup: bool) -> Result<()> {
    flags(
        a,
        if setup {
            &["agent", "dir", "dry-run"]
        } else {
            &["agent", "dir"]
        },
    )?;
    if !a.positional.is_empty() {
        return Err("use --dir PROJECT".into());
    }
    let root = Path::new(a.get("dir").unwrap_or("."));
    safe_parents(&root.join("placeholder"))?;
    let root = root
        .canonicalize()
        .map_err(|_| "project directory must already exist")?;
    let bin = env::current_exe().map_err(|_| "cannot locate this CLI")?;
    let clean = |p: &Path| {
        p.to_str()
            .filter(|s| !s.chars().any(char::is_control))
            .map(String::from)
            .ok_or("unsupported path")
    };
    let (exe, project) = (clean(&bin)?, clean(&root)?);
    let mut plan = Vec::new();
    let mut found = false;
    let mut skipped = false;
    for (name, target) in AGENTS {
        if !installed(name) {
            continue;
        }
        found = true;
        if external(name, &root) {
            skipped = true;
            println!("{name}: existing external Scratchpad integration detected, skipped. Check its configuration separately.");
            continue;
        }
        let path = root.join(target);
        safe_parents(&path)?;
        let exists = regular(&path)?;
        let old = if exists {
            fs::read_to_string(&path).map_err(|_| format!("cannot read {target}"))?
        } else {
            String::new()
        };
        let updated = if name == "pi" {
            let args = json!([exe, "hook", "pi", project]);
            let generated = PI.replace("__SCRATCHPAD_ARGS__", &args.to_string());
            if exists && old != generated {
                return Err(format!("refusing to overwrite {target}"));
            }
            generated
        } else {
            let command = format!("{} hook {name} {}", quoted(&exe), quoted(&project));
            hooks(if exists { &old } else { "{}" }, &command)
                .map_err(|e| format!("{target}: {e}"))?
        };
        if updated == old {
            println!("{name}: configured in {target}");
        } else if !setup {
            return Err(format!("{name}: missing hooks; run scratchpad setup"));
        } else {
            plan.push((path, old, updated, exists, target));
        }
    }
    if skipped && !setup {
        return Err("external integrations need a separate check".into());
    }
    if !found {
        println!(
            "No Claude Code, Codex or pi executable found. Using AGENTS.md instructions only."
        );
        return super::agents::instructions(a, setup);
    }
    for (path, old, updated, exists, target) in plan {
        if a.has("dry-run") {
            println!("Would configure {target}");
            continue;
        }
        fs::create_dir_all(path.parent().unwrap()).map_err(|_| "cannot create agent directory")?;
        if regular(&path)? != exists
            || exists && fs::read_to_string(&path).ok().as_ref() != Some(&old)
        {
            return Err("settings changed during setup".into());
        }
        replace(&path, updated.as_bytes())?;
        println!("Configured {target}");
    }
    println!("Restart your agents in this project. Review any trust prompts. In Codex, review SessionStart and Stop in /hooks.");
    Ok(())
}
