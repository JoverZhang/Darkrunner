use crate::{Result, driver::protocol::OBJECT, paths, require};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

pub struct ObjectStore {
    root: PathBuf,
}
pub struct Stage {
    path: PathBuf,
    file: File,
    hash: Sha256,
}

fn check_hash(value: &str) -> Result<()> {
    require(
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "digest",
    )
}

impl ObjectStore {
    pub fn checked(store: &Path) -> Result<Self> {
        let root = paths::relative(store, "objects")?;
        if paths::metadata(&root)?.is_some() {
            paths::private_dir(&root, false)?;
        }
        Ok(Self { root })
    }

    pub fn verify(&self, digest: &str) -> Result<bool> {
        check_hash(digest)?;
        let path = self.root.join(digest);
        if paths::metadata(&path)?.is_none() {
            return Ok(false);
        }
        let mut file = paths::regular(&path, false)?;
        require(file.metadata()?.len() <= OBJECT, "object_corrupt")?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        require(hex::encode(hash.finalize()) == digest, "object_corrupt")?;
        Ok(true)
    }

    fn stage_path(&self, key: &str) -> Result<PathBuf> {
        check_hash(key)?;
        Ok(self.root.join(format!(".pending-{key}")))
    }

    pub fn clear_stale(&self, key: &str) -> Result<()> {
        let path = self.stage_path(key)?;
        if paths::metadata(&path)?.is_some() {
            // A previous writer exited before the atomic rename.
            paths::regular(&path, false)?;
            fs::remove_file(&path)?;
        }
        Ok(())
    }

    pub fn stage(&self, key: &str) -> Result<Stage> {
        let path = self.stage_path(key)?;
        paths::private_dir(&self.root, true)?;
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        Ok(Stage {
            path,
            file,
            hash: Sha256::new(),
        })
    }

    pub fn publish(&self, stage: &Stage, digest: &str) -> Result<()> {
        if !self.verify(digest)? {
            fs::rename(&stage.path, self.root.join(digest))?;
        }
        Ok(())
    }
}
impl Stage {
    pub fn append(&mut self, bytes: &[u8]) -> Result<()> {
        self.file.write_all(bytes)?;
        self.hash.update(bytes);
        Ok(())
    }
    pub fn digest(&mut self) -> Result<String> {
        self.file.sync_all()?;
        Ok(hex::encode(self.hash.finalize_reset()))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
