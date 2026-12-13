//! One sealed object per pad. The random owner secret stays with the client.
//! An owner can derive a writer, and a writer a reader, never in reverse.
//! The public id is a separate, domain-separated digest of the reader key.
use axum::http::StatusCode as Code;
use ring::{
    aead, digest,
    rand::{SecureRandom, SystemRandom},
};
use scratchpad_core::sharing::{checked, extends, MAX_BYTES};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Code>;
const IO: Code = Code::INTERNAL_SERVER_ERROR;
const MISSING: Code = Code::NOT_FOUND;
const LIMIT: usize = 1024;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_secs()
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| IO)?;
    Ok(bytes)
}
fn hex(input: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(input.len() * 2);
    for b in input {
        write!(&mut out, "{b:02x}").unwrap();
    }
    out
}
fn derive(label: &str, secret: &[u8]) -> [u8; 32] {
    let mut ctx = digest::Context::new(&digest::SHA256);
    ctx.update(label.as_bytes());
    ctx.update(secret);
    ctx.finish().as_ref().try_into().unwrap()
}
fn etag(data: &[u8]) -> String {
    format!("\"{}\"", hex(&derive("etag", data)))
}

pub struct Access {
    pub id: String,
    role: u8,
    reader: [u8; 32],
}
impl Access {
    fn new(role: u8, mut secret: [u8; 32]) -> Self {
        if role == b'o' {
            secret = derive("writer", &secret)
        }
        if role != b'r' {
            secret = derive("reader", &secret)
        }
        Self {
            id: hex(&derive("pad", &secret)),
            role,
            reader: secret,
        }
    }
    pub fn from_token(token: &str, id: &str) -> Result<Self> {
        let raw = token.as_bytes();
        if raw.len() != 66
            || !matches!(raw[0], b'o' | b'w' | b'r')
            || raw[1] != b'.'
            || !raw[2..].iter().all(u8::is_ascii_hexdigit)
        {
            return Err(MISSING);
        }
        let mut secret = [0; 32];
        for (i, b) in secret.iter_mut().enumerate() {
            *b = u8::from_str_radix(&token[2 + i * 2..4 + i * 2], 16).map_err(|_| MISSING)?;
        }
        let access = Self::new(raw[0], secret);
        if access.id != id {
            return Err(MISSING);
        }
        Ok(access)
    }
    fn key(&self) -> Result<aead::LessSafeKey> {
        let k = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &derive("storage", &self.reader))
            .map_err(|_| IO)?;
        Ok(aead::LessSafeKey::new(k))
    }
}
pub struct Store(pub PathBuf);
pub struct Snapshot {
    pub text: String,
    pub etag: String,
    pub expires: u64,
}

impl Store {
    // Separate opens ensure atomic compare-and-swap even during rolling deploys.
    fn lock(&self) -> Result<File> {
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.join(".lock"))
            .map_err(|_| IO)?;
        fs2::FileExt::lock_exclusive(&f).map_err(|_| IO)?;
        Ok(f)
    }
    fn path(&self, access: &Access) -> PathBuf {
        self.0.join(format!("{}.pad", access.id))
    }
    fn write(&self, access: &Access, name: &str, text: &str, expires: u64) -> Result<String> {
        let nonce = random::<12>()?;
        let mut data = text.as_bytes().to_vec();
        let aad = format!("{expires}/{name}");
        access
            .key()?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad.as_bytes()),
                &mut data,
            )
            .map_err(|_| IO)?;
        let tmp = self.0.join(".pending");
        let mut file = File::create(&tmp).map_err(|_| IO)?;
        file.write_all(&expires.to_be_bytes())
            .and_then(|_| file.write_all(&nonce))
            .and_then(|_| file.write_all(&data))
            .and_then(|_| file.sync_all())
            .map_err(|_| IO)?;
        if now() >= expires {
            let _ = fs::remove_file(&tmp);
            return Err(MISSING);
        }
        fs::rename(tmp, self.path(access)).map_err(|_| IO)?;
        self.sync()?;
        Ok(etag(&data))
    }
    fn sync(&self) -> Result<()> {
        File::open(&self.0)
            .and_then(|f| f.sync_all())
            .map_err(|_| IO)
    }
    fn load(&self, access: &Access, name: &str) -> Result<Snapshot> {
        let path = self.path(access);
        let mut obj = fs::read(&path).map_err(|_| MISSING)?;
        if obj.len() < 36 || obj.len() > MAX_BYTES + 36 {
            return Err(IO);
        }
        let expires = u64::from_be_bytes(obj[..8].try_into().unwrap());
        if now() >= expires {
            let _ = fs::remove_file(path);
            return Err(MISSING);
        }
        let nonce = aead::Nonce::assume_unique_for_key(obj[8..20].try_into().unwrap());
        let aad = format!("{expires}/{name}");
        let tag = etag(&obj[20..]);
        let plain = access
            .key()?
            .open_in_place(nonce, aead::Aad::from(aad.as_bytes()), &mut obj[20..])
            .map_err(|_| MISSING)?;
        Ok(Snapshot {
            text: String::from_utf8(plain.to_vec()).map_err(|_| IO)?,
            etag: tag,
            expires,
        })
    }
    pub fn create(&self, text: String, ttl: u64) -> Result<serde_json::Value> {
        let task = checked(&text)
            .map_err(|_| Code::UNPROCESSABLE_ENTITY)?
            .front_matter
            .task_id;
        let name = format!("{task}.md");
        let owner = random::<32>()?;
        let access = Access::new(b'o', owner);
        let _lock = self.lock()?;
        let count = fs::read_dir(&self.0)
            .map_err(|_| IO)?
            .take(LIMIT + 1)
            .count();
        if count > LIMIT || self.path(&access).exists() {
            return Err(Code::SERVICE_UNAVAILABLE);
        }
        let expires = now() + ttl;
        self.write(&access, &name, &text, expires)?;
        Ok(
            serde_json::json!({"id":access.id,"expires":expires,"read":format!("r.{}",hex(&access.reader)),
            "edit":format!("w.{}",hex(&derive("writer",&owner))),"owner":format!("o.{}",hex(&owner))}),
        )
    }
    pub fn get(&self, access: &Access, name: &str) -> Result<Snapshot> {
        let _lock = self.lock()?;
        self.load(access, name)
    }
    pub fn update(
        &self,
        access: &Access,
        name: &str,
        expected: Option<String>,
        text: String,
    ) -> Result<String> {
        if access.role == b'r' {
            return Err(Code::FORBIDDEN);
        }
        let expected = expected.ok_or(Code::PRECONDITION_REQUIRED)?;
        let old = self.get(access, name)?;
        if expected != old.etag {
            return Err(Code::PRECONDITION_FAILED);
        }
        extends(&old.text, &text).map_err(|_| Code::CONFLICT)?;
        let _lock = self.lock()?;
        let current = self.load(access, name)?;
        if current.etag != expected {
            return Err(Code::PRECONDITION_FAILED);
        }
        self.write(access, name, &text, current.expires)
    }
    pub fn close(&self, access: &Access, name: &str) -> Result<()> {
        if access.role != b'o' {
            return Err(Code::FORBIDDEN);
        }
        let _lock = self.lock()?;
        self.load(access, name)?;
        fs::remove_file(self.path(access)).map_err(|_| IO)?;
        self.sync()
    }
    pub fn sweep(&self) -> Result<()> {
        let _lock = self.lock()?;
        let pending = self.0.join(".pending");
        if pending.exists() {
            fs::remove_file(pending).map_err(|_| IO)?;
        }
        let current = now();
        for entry in fs::read_dir(&self.0).map_err(|_| IO)? {
            let path = entry.map_err(|_| IO)?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("pad") {
                continue;
            }
            let mut stamp = [0; 8];
            File::open(&path)
                .and_then(|mut f| f.read_exact(&mut stamp))
                .map_err(|_| IO)?;
            if u64::from_be_bytes(stamp) <= current {
                fs::remove_file(path).map_err(|_| IO)?;
            }
        }
        Ok(())
    }
}
