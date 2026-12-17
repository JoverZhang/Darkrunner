use crate::{Error, Result, require};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

pub fn absolute(path: &Path) -> Result<PathBuf> {
    let mut checked = std::env::current_dir()?;
    for part in path.components() {
        match part {
            Component::RootDir => checked = PathBuf::from("/"),
            Component::CurDir => continue,
            Component::Normal(piece) => checked.push(piece),
            _ => return Err(Error("path")),
        }
        if let Some(meta) = metadata(&checked)? {
            require(!meta.is_symlink(), "path")?;
        }
    }
    Ok(checked)
}

pub fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn private_dir(path: &Path, create: bool) -> Result<()> {
    if create {
        DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    }
    let meta = path.symlink_metadata()?;
    // SAFETY: geteuid has no preconditions or side effects.
    require(
        meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
        "private_directory",
    )
}

pub fn regular(path: &Path, create: bool) -> Result<File> {
    if let Some(m) = metadata(path)? {
        require(m.is_file() && m.nlink() == 1, "file_alias")?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    require(m.is_file() && m.nlink() == 1, "file_alias")?;
    Ok(file)
}

pub fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>> {
    let file = regular(path, false)?;
    require(file.metadata()?.len() <= max as u64, "input_limit")?;
    let mut out = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut out)?;
    require(out.len() <= max, "input_limit")?;
    Ok(out)
}
pub fn relative(root: &Path, name: &str) -> Result<PathBuf> {
    require(
        !name.is_empty()
            && name
                .split('/')
                .all(|s| !matches!(s, "" | "." | "..") && !s.contains('\0')),
        "path",
    )?;
    absolute(&root.join(name))
}

pub fn disjoint(input: &Path, store: &Path) -> Result<(PathBuf, PathBuf)> {
    let input = absolute(input)?;
    let store = absolute(store)?;
    require(
        !input.starts_with(&store) && !store.starts_with(&input),
        "overlap",
    )?;
    Ok((input, store))
}
