//! A short-lived capability for a verified configuration source. All mutation
//! stays relative to the directory inode opened by a nofollow walk. This is not
//! a promise that a pathname cannot change after the final identity check.

#[cfg(unix)]
mod platform {
    use std::ffi::CString;
    use std::fs::{File, Metadata};
    use std::io::{self, Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Component, Path};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    #[derive(Debug, PartialEq, Eq)]
    struct Identity {
        device: u64,
        inode: u64,
        length: u64,
        modified: (i64, i64),
        changed: (i64, i64),
    }

    impl Identity {
        fn file(metadata: &Metadata) -> Self {
            Self {
                device: metadata.dev(), inode: metadata.ino(), length: metadata.len(),
                modified: (metadata.mtime(), metadata.mtime_nsec()),
                changed: (metadata.ctime(), metadata.ctime_nsec()),
            }
        }

        fn same_inode(&self, metadata: &Metadata) -> bool {
            self.device == metadata.dev() && self.inode == metadata.ino()
        }
    }

    fn changed() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, "configuration source identity or contents changed")
    }

    fn name(value: &std::ffi::OsStr) -> io::Result<CString> {
        CString::new(value.as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid config path"))
    }

    fn open_at(parent: i32, name: &CString, flags: i32) -> io::Result<File> {
        // SAFETY: name is NUL terminated; parent is a live directory descriptor
        // (or AT_FDCWD for opening /); a successful fd is owned exactly once.
        let fd = unsafe { libc::openat(parent, name.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW, 0o600) };
        if fd < 0 { Err(io::Error::last_os_error()) }
        else { Ok(unsafe { File::from_raw_fd(fd) }) }
    }

    pub struct RestrictedConfigTarget {
        parent: File,
        links: Vec<(File, CString, Identity)>,
        name: CString,
        original: Option<Metadata>,
        contents: String,
        lock: Option<File>,
    }

    impl RestrictedConfigTarget {
        pub fn open(path: &Path) -> io::Result<Self> {
            if !path.is_absolute() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "config path must be absolute"));
            }
            let filename = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "config path has no filename"))?;
            let mut parent = open_at(libc::AT_FDCWD, &CString::new("/").unwrap(), libc::O_RDONLY | libc::O_DIRECTORY)?;
            let mut links = Vec::new();
            for component in path.parent().unwrap().components() {
                match component {
                    Component::RootDir => {}
                    Component::Normal(component) => {
                        let component = name(component)?;
                        let next = open_at(parent.as_raw_fd(), &component, libc::O_RDONLY | libc::O_DIRECTORY)?;
                        links.push((parent, component, Identity::file(&next.metadata()?)));
                        parent = next;
                    }
                    _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "config path must be normalized")),
                }
            }
            let filename = name(filename)?;
            let (original, contents) = Self::read_at(&parent, &filename)?;
            Ok(Self { parent, links, name: filename, original, contents, lock: None })
        }

        fn read_at(parent: &File, filename: &CString) -> io::Result<(Option<Metadata>, String)> {
            let mut file = match open_at(parent.as_raw_fd(), filename, libc::O_RDONLY | libc::O_NONBLOCK) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, String::new())),
                Err(error) => return Err(error),
            };
            let before = file.metadata()?;
            if !before.is_file() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "config target is not a regular file"));
            }
            let mut contents = String::new();
            file.read_to_string(&mut contents)?;
            if Identity::file(&before) != Identity::file(&file.metadata()?) {
                return Err(changed());
            }
            Ok((Some(before), contents))
        }

        pub fn contents(&self) -> &str { &self.contents }
        pub fn exists(&self) -> bool { self.original.is_some() }
        pub fn identity(&self) -> io::Result<String> {
            let parent = self.parent.metadata()?;
            Ok(match &self.original {
                Some(file) => format!("{}:{}:{}:{}", parent.dev(), parent.ino(), file.dev(), file.ino()),
                None => format!("{}:{}:absent", parent.dev(), parent.ino()),
            })
        }

        pub fn try_lock(&mut self) -> io::Result<()> {
            // The lock is owned by this target for its lifetime. Re-locking
            // would open a second descriptor and drop the first, releasing
            // the flock while the target is still in use.
            if self.lock.is_some() {
                return Ok(());
            }
            let mut bytes = self.name.as_bytes().to_vec();
            bytes.extend_from_slice(b".lock");
            let lock_name = CString::new(bytes).unwrap();
            let file = match open_at(self.parent.as_raw_fd(), &lock_name, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    open_at(self.parent.as_raw_fd(), &lock_name, libc::O_RDWR)?
                }
                Err(error) => return Err(error),
            };
            if !file.metadata()?.is_file() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "config lock is not a regular file"));
            }
            file.try_lock().map_err(io::Error::from)?;
            self.lock = Some(file);
            self.revalidate()
        }

        pub fn revalidate(&self) -> io::Result<()> {
            for (parent, component, expected) in &self.links {
                let current = open_at(parent.as_raw_fd(), component, libc::O_RDONLY | libc::O_DIRECTORY)?;
                if !expected.same_inode(&current.metadata()?) { return Err(changed()); }
            }
            let (current, contents) = Self::read_at(&self.parent, &self.name)?;
            match (&self.original, current) {
                (None, None) => {}
                (Some(original), Some(current)) if Identity::file(original) == Identity::file(&current) => {}
                _ => return Err(changed()),
            }
            if contents != self.contents { return Err(changed()); }
            Ok(())
        }

        pub fn replace(self, contents: &str) -> io::Result<()> {
            self.replace_inner(contents, |_, _| {})
        }

        #[cfg(test)]
        pub fn replace_with_hook(
            self,
            contents: &str,
            hook: impl FnOnce(&File, &CString),
        ) -> io::Result<()> {
            self.replace_inner(contents, hook)
        }

        fn replace_inner(
            self,
            contents: &str,
            before_publish: impl FnOnce(&File, &CString),
        ) -> io::Result<()> {
            if self.lock.is_none() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "config target is not locked"));
            }
            self.revalidate()?;
            let mut created = None;
            for _ in 0..1024 {
                let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
                let filename = CString::new(format!(".config-write-{}-{id}.tmp", std::process::id())).unwrap();
                match open_at(self.parent.as_raw_fd(), &filename, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL) {
                    Ok(file) => {
                        created = Some((filename, file));
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error),
                }
            }
            let (temporary_name, mut temporary_file) = created.ok_or_else(|| {
                io::Error::new(io::ErrorKind::AlreadyExists, "could not create a config temporary file")
            })?;
            struct Temporary<'a>(&'a File, CString, Identity);
            impl Drop for Temporary<'_> {
                fn drop(&mut self) {
                    let owned_entry = open_at(
                        self.0.as_raw_fd(), &self.1, libc::O_RDONLY | libc::O_NONBLOCK,
                    ).and_then(|file| file.metadata())
                        .is_ok_and(|metadata| metadata.is_file() && self.2.same_inode(&metadata));
                    if !owned_entry { return; }
                    // SAFETY: the live directory fd and NUL-terminated basename
                    // identify the entry whose inode was just checked above.
                    // A noncooperating same-user writer can still race this
                    // final check and unlink; no stronger exclusion is claimed.
                    unsafe { libc::unlinkat(self.0.as_raw_fd(), self.1.as_ptr(), 0); }
                }
            }
            let temporary = Temporary(&self.parent, temporary_name, Identity::file(&temporary_file.metadata()?));
            if let Some(original) = &self.original {
                temporary_file.set_permissions(original.permissions())?;
            }
            temporary_file.write_all(contents.as_bytes())?;
            temporary_file.sync_all()?;
            before_publish(&self.parent, &temporary.1);
            self.revalidate()?;
            let (staged, staged_contents) = Self::read_at(&self.parent, &temporary.1)?;
            let staged = staged.ok_or_else(changed)?;
            if Identity::file(&staged) != Identity::file(&temporary_file.metadata()?)
                || staged_contents != contents
            {
                return Err(changed());
            }
            // SAFETY: both names are single basenames relative to the same live
            // authorized directory fd. Neither operation follows the final entry.
            // linkat is an exclusive create: an intervening create cannot be lost.
            // As with the final target check, a noncooperating writer that can
            // mutate this directory may race the staging check and publication.
            let result = unsafe {
                if self.original.is_none() {
                    libc::linkat(self.parent.as_raw_fd(), temporary.1.as_ptr(), self.parent.as_raw_fd(), self.name.as_ptr(), 0)
                } else {
                    libc::renameat(self.parent.as_raw_fd(), temporary.1.as_ptr(), self.parent.as_raw_fd(), self.name.as_ptr())
                }
            };
            if result < 0 { return Err(io::Error::last_os_error()); }
            Ok(())
        }
    }
}

#[cfg(unix)]
pub use platform::RestrictedConfigTarget;

#[cfg(not(unix))]
pub struct RestrictedConfigTarget;

#[cfg(not(unix))]
impl RestrictedConfigTarget {
    pub fn open(_: &std::path::Path) -> std::io::Result<Self> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "protected config writes are unavailable on this platform"))
    }
    pub fn contents(&self) -> &str { "" }
    pub fn exists(&self) -> bool { false }
    pub fn identity(&self) -> std::io::Result<String> { Self::open(std::path::Path::new("")).map(|_| String::new()) }
    pub fn try_lock(&mut self) -> std::io::Result<()> { Self::open(std::path::Path::new("")).map(|_| ()) }
    pub fn revalidate(&self) -> std::io::Result<()> { Self::open(std::path::Path::new("")).map(|_| ()) }
    pub fn replace(self, _: &str) -> std::io::Result<()> { Self::open(std::path::Path::new("")).map(|_| ()) }
}

#[cfg(all(test, unix))]
mod tests {
    use super::RestrictedConfigTarget;
    use std::fs;
    use std::io;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        (temp, root)
    }

    fn temporary_entries(parent: &Path) -> usize {
        fs::read_dir(parent).unwrap().filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".config-write-")).count()
    }

    #[test]
    fn absent_create_and_existing_replace_preserve_permissions_and_clean_temps() {
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        assert!(!target.exists());
        target.try_lock().unwrap();
        target.replace("model = 'first'\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "model = 'first'\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        target.replace("model = 'second'\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "model = 'second'\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(temporary_entries(&root), 0);
    }

    #[test]
    fn changed_file_or_absent_create_is_rejected_without_overwrite() {
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let mut absent = RestrictedConfigTarget::open(&path).unwrap();
        absent.try_lock().unwrap();
        fs::write(&path, "external").unwrap();
        assert!(absent.replace("lost update").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        fs::write(&path, "external changed").unwrap();
        assert!(target.replace("lost update").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external changed");
        assert_eq!(temporary_entries(&root), 0);
    }

    #[test]
    fn final_parent_and_lock_symlinks_are_never_followed() {
        let (_temp, root) = fixture();
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret"), "unchanged").unwrap();
        let path = root.join("config.toml");
        symlink(outside.join("secret"), &path).unwrap();
        assert!(RestrictedConfigTarget::open(&path).is_err());
        symlink(&outside, root.join("linked")).unwrap();
        assert!(RestrictedConfigTarget::open(&root.join("linked").join("config.toml")).is_err());
        fs::remove_file(&path).unwrap();
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        symlink(outside.join("secret"), root.join("config.toml.lock")).unwrap();
        assert!(target.try_lock().is_err());
        assert_eq!(fs::read_to_string(outside.join("secret")).unwrap(), "unchanged");
        assert!(!path.exists());
    }

    #[test]
    fn directory_move_rejects_before_commit_and_never_writes_replacement_directory() {
        let (_temp, root) = fixture();
        let parent = root.join("source");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("config.toml");
        fs::write(&path, "original").unwrap();
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        let moved = root.join("moved");
        fs::rename(&parent, &moved).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&path, "replacement").unwrap();
        assert!(target.replace("must not write").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "replacement");
        assert_eq!(fs::read_to_string(moved.join("config.toml")).unwrap(), "original");
        assert_eq!(temporary_entries(&moved), 0);
    }

    #[test]
    fn repeated_try_lock_keeps_the_original_lock() -> io::Result<()> {
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let mut target = RestrictedConfigTarget::open(&path)?;
        target.try_lock()?;
        target.try_lock()?;
        let mut competing = RestrictedConfigTarget::open(&path)?;
        assert_eq!(
            competing.try_lock().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "a repeated try_lock on the same target must not release the held lock"
        );
        drop(target);
        competing.try_lock()?;
        Ok(())
    }

    #[test]
    fn no_lock_and_competing_capability_cannot_commit() {
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let unlocked = RestrictedConfigTarget::open(&path).unwrap();
        assert!(unlocked.replace("not authorized").is_err());
        let mut first = RestrictedConfigTarget::open(&path).unwrap();
        first.try_lock().unwrap();
        let mut second = RestrictedConfigTarget::open(&path).unwrap();
        assert_eq!(second.try_lock().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        drop(first);
        second.try_lock().unwrap();
        second.replace("authorized").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "authorized");
    }

    #[test]
    fn concurrent_directory_replacement_stays_bound_to_original_inode() {
        let (_temp, root) = fixture();
        let source = root.join("source");
        let parked = root.join("parked");
        let moved = root.join("moved");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&parked).unwrap();
        fs::write(source.join("config.toml"), "original").unwrap();
        fs::write(parked.join("config.toml"), "replacement must stay unchanged").unwrap();
        let mut target = RestrictedConfigTarget::open(&source.join("config.toml")).unwrap();
        target.try_lock().unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let start = barrier.clone();
        let replacement = std::thread::spawn(move || {
            start.wait();
            for _ in 0..200 {
                fs::rename(&source, &moved).unwrap();
                fs::rename(&parked, &source).unwrap();
                std::thread::yield_now();
                fs::rename(&source, &parked).unwrap();
                fs::rename(&moved, &source).unwrap();
            }
        });
        barrier.wait();
        // Either rejection or a commit to the original authorized inode is
        // valid. A substituted pathname must never receive the write.
        let _ = target.replace("authorized original write");
        replacement.join().unwrap();
        assert_eq!(fs::read_to_string(root.join("parked").join("config.toml")).unwrap(), "replacement must stay unchanged");
        assert_eq!(temporary_entries(&root.join("source")), 0);
        assert_eq!(temporary_entries(&root.join("parked")), 0);
    }

    #[test]
    fn concurrent_absent_create_never_overwrites_external_creation() {
        use std::io::Write;
        for _ in 0..40 {
            let (_temp, root) = fixture();
            let path = root.join("config.toml");
            let mut target = RestrictedConfigTarget::open(&path).unwrap();
            target.try_lock().unwrap();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
            let start = barrier.clone();
            let external_path = path.clone();
            let external = std::thread::spawn(move || {
                start.wait();
                match fs::OpenOptions::new().write(true).create_new(true).open(external_path) {
                    Ok(mut file) => { file.write_all(b"external").unwrap(); true }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
                    Err(error) => panic!("external create failed: {error}"),
                }
            });
            barrier.wait();
            let result = target.replace("config write");
            if external.join().unwrap() {
                assert!(result.is_err());
                assert_eq!(fs::read_to_string(&path).unwrap(), "external");
            } else {
                result.unwrap();
                assert_eq!(fs::read_to_string(&path).unwrap(), "config write");
            }
            assert_eq!(temporary_entries(&root), 0);
        }
    }

    #[test]
    fn replaced_staging_entry_is_not_published_or_removed_by_cleanup() {
        use std::os::unix::ffi::OsStrExt;
        for replace_with_symlink in [false, true] {
            let (_temp, root) = fixture();
            let path = root.join("config.toml");
            fs::write(&path, "original").unwrap();
            let outside = root.join("outside");
            fs::write(&outside, "outside must stay unchanged").unwrap();
            let mut target = RestrictedConfigTarget::open(&path).unwrap();
            target.try_lock().unwrap();
            let mut injected = None;
            let result = target.replace_with_hook("serialized", |_, basename| {
                let entry = root.join(std::ffi::OsStr::from_bytes(basename.as_bytes()));
                fs::rename(&entry, root.join("stolen-temporary")).unwrap();
                if replace_with_symlink {
                    symlink(&outside, &entry).unwrap();
                } else {
                    fs::write(&entry, "replacement entry must remain").unwrap();
                }
                injected = Some(entry);
            });
            assert!(result.is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "original");
            assert_eq!(fs::read_to_string(&outside).unwrap(), "outside must stay unchanged");
            let injected = injected.unwrap();
            if replace_with_symlink {
                assert!(fs::symlink_metadata(injected).unwrap().file_type().is_symlink());
            } else {
                assert_eq!(fs::read_to_string(injected).unwrap(), "replacement entry must remain");
            }
            assert_eq!(fs::read_to_string(root.join("stolen-temporary")).unwrap(), "serialized");
        }
    }

    #[test]
    fn permission_failure_does_not_create_config_or_leave_temporary_entry() {
        // root bypasses directory permission checks, so this oracle only applies
        // to the ordinary unprivileged process used for desktop config writes.
        if unsafe { libc::geteuid() } == 0 { return; }
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        let permissions = fs::metadata(&root).unwrap().permissions();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o500)).unwrap();
        let result = target.replace("must fail");
        fs::set_permissions(&root, permissions).unwrap();
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        assert!(!path.exists());
        assert_eq!(temporary_entries(&root), 0);
    }

    #[tokio::test]
    async fn restricted_mode_reuses_document_edits_and_preserves_noop_absence() {
        let (_temp, root) = fixture();
        let path = root.join("config.toml");
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        crate::ConfigEditsBuilder::for_config_path(&path)
            .with_edits([crate::ConfigEdit::ClearPath { segments: vec!["model".into()] }])
            .apply_restricted(target).await.unwrap();
        assert!(!path.exists());
        fs::write(&path, "# retained\nmodel = 'old'\n").unwrap();
        let mut target = RestrictedConfigTarget::open(&path).unwrap();
        target.try_lock().unwrap();
        crate::ConfigEditsBuilder::for_config_path(&path)
            .with_edits([crate::ConfigEdit::SetPath {
                segments: vec!["model".into()],
                value: toml_edit::value("new"),
            }])
            .apply_restricted(target).await.unwrap();
        let contents = fs::read_to_string(path).unwrap();
        assert!(contents.contains("# retained"));
        assert!(contents.contains("\"new\""));
        assert_eq!(temporary_entries(&root), 0);
    }
}
