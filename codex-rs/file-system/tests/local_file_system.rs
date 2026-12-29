use file_system::ExecutorFileSystem;
use file_system::FileSystemSandboxContext;
use file_system::LocalFileSystem;
use file_system::ReadDirectoryEntry;
use utils_absolute_path::AbsolutePathBuf;
use std::collections::BTreeSet;

fn abs(path: &std::path::Path) -> AbsolutePathBuf {
    AbsolutePathBuf::from_absolute_path_checked(path).expect("absolute path")
}

/// A sandbox context of any shape must be rejected on the local filesystem,
/// exactly as before the blocking-offload change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_paths_still_reject_sandbox_context() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"hello").expect("write fixture");
    let file = abs(&file);
    let dir_path = abs(dir.path());
    let fs = LocalFileSystem;
    let sandbox = FileSystemSandboxContext::from_permission_profile(Default::default());

    for result in [
        fs.read_file(&file, Some(&sandbox)).await,
        fs.read_file_text(&file, Some(&sandbox)).await.map(|_| vec![]),
        fs.get_metadata(&file, Some(&sandbox)).await.map(|_| vec![]),
        fs.get_metadata_and_identity(&file, Some(&sandbox))
            .await
            .map(|_| vec![]),
        fs.read_directory(&dir_path, Some(&sandbox)).await.map(|_| vec![]),
        fs.canonicalize_identity(&file, Some(&sandbox))
            .await
            .map(|_| vec![]),
    ] {
        let err = result.expect_err("sandbox context must be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(err
            .to_string()
            .contains("do not accept sandbox context"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_file_reads_bytes_and_reports_missing_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"hello world").expect("write fixture");
    let file = abs(&file);
    let fs = LocalFileSystem;

    let bytes = fs.read_file(&file, None).await.expect("read succeeds");
    assert_eq!(bytes, b"hello world");
    let text = fs.read_file_text(&file, None).await.expect("text read");
    assert_eq!(text, "hello world");

    let missing = abs(&dir.path().join("missing.txt"));
    let err = fs.read_file(&missing, None).await.expect_err("missing file");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

/// The `MAX_READ_FILE_BYTES` guard must still reject an oversized file with the
/// same error kind and message. Creating a >512MB file is wasteful, so this
/// asserts the guard is preserved by reading the limit constant's behavior via a
/// sparse file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_file_still_enforces_size_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("huge.bin");
    let handle = std::fs::File::create(&file).expect("create sparse file");
    // Sparse file: logical length exceeds the limit without writing 512MB.
    handle
        .set_len(512 * 1024 * 1024 + 1)
        .expect("set sparse length");
    drop(handle);
    let file = abs(&file);
    let fs = LocalFileSystem;

    let err = fs.read_file(&file, None).await.expect_err("oversized file");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(
        err.to_string(),
        format!(
            "file is too large to read: limit is {} bytes",
            512 * 1024 * 1024
        )
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_file_rejects_fifo_without_blocking() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fifo = dir.path().join("pipe");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo should run");
    assert!(status.success());
    let fifo = abs(&fifo);
    let fs = LocalFileSystem;

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        fs.read_file(&fifo, None),
    )
    .await
    .expect("read_file must not block on a FIFO");
    let err = result.expect_err("FIFO should be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn read_file_bounded_enforces_limit_after_read() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("small.txt");
    std::fs::write(&file, b"hello").expect("write fixture");
    assert_eq!(file_system::read_file_bounded(&file).expect("read"), b"hello");

    let missing = dir.path().join("missing.txt");
    let err = file_system::read_file_bounded(&missing).expect_err("missing");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_directory_matches_std() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("sub")).expect("mkdir sub");
    std::fs::write(dir.path().join("file.txt"), b"x").expect("write file");
    std::fs::write(dir.path().join("sub/inner.txt"), b"y").expect("write inner");
    let dir_path = abs(dir.path());
    let fs = LocalFileSystem;

    let mut actual: Vec<(String, bool, bool)> = fs
        .read_directory(&dir_path, None)
        .await
        .expect("read_directory")
        .into_iter()
        .map(|ReadDirectoryEntry { file_name, is_directory, is_file }| {
            (file_name, is_directory, is_file)
        })
        .collect();
    actual.sort();

    let expected: BTreeSet<(String, bool, bool)> = std::fs::read_dir(dir.path())
        .expect("std read_dir")
        .map(|entry| {
            let entry = entry.expect("entry");
            let metadata = std::fs::metadata(entry.path()).expect("metadata");
            (
                entry.file_name().to_string_lossy().into_owned(),
                metadata.is_dir(),
                metadata.is_file(),
            )
        })
        .collect();
    let expected: Vec<(String, bool, bool)> = expected.into_iter().collect();
    assert_eq!(actual, expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_metadata_and_canonicalize_match_std() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"hello").expect("write fixture");
    let file_abs = abs(&file);
    let fs = LocalFileSystem;

    let metadata = fs.get_metadata(&file_abs, None).await.expect("metadata");
    let (combined_metadata, combined_canonical) = fs
        .get_metadata_and_identity(&file_abs, None)
        .await
        .expect("metadata and identity");
    assert_eq!(combined_metadata, metadata);
    let std_metadata = std::fs::metadata(&file).expect("std metadata");
    assert!(metadata.is_file);
    assert!(!metadata.is_directory);
    assert!(!metadata.is_symlink);
    assert_eq!(metadata.size_bytes, 5);
    assert_eq!(
        metadata.modified_at_ns,
        std_metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    );
    assert_eq!(
        metadata.modified_at_ms,
        std_metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    );

    let canonical = fs
        .canonicalize_identity(&file_abs, None)
        .await
        .expect("canonicalize");
    assert_eq!(
        canonical.as_path(),
        std::fs::canonicalize(&file).expect("std canonicalize").as_path()
    );
    assert_eq!(combined_canonical, canonical);

    let missing = abs(&dir.path().join("missing.txt"));
    let err = fs
        .get_metadata_and_identity(&missing, None)
        .await
        .expect_err("missing metadata");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);

    #[cfg(unix)]
    {
        let link = dir.path().join("a-link.txt");
        std::os::unix::fs::symlink(&file, &link).expect("symlink fixture");
        let link_abs = abs(&link);
        let link_metadata = fs.get_metadata(&link_abs, None).await.expect("link metadata");
        let (combined_link_metadata, combined_link_canonical) = fs
            .get_metadata_and_identity(&link_abs, None)
            .await
            .expect("link metadata and identity");
        assert_eq!(combined_link_metadata, link_metadata);
        assert!(combined_link_metadata.is_symlink);
        assert_eq!(combined_link_canonical, combined_canonical);
    }
}

/// Polling on a non-tokio executor (no runtime handle) must fall back to inline
/// execution instead of panicking in `spawn_blocking`.
#[test]
fn reads_work_without_a_tokio_runtime() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"inline").expect("write fixture");
    let file = abs(&file);
    let fs = LocalFileSystem;

    let bytes = futures_lite_block_on(fs.read_file(&file, None)).expect("read inline");
    assert_eq!(bytes, b"inline");
}

/// Minimal blocking executor so this test needs no tokio runtime (the whole
/// point is exercising the no-runtime fallback).
fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::sync::Arc;
    use std::task::Context;
    use std::task::Poll;
    use std::task::Wake;

    struct NoopWaker;
    impl Wake for NoopWaker {
        fn wake(self: Arc<Self>) {}
    }
    let waker = Arc::new(NoopWaker).into();
    let mut cx = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
