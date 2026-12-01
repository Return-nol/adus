use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use adus_plugins::install::{
    InstallError, InstallRequest, cleanup, install, installed_entrypoint, remove_installed,
};
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use tar::{EntryType, Header};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const VERSION: &str = "1.6.7";
const ENTRYPOINT: &str = "bin/tool";
const MARKER: &str = ".adus-installed";

/// Header dengan nama dan link ditulis mentah, supaya nama berbahaya (`../x`) bisa dibuat.
fn raw_header(name: &str, kind: EntryType, size: u64, mode: u32, link: Option<&str>) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(kind);
    header.set_size(size);
    header.set_mode(mode);
    header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    if let Some(link) = link {
        header.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
    }
    header.set_cksum();
    header
}

enum Entry<'a> {
    Dir(&'a str),
    File(&'a str, &'a [u8], u32),
    Symlink(&'a str, &'a str),
}

fn archive(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for entry in entries {
        match entry {
            Entry::Dir(name) => {
                let header = raw_header(name, EntryType::Directory, 0, 0o755, None);
                builder.append(&header, std::io::empty()).unwrap();
            }
            Entry::File(name, data, mode) => {
                let header = raw_header(name, EntryType::Regular, data.len() as u64, *mode, None);
                builder.append(&header, *data).unwrap();
            }
            Entry::Symlink(name, target) => {
                let header = raw_header(name, EntryType::Symlink, 0, 0o777, Some(target));
                builder.append(&header, std::io::empty()).unwrap();
            }
        }
    }
    let tar_bytes = builder.into_inner().unwrap();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    std::io::Write::write_all(&mut encoder, &tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn good_archive() -> Vec<u8> {
    archive(&[
        Entry::Dir("top/"),
        Entry::Dir("top/bin/"),
        Entry::File("top/bin/tool", b"#!/bin/sh\necho 1.6.7\n", 0o755),
        Entry::File("top/lib/data.txt", b"data", 0o644),
    ])
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn serve(body: Vec<u8>) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/asset.tar.gz"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(&server)
        .await;
    server
}

struct Setup {
    plugin_dir: tempfile::TempDir,
    client: reqwest::Client,
}

impl Setup {
    fn new() -> Self {
        Setup {
            plugin_dir: tempfile::tempdir().unwrap(),
            client: reqwest::Client::new(),
        }
    }

    fn request<'a>(
        &'a self,
        server: &MockServer,
        sha: &'a str,
        max_bytes: u64,
    ) -> InstallRequest<'a> {
        InstallRequest {
            http: &self.client,
            url: format!("{}/asset.tar.gz", server.uri()),
            sha256_hex: sha,
            plugin_dir: self.plugin_dir.path(),
            version: VERSION,
            entrypoint: ENTRYPOINT,
            max_bytes,
            timeout: Duration::from_secs(10),
        }
    }
}

/// Kegagalan tidak boleh meninggalkan `<version>/` maupun `.staging-*`.
fn assert_nothing_left(plugin_dir: &Path) {
    assert!(
        !plugin_dir.join(VERSION).exists(),
        "version dir must not exist"
    );
    let staging: Vec<_> = std::fs::read_dir(plugin_dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".staging-"))
        .collect();
    assert!(staging.is_empty(), "staging dir must be removed");
}

async fn smoke_ok(_entrypoint: std::path::PathBuf) -> Result<String, String> {
    Ok(VERSION.to_string())
}

#[tokio::test]
async fn installs_verified_archive() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();

    let entrypoint = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();

    assert_eq!(
        entrypoint,
        setup
            .plugin_dir
            .path()
            .join(VERSION)
            .join("top")
            .join(ENTRYPOINT)
    );
    assert!(entrypoint.is_file());
    assert!(setup.plugin_dir.path().join(VERSION).join(MARKER).is_file());
    assert_eq!(
        installed_entrypoint(setup.plugin_dir.path(), VERSION, ENTRYPOINT),
        Some(entrypoint)
    );
}

#[tokio::test]
async fn resolves_entrypoint_under_whatever_single_top_dir_the_archive_has() {
    let body = archive(&[
        Entry::Dir("bundle-x/"),
        Entry::File("bundle-x/bin/tool", b"#!/bin/sh\n", 0o755),
    ]);
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();

    let entrypoint = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();

    let expected = setup
        .plugin_dir
        .path()
        .join(VERSION)
        .join("bundle-x")
        .join(ENTRYPOINT);
    assert_eq!(entrypoint, expected);
    assert_eq!(
        installed_entrypoint(setup.plugin_dir.path(), VERSION, ENTRYPOINT),
        Some(expected)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn installs_with_exec_bit_from_archive() {
    use std::os::unix::fs::PermissionsExt;
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();

    let entrypoint = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();

    let mode = std::fs::metadata(entrypoint).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111);
}

#[tokio::test]
async fn smoke_receives_staged_entrypoint() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();
    let seen = Arc::new(std::sync::Mutex::new(None));
    let seen_in = Arc::clone(&seen);

    install(
        setup.request(&server, &sha, 1 << 20),
        move |entrypoint| async move {
            let exists = entrypoint.is_file();
            *seen_in.lock().unwrap() = Some((entrypoint, exists));
            Ok(VERSION.to_string())
        },
    )
    .await
    .unwrap();

    let (staged, existed) = seen.lock().unwrap().take().unwrap();
    assert!(existed, "entrypoint must exist while smoke runs");
    assert!(staged.starts_with(setup.plugin_dir.path()));
    assert!(!staged.starts_with(setup.plugin_dir.path().join(VERSION)));
}

#[tokio::test]
async fn rejects_hash_mismatch() {
    let server = serve(good_archive()).await;
    let setup = Setup::new();
    let called = Arc::new(AtomicBool::new(false));
    let called_in = Arc::clone(&called);

    let err = install(
        setup.request(&server, &"0".repeat(64), 1 << 20),
        move |_| async move {
            called_in.store(true, Ordering::SeqCst);
            Ok(VERSION.to_string())
        },
    )
    .await
    .unwrap_err();

    assert!(matches!(err, InstallError::HashMismatch), "{err:?}");
    assert!(!called.load(Ordering::SeqCst), "smoke must not run");
    assert_nothing_left(setup.plugin_dir.path());
}

#[tokio::test]
async fn rejects_oversized_download() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let limit = body.len() as u64 - 1;
    let server = serve(body).await;
    let setup = Setup::new();

    let err = install(setup.request(&server, &sha, limit), smoke_ok)
        .await
        .unwrap_err();

    assert!(matches!(err, InstallError::TooLarge), "{err:?}");
    assert_nothing_left(setup.plugin_dir.path());
}

/// Arsip jahat yang hash-nya cocok: pemeriksaan jalur harus tetap menolak.
async fn assert_unsafe(entries: &[Entry<'_>]) {
    let body = archive(entries);
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();
    let called = Arc::new(AtomicBool::new(false));
    let called_in = Arc::clone(&called);

    let err = install(setup.request(&server, &sha, 1 << 20), move |_| async move {
        called_in.store(true, Ordering::SeqCst);
        Ok(VERSION.to_string())
    })
    .await
    .unwrap_err();

    assert!(matches!(err, InstallError::UnsafeArchive(_)), "{err:?}");
    assert!(!called.load(Ordering::SeqCst), "smoke must not run");
    assert_nothing_left(setup.plugin_dir.path());
    // `top/../../evil` dari dalam staging mendarat di sini bila penjaga jalur lolos.
    assert!(
        !setup.plugin_dir.path().join("evil").exists(),
        "nothing may be written outside staging"
    );
}

// Entri berbahaya di bawah direktori puncak yang sah, agar hanya penjaga jalur yang bisa menolaknya
// (bukan pemeriksaan satu-direktori-puncak).
#[tokio::test]
async fn rejects_traversal_entry() {
    assert_unsafe(&[
        Entry::Dir("top/"),
        Entry::File("top/bin/tool", b"x", 0o755),
        Entry::File("top/../../evil", b"x", 0o644),
    ])
    .await;
}

#[tokio::test]
async fn rejects_absolute_entry() {
    assert_unsafe(&[
        Entry::Dir("top/"),
        Entry::File("top/bin/tool", b"x", 0o755),
        Entry::File("/top/evil", b"x", 0o644),
    ])
    .await;
}

#[tokio::test]
async fn rejects_escaping_symlink() {
    assert_unsafe(&[
        Entry::Dir("top/"),
        Entry::File("top/bin/tool", b"x", 0o755),
        Entry::Symlink("top/link", "../../x"),
    ])
    .await;
}

#[tokio::test]
async fn rejects_absolute_symlink() {
    assert_unsafe(&[
        Entry::Dir("top/"),
        Entry::Symlink("top/passwd", "/etc/passwd"),
    ])
    .await;
}

#[tokio::test]
async fn rejects_archive_with_two_top_level_dirs() {
    assert_unsafe(&[
        Entry::File("top/bin/tool", b"x", 0o755),
        Entry::File("other/file", b"x", 0o644),
    ])
    .await;
}

#[tokio::test]
async fn rejects_archive_without_entrypoint() {
    assert_unsafe(&[Entry::File("top/lib/data.txt", b"x", 0o644)]).await;
}

#[tokio::test]
async fn rejects_smoke_failure() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();

    let err = install(setup.request(&server, &sha, 1 << 20), |_| async {
        Err("exit status 1".to_string())
    })
    .await
    .unwrap_err();

    assert!(matches!(err, InstallError::Smoke(_)), "{err:?}");
    assert_nothing_left(setup.plugin_dir.path());
}

#[tokio::test]
async fn rejects_version_mismatch() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();

    let err = install(setup.request(&server, &sha, 1 << 20), |_| async {
        Ok("1.6.6".to_string())
    })
    .await
    .unwrap_err();

    match err {
        InstallError::VersionMismatch { expected, found } => {
            assert_eq!((expected.as_str(), found.as_str()), ("1.6.7", "1.6.6"));
        }
        other => panic!("{other:?}"),
    }
    assert_nothing_left(setup.plugin_dir.path());
}

#[tokio::test]
async fn http_error_is_reported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let setup = Setup::new();

    let err = install(setup.request(&server, &"0".repeat(64), 1 << 20), smoke_ok)
        .await
        .unwrap_err();

    assert!(matches!(err, InstallError::Http(_)), "{err:?}");
    assert_nothing_left(setup.plugin_dir.path());
}

#[tokio::test]
async fn slow_download_times_out() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;
    let setup = Setup::new();
    let sha = "0".repeat(64);
    let mut req = setup.request(&server, &sha, 1 << 20);
    req.timeout = Duration::from_millis(100);

    let err = install(req, smoke_ok).await.unwrap_err();

    assert!(matches!(err, InstallError::Http(_)), "{err:?}");
    assert_nothing_left(setup.plugin_dir.path());
}

#[tokio::test]
async fn replaces_version_dir_without_marker() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();
    let broken = setup.plugin_dir.path().join(VERSION);
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("stale"), b"half-written").unwrap();

    install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();

    assert!(!broken.join("stale").exists());
    assert!(broken.join(MARKER).is_file());
}

#[tokio::test]
async fn keeps_existing_marked_install() {
    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;
    let setup = Setup::new();
    let existing = setup.plugin_dir.path().join(VERSION);
    std::fs::create_dir_all(existing.join("top/bin")).unwrap();
    std::fs::write(existing.join("top").join(ENTRYPOINT), b"existing").unwrap();
    std::fs::write(existing.join(MARKER), b"").unwrap();

    let entrypoint = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();

    assert_eq!(std::fs::read(&entrypoint).unwrap(), b"existing");
    let staging_left = std::fs::read_dir(setup.plugin_dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with(".staging-"));
    assert!(!staging_left);
}

#[test]
fn installed_entrypoint_requires_marker() {
    let dir = tempfile::tempdir().unwrap();
    let version_dir = dir.path().join(VERSION);
    std::fs::create_dir_all(version_dir.join("top/bin")).unwrap();
    std::fs::write(version_dir.join("top").join(ENTRYPOINT), b"x").unwrap();

    assert_eq!(installed_entrypoint(dir.path(), VERSION, ENTRYPOINT), None);
}

#[test]
fn installed_entrypoint_requires_exactly_one_top_dir() {
    let dir = tempfile::tempdir().unwrap();
    let version_dir = dir.path().join(VERSION);
    std::fs::create_dir_all(version_dir.join("top")).unwrap();
    std::fs::create_dir_all(version_dir.join("other")).unwrap();
    std::fs::write(version_dir.join(MARKER), b"").unwrap();

    assert_eq!(installed_entrypoint(dir.path(), VERSION, ENTRYPOINT), None);
}

#[test]
fn cleanup_keeps_only_current_version() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["1.6.6", "1.6.7", "1.6.7-broken", ".staging-x"] {
        std::fs::create_dir_all(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name).join("f"), b"x").unwrap();
    }
    std::fs::write(dir.path().join("1.6.6").join(MARKER), b"").unwrap();
    std::fs::write(dir.path().join("1.6.7").join(MARKER), b"").unwrap();

    cleanup(dir.path(), "1.6.7").unwrap();

    let mut left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["1.6.7"]);
}

#[test]
fn cleanup_removes_unmarked_current_version() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("1.6.7")).unwrap();

    cleanup(dir.path(), "1.6.7").unwrap();

    assert!(!dir.path().join("1.6.7").exists());
}

#[test]
fn cleanup_tolerates_missing_plugin_dir() {
    let dir = tempfile::tempdir().unwrap();
    assert!(cleanup(&dir.path().join("absent"), "1.6.7").is_ok());
}

#[tokio::test]
async fn a_marked_broken_install_is_replaced_only_after_it_is_removed() {
    let setup = Setup::new();
    let broken = setup.plugin_dir.path().join(VERSION).join("top/bin");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("tool"), b"broken").unwrap();
    std::fs::write(setup.plugin_dir.path().join(VERSION).join(MARKER), b"").unwrap();

    let body = good_archive();
    let sha = sha256_hex(&body);
    let server = serve(body).await;

    // `finalize` keeps a marked `<version>/`, so the fresh download is discarded.
    let kept = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), b"broken");

    remove_installed(setup.plugin_dir.path(), VERSION).unwrap();
    remove_installed(setup.plugin_dir.path(), VERSION).expect("absent is fine");
    let fresh = install(setup.request(&server, &sha, 1 << 20), smoke_ok)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(&fresh).unwrap(),
        b"#!/bin/sh
echo 1.6.7
"
    );
}
