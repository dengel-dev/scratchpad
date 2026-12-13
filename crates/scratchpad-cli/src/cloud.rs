//! Opt-in transport. Never follow redirects or print capability URLs in errors.
use super::{parse_args, Args};
use scratchpad_core::{
    sharing::{checked, extends, valid_task, MAX_BYTES, MAX_TTL},
    write,
};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::ExitCode,
    time::Duration,
};

const ORIGIN: &str = "https://cloud.scratchpad.md";
const INVALID: &str = "invalid Scratchpad link (include the private fragment)";
type Result<T> = std::result::Result<T, String>;

fn origin() -> Result<String> {
    if !cfg!(debug_assertions) {
        return Ok(ORIGIN.into());
    }
    // Only loopback may replace the production origin for testing.
    match std::env::var("SCRATCHPAD_TEST_ORIGIN") {
        Ok(url)
            if url
                .strip_prefix("http://127.0.0.1:")
                .is_some_and(|p| p.parse::<u16>().is_ok()) =>
        {
            Ok(url)
        }
        Ok(_) => Err("test origin must use loopback".into()),
        _ => Ok(ORIGIN.into()),
    }
}
fn request(method: &str, url: &str) -> ureq::Request {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(30))
        .build()
        .request(method, url)
}
fn response(
    r: std::result::Result<ureq::Response, ureq::Error>,
    status: u16,
) -> Result<ureq::Response> {
    let code =
        match r {
            Ok(res) if res.status() == status => return Ok(res),
            Ok(res) => res.status(),
            Err(ureq::Error::Status(n, _)) => n,
            Err(_) => return Err(
                "Scratchpad Cloud connection failed. Check the current pad before retrying a write"
                    .into(),
            ),
        };
    Err(match code {
        403 => "link does not grant this operation",
        404 => "pad missing, expired, closed or invalid link",
        409 | 412 => "pad changed. Read the current history and reconcile before retrying",
        413 => "Scratchpad exceeds 256 KiB",
        422 => "document rejected. Check lint, task identity and credentials",
        429 => "rate limit reached. Try again later",
        _ => return Err(format!("Scratchpad Cloud returned HTTP {code}")),
    }
    .into())
}
fn body(res: ureq::Response) -> Result<String> {
    let mut s = String::new();
    res.into_reader()
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut s)
        .map_err(|_| "invalid response")?;
    if s.len() > MAX_BYTES {
        return Err("oversized response".into());
    }
    Ok(s)
}
fn key(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn token(s: &str, role: &str) -> bool {
    s.strip_prefix(role).is_some_and(key)
}
pub fn remote(s: &str) -> bool {
    s == "@cloud" || s.contains("://")
}
pub fn label(s: &str) -> &str {
    if remote(s) {
        "shared pad"
    } else {
        s
    }
}

struct Link {
    url: String,
    token: String,
    task: String,
}
impl Link {
    fn parse(input: &str) -> Result<Self> {
        let from_env;
        let s = if input == "@cloud" {
            from_env =
                std::env::var("SCRATCHPAD_URL").map_err(|_| "set SCRATCHPAD_URL to use @cloud")?;
            from_env.as_str()
        } else {
            input
        };
        let (url, secret) = s.split_once('#').ok_or(INVALID)?;
        let tail = url
            .strip_prefix(&format!("{}/v1/pads/", origin()?))
            .ok_or(INVALID)?;
        let (id, task) = tail
            .strip_suffix(".md")
            .and_then(|v| v.split_once('/'))
            .ok_or(INVALID)?;
        if !key(id) || !valid_task(task) || !["r.", "w.", "o."].iter().any(|r| token(secret, r)) {
            return Err(INVALID.into());
        }
        Ok(Self {
            url: url.into(),
            token: secret.into(),
            task: task.into(),
        })
    }
    fn req(&self, method: &str) -> ureq::Request {
        request(method, &self.url).set("Authorization", &format!("Bearer {}", self.token))
    }
    fn get(&self) -> Result<(String, String)> {
        let res = response(self.req("GET").call(), 200)?;
        let tag = res.header("ETag").ok_or("missing ETag")?.to_owned();
        let text = body(res)?;
        if checked(&text)?.front_matter.task_id != self.task {
            return Err("task mismatch".into());
        }
        Ok((text, tag))
    }
    fn put(&self, text: &str, tag: &str) -> Result<()> {
        if checked(text)?.front_matter.task_id != self.task {
            return Err("task mismatch".into());
        }
        response(
            self.req("PUT")
                .set("Content-Type", "text/markdown")
                .set("If-Match", tag)
                .send_string(text),
            204,
        )?;
        Ok(())
    }
}

pub(super) fn bound_task() -> Result<String> {
    let link = Link::parse("@cloud")?;
    if link.token.starts_with("o.") {
        return Err("give the agent a read or edit link, never an owner link".into());
    }
    Ok(link.task)
}

/// Preserve the ETag of exactly the input used for validation and mutation.
pub struct Input {
    pub text: String,
    remote: Option<(Link, String)>,
}
impl Input {
    pub fn load(path: &str) -> Result<Self> {
        if remote(path) {
            let link = Link::parse(path)?;
            let (text, tag) = link.get()?;
            Ok(Self {
                text,
                remote: Some((link, tag)),
            })
        } else {
            Ok(Self {
                text: super::read_file(path)?,
                remote: None,
            })
        }
    }
    pub fn save(self, path: &str, text: &str) -> Result<()> {
        if let Some((link, tag)) = self.remote {
            link.put(text, &tag)
        } else {
            let _guard = lock_unchanged(Path::new(path), &self.text)?;
            super::write_file(path, text)
        }
    }
}

fn seconds(value: &str) -> Result<u64> {
    let err = "use --ttl 30m, 24h or 7d (1s to 7d)";
    let (n, factor) = ["s", "m", "h", "d"]
        .iter()
        .zip([1, 60, 3600, 86400])
        .find_map(|(unit, m)| value.strip_suffix(unit).map(|v| (v, m)))
        .ok_or(err)?;
    n.parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(factor))
        .filter(|n| (1..=MAX_TTL).contains(n))
        .ok_or_else(|| err.into())
}
#[derive(Deserialize)]
struct Created {
    id: String,
    read: String,
    edit: String,
    owner: String,
    expires: u64,
}

pub fn publish(text: &str, args: &Args) -> Result<ExitCode> {
    let task = checked(text)?.front_matter.task_id;
    let ttl = seconds(args.get("ttl").unwrap_or("24h"))?;
    let endpoint = format!("{}/v1/pads", origin()?);
    let res = response(
        request("POST", &endpoint)
            .set("X-Scratchpad-TTL", &ttl.to_string())
            .set("Content-Type", "text/markdown")
            .send_string(text),
        201,
    )?;
    let c: Created = serde_json::from_str(&body(res)?).map_err(|_| "invalid create response")?;
    if !key(&c.id) || !token(&c.read, "r.") || !token(&c.edit, "w.") || !token(&c.owner, "o.") {
        return Err("invalid create response".into());
    }
    let base = format!("{endpoint}/{}/{task}.md", c.id);
    let read = format!("{base}#{}", c.read);
    let edit = format!("{base}#{}", c.edit);
    let owner = format!("{base}#{}", c.owner);
    if args.has("json") {
        println!(
            "{}",
            serde_json::json!({"read":read,"edit":edit,"owner":owner,"expires":c.expires,"filename":format!("{task}.md")})
        );
    } else {
        eprintln!("Private links. Send only the needed link. Keep the owner link for close.");
        println!("Read   {read}\nEdit   {edit}\nOwner  {owner}\nLifetime  {ttl}s");
    }
    Ok(ExitCode::SUCCESS)
}

fn local(path: &str) -> Result<String> {
    if remote(path) {
        return Err("expected a local .md file".into());
    }
    let p = Path::new(path);
    let meta = fs::symlink_metadata(p).map_err(|_| "cannot inspect file")?;
    if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
        return Err("expected a regular file up to 256 KiB".into());
    }
    let text = super::read_file(path)?;
    let name = format!("{}.md", checked(&text)?.front_matter.task_id);
    if p.file_name().and_then(|v| v.to_str()) != Some(&name) {
        return Err(format!("use the task filename {name}"));
    }
    Ok(text)
}

// A competing append or pull may have changed the local history while we
// were fetching or validating. Lock the revision and re-read after locking.
// An old descriptor after a concurrent rename must never permit a stale write.
pub(super) fn lock_unchanged(path: &Path, expected: &str) -> Result<fs::File> {
    let file = fs::File::open(path).map_err(|_| "cannot open local task")?;
    fs2::FileExt::lock_exclusive(&file).map_err(|_| "cannot lock local task")?;
    let changed = "local file changed, read the current history before retrying";
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let a = file.metadata().map_err(|_| changed)?;
        let b = path.metadata().map_err(|_| changed)?;
        if a.ino() != b.ino() || a.dev() != b.dev() {
            return Err(changed.into());
        }
    }
    if fs::read_to_string(path).map_err(|_| changed)? != expected {
        return Err(changed.into());
    }
    Ok(file)
}

fn pull(link: Link, dir: &Path, update: bool) -> Result<()> {
    let (text, _) = link.get()?;
    fs::create_dir_all(dir).map_err(|_| "cannot create destination directory")?;
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return Err("destination must be a directory, not a symlink".into());
    }
    let path = dir.join(format!("{}.md", link.task));
    let previous = match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && update => {
            let old = local(path.to_str().ok_or("unsupported path")?)?;
            extends(&old, &text)?;
            Some(old)
        }
        Ok(_) => {
            return Err(
                "destination exists. Use --update for a fast-forward or --dir for a fresh copy"
                    .into(),
            )
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("cannot inspect destination".into()),
    };
    let tmp = dir.join(format!(".{}.{}.part", link.task, std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&tmp)
        .map_err(|_| "cannot stage local handoff")?;
    let result = (|| -> Result<()> {
        file.write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| "cannot save local handoff")?;
        if let Some(old) = previous {
            let _guard = lock_unchanged(&path, &old)?;
            fs::rename(&tmp, &path).map_err(|_| "cannot update local handoff")?;
        } else {
            fs::hard_link(&tmp, &path).map_err(|_| "cannot create local handoff")?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(tmp);
    result?;
    println!("{}", path.display());
    Ok(())
}

pub fn run(cmd: &str, argv: &[String]) -> Result<ExitCode> {
    let a = parse_args(argv)?;
    let (count, allowed): (_, &[_]) = match cmd {
        "share" => (1, &["ttl", "json"]),
        "create" => (
            0,
            &["cloud", "task", "agent", "run", "objective", "ttl", "json"],
        ),
        "push" => (2, &[]),
        "pull" => (1, &["dir", "update"]),
        "close" => (1, &[]),
        _ => unreachable!(),
    };
    if a.flags
        .iter()
        .enumerate()
        .any(|(i, (key, _))| a.flags[..i].iter().any(|(k, _)| k == key))
        || a.positional.len() != count
        || a.flags.iter().any(|(k, _)| !allowed.contains(&k.as_str()))
    {
        return Err("unexpected arguments. See scratchpad --help".into());
    }
    match cmd {
        "share" => return publish(&local(&a.positional[0])?, &a),
        "create" => {
            if !a.has("cloud") {
                return Err("use create --cloud or init for a local file".into());
            }
            let task = a
                .get("task")
                .filter(|s| valid_task(s))
                .ok_or("set --task to a valid task ID")?;
            let text = write::scaffold(
                task,
                a.get("run").unwrap_or("r01"),
                a.get("agent").unwrap_or("agent"),
                a.get("objective").unwrap_or(""),
            );
            return publish(&text, &a);
        }
        "push" => {
            let text = local(&a.positional[0])?;
            let link = Link::parse(&a.positional[1])?;
            let (prior, tag) = link.get()?;
            extends(&prior, &text)?;
            link.put(&text, &tag)?;
            println!("updated {}.md", link.task);
        }
        "pull" => pull(
            Link::parse(&a.positional[0])?,
            Path::new(a.get("dir").unwrap_or(".scratchpad")),
            a.has("update"),
        )?,
        "close" => {
            let link = Link::parse(&a.positional[0])?;
            response(link.req("DELETE").call(), 204)?;
            println!("closed {}.md", link.task);
        }
        _ => unreachable!(),
    }
    Ok(ExitCode::SUCCESS)
}
