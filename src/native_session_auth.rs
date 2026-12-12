//! Dedicated native fixture credentials. No provider or website credentials enter this module.
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

pub fn nonce() -> Result<String, ()> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| ())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
#[cfg(unix)]
fn directory(path: &Path) -> Result<File, ()> {
    use rustix::fs::{Mode, OFlags, open};
    use std::os::unix::fs::MetadataExt;
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ())?;
    let file = File::from(fd);
    let meta = file.metadata().map_err(|_| ())?;
    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o7777 != 0o700 {
        return Err(());
    }
    Ok(file)
}
#[cfg(unix)]
pub fn load(path: &Path) -> Result<Zeroizing<String>, ()> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::os::unix::fs::MetadataExt;
    if !path.is_absolute() {
        return Err(());
    }
    let parent = directory(path.parent().ok_or(())?)?;
    let file = File::from(
        openat(
            &parent,
            path.file_name().ok_or(())?,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    let before = file.metadata().map_err(|_| ())?;
    if !before.is_file()
        || before.uid() != rustix::process::geteuid().as_raw()
        || before.mode() & 0o7777 != 0o600
        || before.nlink() != 1
        || !(64..=65).contains(&before.len())
    {
        return Err(());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    (&file).take(66).read_to_end(&mut bytes).map_err(|_| ())?;
    let after = file.metadata().map_err(|_| ())?;
    if before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.ctime() != after.ctime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime_nsec() != after.ctime_nsec()
        || bytes.len() != before.len() as usize
    {
        return Err(());
    }
    if bytes.len() == 65 && bytes.pop() != Some(b'\n') {
        return Err(());
    }
    if bytes.len() != 64
        || !bytes
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return Err(());
    }
    Ok(Zeroizing::new(
        String::from_utf8(bytes.to_vec()).map_err(|_| ())?,
    ))
}
#[cfg(unix)]
pub fn setup(path: &Path) -> Result<(), ()> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::os::unix::fs::DirBuilderExt;
    if !path.is_absolute() {
        return Err(());
    }
    let parent = path.parent().ok_or(())?;
    match std::fs::DirBuilder::new().mode(0o700).create(parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(()),
    }
    let dir = directory(parent)?;
    let mut file = File::from(
        openat(
            &dir,
            path.file_name().ok_or(())?,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| ())?,
    );
    let key = Zeroizing::new(format!("{}{}", nonce()?, nonce()?));
    file.write_all(key.as_bytes()).map_err(|_| ())?;
    file.sync_all().map_err(|_| ())?;
    dir.sync_all().map_err(|_| ())
}
#[cfg(not(unix))]
pub fn load(_: &Path) -> Result<Zeroizing<String>, ()> {
    Err(())
}
#[cfg(not(unix))]
pub fn setup(_: &Path) -> Result<(), ()> {
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(unix)]
    fn credential_setup_is_private_non_overwriting_and_link_safe() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("tara-native-{}", nonce().unwrap()));
        let path = dir.join("viewer");
        setup(&path).unwrap();
        assert_eq!(load(&path).unwrap().len(), 64);
        assert!(setup(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("link");
        symlink(&path, &link).unwrap();
        assert!(load(&link).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
