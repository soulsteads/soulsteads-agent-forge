//! An exact Forge config snapshot and the shared publication path for native
//! settings edits. The directory lock also coordinates the CLI with the service.
use crate::{safety, settings};
use anyhow::{Result, ensure};
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{ffi::OsStr, fs::File, io::Write, os::unix::fs::MetadataExt, path::Path};

pub(crate) struct ConfigFile<'a> {
    home: &'a Path,
    directory: File,
    name: &'static OsStr,
    identity: safety::FileIdentity,
    pub(crate) bytes: Vec<u8>,
}

impl<'a> ConfigFile<'a> {
    pub(crate) fn open(home: &'a Path, edit: bool) -> Result<Self> {
        let directory = safety::directory(home)?;
        let metadata = directory.metadata()?;
        ensure!(
            metadata.uid() == rustix::process::geteuid().as_raw() && metadata.mode() & 0o022 == 0,
            "Forge home must be owner-controlled"
        );
        if edit {
            fs::flock(&directory, FlockOperation::NonBlockingLockExclusive)?;
        }
        Self::check_restore(home, &directory)?;
        let name = OsStr::new(settings::CONFIG_FILE);
        let (bytes, identity) = safety::read_private_at(&directory, name)?;
        Ok(Self {
            home,
            directory,
            name,
            identity,
            bytes,
        })
    }

    fn check_restore(home: &Path, directory: &File) -> Result<()> {
        let marker = settings::restore_marker(home);
        ensure!(
            matches!(
                fs::statat(
                    directory,
                    marker.file_name().expect("fixed restore marker"),
                    AtFlags::SYMLINK_NOFOLLOW,
                ),
                Err(rustix::io::Errno::NOENT)
            ),
            "restore incomplete; finish recovery first"
        );
        Ok(())
    }

    pub(crate) fn verify(&self) -> Result<()> {
        let rebound = safety::directory(self.home)?;
        let before = self.directory.metadata()?;
        let after = rebound.metadata()?;
        ensure!(
            (before.dev(), before.ino()) == (after.dev(), after.ino()),
            "Forge home changed since the config was read"
        );
        Self::check_restore(self.home, &rebound)?;
        let (bytes, identity) = safety::read_private_at(&rebound, self.name)?;
        ensure!(
            identity == self.identity && bytes == self.bytes,
            "Forge config changed since it was read"
        );
        Ok(())
    }

    pub(crate) fn confirmation(&self, store_confirmation: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(b"soulsteads-forge-settings-review-v1\0");
        hash.update(store_confirmation.as_bytes());
        hash.update(self.identity.dev.to_be_bytes());
        hash.update(self.identity.ino.to_be_bytes());
        hash.update(self.identity.ctime_sec.to_be_bytes());
        hash.update(self.identity.ctime_nsec.to_be_bytes());
        hash.update(Sha256::digest(&self.bytes));
        format!("{:x}", hash.finalize())
    }

    pub(crate) fn stage<'b>(&'b self, bytes: &'b [u8]) -> Result<StagedConfig<'a, 'b>> {
        ensure!(
            bytes.len() as u64 <= safety::MAX_PRIVATE_BYTES,
            "Forge config exceeds its size limit"
        );
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce)
            .map_err(|_| anyhow::anyhow!("random source unavailable"))?;
        let name = format!(".config.json.edit-{:032x}", u128::from_be_bytes(nonce));
        let file = File::from(fs::openat(
            &self.directory,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        let mut staged = StagedConfig {
            source: self,
            file,
            name,
            bytes,
        };
        fs::fchmod(&staged.file, Mode::RUSR | Mode::WUSR)?;
        staged.file.write_all(bytes)?;
        staged.file.sync_all()?;
        Ok(staged)
    }
}

pub(crate) struct StagedConfig<'a, 'b> {
    source: &'b ConfigFile<'a>,
    file: File,
    name: String,
    bytes: &'b [u8],
}

impl StagedConfig<'_, '_> {
    pub(crate) fn publish(self) -> Result<()> {
        let source = self.source;
        source.verify()?;
        safety::rebind_entry(&source.directory, &self.file, OsStr::new(&self.name))?;
        fs::renameat(
            &source.directory,
            self.name.as_str(),
            &source.directory,
            source.name,
        )?;
        source.directory.sync_all()?;
        let current_dir = safety::directory(source.home)?;
        safety::rebind_entry(&current_dir, &self.file, source.name)?;
        let (saved, _) = safety::read_private_at(&current_dir, source.name)?;
        ensure!(
            saved == self.bytes,
            "Forge config publication could not be confirmed"
        );
        Ok(())
    }
}

impl Drop for StagedConfig<'_, '_> {
    fn drop(&mut self) {
        let directory = &self.source.directory;
        // Only clean up the file created by this edit. If the name was
        // published or replaced, leave whatever is there now alone.
        if safety::rebind_entry(directory, &self.file, OsStr::new(&self.name)).is_ok() {
            let _ = fs::unlinkat(directory, self.name.as_str(), AtFlags::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandons_a_replaced_stage_without_removing_its_replacement() {
        let home = tempfile::tempdir().unwrap();
        crate::core::init(home.path()).unwrap();
        let source = ConfigFile::open(home.path(), true).unwrap();
        let staged = source.stage(&source.bytes).unwrap();
        let path = home.path().join(&staged.name);
        std::fs::remove_file(&path).unwrap();
        safety::write_new(&path, b"unrelated replacement").unwrap();
        assert!(staged.publish().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"unrelated replacement");
        assert_eq!(
            safety::read_private(&settings::config_file(home.path())).unwrap(),
            source.bytes
        );
    }
}
