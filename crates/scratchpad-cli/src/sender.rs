//! Sender-only owner links stay outside the checkout, keyed by canonical task path.
use super::{agents, cloud, Args};
use ring::digest::{digest, SHA256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

pub(crate) struct Sender {
    path: PathBuf,
    task: String,
    receipt: PathBuf,
    _lock: fs::File,
}

impl Sender {
    pub(crate) fn open(args: &Args) -> Result<Self> {
        if std::env::var_os("SCRATCHPAD_URL").is_some() {
            return Err("unset SCRATCHPAD_URL before selecting a local share".into());
        }
        let (file, task) = agents::target(args)?;
        let path = PathBuf::from(file);
        agents::safe_parents(&path)?;
        let canonical = path.canonicalize().map_err(|_| "cannot resolve task")?;
        let key = digest(&SHA256, canonical.as_os_str().as_encoded_bytes());
        let name: String = key.as_ref().iter().map(|b| format!("{b:02x}")).collect();

        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("set HOME or use share --json with private output")?;
        let dir = home.join(".scratchpad-shares");
        let receipt = dir.join(name);
        agents::safe_parents(&receipt)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if !dir.exists() {
            builder
                .create(&dir)
                .map_err(|_| "cannot create private share directory")?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let info = dir
                .symlink_metadata()
                .map_err(|_| "cannot check share directory")?;
            if !info.is_dir()
                || info.mode() & 0o077 != 0
                || info.uid()
                    != home
                        .metadata()
                        .map_err(|_| "cannot check home directory")?
                        .uid()
            {
                return Err("owner directory must be private (0700)".into());
            }
        }
        let ignore = dir.join(".gitignore");
        if !agents::regular(&ignore)? {
            agents::replace(&ignore, b"*\n")?;
        }
        let lock = dir.join(".lock");
        agents::regular(&lock)?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let guard = options
            .open(lock)
            .map_err(|_| "cannot lock private shares")?;
        fs2::FileExt::try_lock_exclusive(&guard)
            .map_err(|_| "another share operation is active")?;
        Ok(Self {
            path,
            task,
            receipt,
            _lock: guard,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn active(&self) -> Result<Option<String>> {
        if !agents::regular(&self.receipt)? {
            return Ok(None);
        }
        let invalid = "invalid private share receipt";
        let data = fs::read_to_string(&self.receipt).map_err(|_| invalid)?;
        let (expiry, owner) = data.split_once('\n').ok_or(invalid)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "check system clock")?
            .as_secs();
        if expiry.parse::<u64>().map_err(|_| invalid)? <= now {
            self.forget()?;
            return Ok(None);
        }
        cloud::check_owner(owner, &self.task)?;
        Ok(Some(owner.into()))
    }

    pub(crate) fn remember(&self, owner: &str, expiry: u64) -> Result<()> {
        cloud::check_owner(owner, &self.task)?;
        agents::replace(&self.receipt, format!("{expiry}\n{owner}").as_bytes())
    }

    pub(crate) fn forget(&self) -> Result<()> {
        fs::remove_file(&self.receipt).map_err(|_| "cannot remove private receipt".into())
    }
}
