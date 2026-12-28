//! A private, one-use desktop handoff for a fresh, user-owned installation.
//!
//! Only a trusted installer may publish a fresh, random *registration-only*
//! ticket. The product binds it to its own pending first-owner verifier. It
//! must never be a session, host API key, login or manual enrollment code.
//! Use only in a product-owned private directory with trusted ancestors.
//! File and application authorization remain separate. The landing request
//! only exchanges a ticket, it cannot create an owner or issue a session.
//! The product must authenticate the subsequent same-origin application
//! request and atomically validate the original enrollment at commit.

use rustix::{
    fs::{flock, open, openat, unlinkat, AtFlags, FlockOperation, Mode, OFlags},
    process::geteuid,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;

pub const FILE: &str = "open-setup.html";
pub const PATH: &str = "/setup/open";
const TTL: u64 = 15 * 60;
const MAX: u64 = 4096;
const FLAGS: OFlags = OFlags::NOFOLLOW
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK);

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid private setup launcher")
}

fn now() -> io::Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid())?
        .as_secs())
}

fn private_dir(path: &Path) -> io::Result<File> {
    if !path.is_absolute() {
        return Err(invalid());
    }
    let dir = File::from(open(
        path,
        FLAGS | OFlags::RDONLY | OFlags::DIRECTORY,
        Mode::empty(),
    )?);
    let info = dir.metadata()?;
    if info.uid() != geteuid().as_raw() || info.mode() & 0o777 != 0o700 {
        return Err(invalid());
    }
    Ok(dir)
}

fn open_launcher(dir: &File) -> io::Result<File> {
    Ok(File::from(openat(
        dir,
        FILE,
        FLAGS | OFlags::RDONLY | OFlags::NOCTTY,
        Mode::empty(),
    )?))
}

fn read(dir: &File) -> io::Result<String> {
    let file = open_launcher(dir)?;
    let info = file.metadata()?;
    if !info.is_file()
        || info.nlink() != 1
        || info.uid() != geteuid().as_raw()
        || info.mode() & 0o777 != 0o600
        || info.len() > MAX
    {
        return Err(invalid());
    }
    let mut content = String::new();
    file.take(MAX + 1).read_to_string(&mut content)?;
    if content.len() as u64 != info.len() {
        return Err(invalid());
    }
    Ok(content)
}

fn document(port: u16, ticket: &str, until: u64, product: &str) -> io::Result<String> {
    if port < 1024
        || !(1..=48).contains(&product.len())
        || !product
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !(32..=128).contains(&ticket.len())
        || !ticket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(invalid());
    }
    let action = format!("http://127.0.0.1:{port}{PATH}");
    Ok(format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="soulsteads-product" content="{product}">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action {action}; script-src 'sha256-h+RtSTS6nSnM+GB5iNHo7CH3rzIKJDDZw+MXssV6YqE='">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Open Soulsteads setup</title></head>
<body><p>Opening your private setup page…</p>
<form method="post" action="{action}" autocomplete="off" data-until="{until}">
<input type="hidden" name="ticket" value="{ticket}">
<button>Open setup</button></form>
<script>const form=document.forms[0];if(Date.now()<Number(form.dataset.until)*1000){{form.requestSubmit()}}else{{form.remove();document.querySelector('p').textContent='Setup expired. Reopen setup on this computer.'}}</script>
</body></html>
"#
    ))
}

/// Write once, with no authority in the path, arguments or browser URL.
/// All legitimate writers must use the product's first-owner lock.
pub fn publish(dir: &Path, port: u16, ticket: &str, product: &str) -> io::Result<PathBuf> {
    let content = document(
        port,
        ticket,
        now()?.checked_add(TTL).ok_or_else(invalid)?,
        product,
    )?;
    let root = private_dir(dir)?;
    let temp = format!(".setup-{}.tmp", random_token()?);
    let mut file = File::from(openat(
        &root,
        temp.as_str(),
        FLAGS | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
        Mode::RUSR | Mode::WUSR,
    )?);
    let staged = (|| -> io::Result<()> {
        if file.metadata()?.mode() & 0o777 != 0o600 {
            return Err(invalid());
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        rustix::fs::renameat_with(
            &root,
            temp.as_str(),
            &root,
            FILE,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
        {
            rustix::fs::linkat(&root, temp.as_str(), &root, FILE, AtFlags::empty())?;
            unlinkat(&root, temp.as_str(), AtFlags::empty())?;
        }
        Ok(())
    })();
    if let Err(error) = staged {
        let _ = unlinkat(&root, temp.as_str(), AtFlags::empty());
        return Err(error);
    }
    root.sync_all()?;
    if read(&root)? != content {
        return Err(invalid());
    }
    Ok(dir.join(FILE))
}

fn random_token() -> io::Result<String> {
    let mut random = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    Ok(format!("{:x}", Sha256::digest(random)))
}

/// Restrict the one exceptional, otherwise unauthenticated form navigation.
/// The caller must additionally require POST, exactly PATH without query or
/// absolute authority, a bounded body, a real direct loopback listener and a
/// pending fresh registration. Null Origin alone conveys no authority.
pub fn permits_open<'a>(
    fresh_local: bool,
    port: u16,
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> bool {
    if !fresh_local || port < 1024 {
        return false;
    }
    let expected = format!("127.0.0.1:{port}");
    let mut host = false;
    let mut origin = false;
    let mut form = false;
    for (name, value) in headers {
        match name.to_ascii_lowercase().as_str() {
            "host" if !host && value == expected.as_bytes() => host = true,
            "origin" if !origin && value == b"null" => origin = true,
            "content-type"
                if !form && value.eq_ignore_ascii_case(b"application/x-www-form-urlencoded") =>
            {
                form = true
            }
            "host" | "origin" | "content-type" | "forwarded" | "via" | "x-real-ip"
            | "x-original-url" | "x-rewrite-url" | "x-original-host" | "x-workspace-user" => {
                return false
            }
            name if name.starts_with("x-forwarded-") => return false,
            "sec-fetch-mode" if value != b"navigate" => return false,
            "sec-fetch-dest" if value != b"document" => return false,
            _ => {}
        }
    }
    host && origin && form
}

enum Stage {
    Pending,
    Exchanged([u8; 32]),
    Closed,
}

/// One pending local invitation per product instance. Secret material has
/// no Debug or serialization implementation. Do not reconstruct on request.
pub struct Registration {
    root: File,
    port: u16,
    product: String,
    ticket: String,
    until: u64,
    deadline: Instant,
    stage: Mutex<Stage>,
}

impl Registration {
    /// Discover only the loopback port of a private, unexpired launcher for
    /// this product. The desktop must validate the exact document again when
    /// opening it. This read never exchanges a ticket or extends its lifetime.
    #[allow(dead_code)] // Services with a known port only need load().
    pub fn pending_port(dir: &Path, product: &str) -> io::Result<Option<u16>> {
        Ok(Self::read_bound(dir, None, product)?.map(|registration| registration.port))
    }

    /// A missing or expired launcher cannot authorize a new registration.
    /// Reading it again on restart does not extend its original deadline.
    pub fn load(dir: &Path, port: u16, product: &str) -> io::Result<Option<Self>> {
        Self::read_bound(dir, Some(port), product)
    }

    fn read_bound(dir: &Path, expected: Option<u16>, product: &str) -> io::Result<Option<Self>> {
        let root = private_dir(dir)?;
        let content = match read(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        let field = |key: &str| {
            content
                .split_once(key)
                .and_then(|(_, value)| value.split_once('"'))
                .map(|(value, _)| value)
                .ok_or_else(invalid)
        };
        let ticket = field("name=\"ticket\" value=\"")?;
        let until: u64 = field("data-until=\"")?.parse().map_err(|_| invalid())?;
        let port = field("<form method=\"post\" action=\"http://127.0.0.1:")?
            .strip_suffix(PATH)
            .ok_or_else(invalid)?
            .parse::<u16>()
            .map_err(|_| invalid())?;
        if expected.is_some_and(|value| value != port) {
            return Err(invalid());
        }
        if document(port, ticket, until, product)? != content {
            return Err(invalid());
        }
        let current = now()?;
        if !(1..=TTL).contains(&until.saturating_sub(current)) {
            return Ok(None);
        }
        Ok(Some(Self {
            root,
            port,
            product: product.to_owned(),
            ticket: ticket.to_owned(),
            until,
            deadline: Instant::now() + Duration::from_secs(until - current),
            stage: Mutex::new(Stage::Pending),
        }))
    }

    fn active(&self) -> bool {
        Instant::now() < self.deadline
            && now().is_ok_and(|current| (1..=TTL).contains(&self.until.saturating_sub(current)))
    }

    /// For presentation only. Recheck the product's durable owner state.
    pub fn pending(&self) -> bool {
        self.active()
            && self
                .stage
                .lock()
                .is_ok_and(|stage| matches!(*stage, Stage::Pending))
    }

    fn original(&self) -> io::Result<String> {
        let content = read(&self.root)?;
        if content != document(self.port, &self.ticket, self.until, &self.product)? {
            return Err(invalid());
        }
        Ok(content)
    }

    /// Native shells can load these validated bytes in an opaque document.
    /// Never load arbitrary HTML or expose this content to a different app.
    #[allow(dead_code)] // Standalone web services never need the native preview.
    pub fn launcher(&self) -> io::Result<String> {
        if !self.pending() {
            return Err(invalid());
        }
        self.original()
    }

    fn remove_original(&self) -> io::Result<()> {
        let guard = open_launcher(&self.root)?;
        flock(&guard, FlockOperation::NonBlockingLockExclusive)?;
        self.original()?;
        unlinkat(&self.root, FILE, AtFlags::empty())?;
        self.root.sync_all()
    }

    /// Exchange the exact browser POST once. Never echo or log its input.
    /// Only the original form gets the ephemeral grant. No session, account
    /// or product-specific operation is authorized here.
    pub fn exchange(&self, ticket: &str) -> io::Result<Option<String>> {
        let mut stage = self.stage.lock().map_err(|_| invalid())?;
        if !matches!(*stage, Stage::Pending)
            || !self.active()
            || !bool::from(self.ticket.as_bytes().ct_eq(ticket.as_bytes()))
        {
            return Ok(None);
        }
        let grant = random_token()?;
        self.remove_original()?;
        *stage = Stage::Exchanged(Sha256::digest(grant.as_bytes()).into());
        Ok(Some(grant))
    }

    /// Resolve a short-lived form grant in the original process only.
    /// The product must still recheck first-owner authority and consume
    /// its enrollment verifier in its durable account transaction.
    pub fn proof(&self, grant: &str) -> Option<String> {
        if grant.len() != 64 || !self.active() {
            return None;
        }
        let stage = self.stage.lock().ok()?;
        let Stage::Exchanged(expected) = &*stage else {
            return None;
        };
        let presented: [u8; 32] = Sha256::digest(grant.as_bytes()).into();
        bool::from(expected.ct_eq(&presented)).then(|| self.ticket.clone())
    }

    /// Call after successful setup, manual replacement or revocation.
    pub fn finish(&self) {
        if let Ok(mut stage) = self.stage.lock() {
            if matches!(*stage, Stage::Pending) {
                let _ = self.remove_original();
            }
            *stage = Stage::Closed;
        }
    }
}
