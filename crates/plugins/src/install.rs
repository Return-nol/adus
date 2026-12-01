//! Installer terverifikasi: unduh, cocokkan SHA-256, ekstrak ke staging, smoke test,
//! lalu `rename` atomik ke `<plugin_dir>/<version>/` (spec §5.3).

use std::future::Future;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// Penanda terakhir yang ditulis; tanpa ini `<version>/` dianggap setengah jadi.
const MARKER: &str = ".adus-installed";
const STAGING_PREFIX: &str = ".staging-";
const DOWNLOAD_FILE: &str = ".download";
/// Batas teks versi dari smoke test yang ikut ke pesan error.
const MAX_REPORTED_VERSION_CHARS: usize = 64;

pub struct InstallRequest<'a> {
    pub http: &'a reqwest::Client,
    pub url: String,
    pub sha256_hex: &'a str,
    pub plugin_dir: &'a Path,
    pub version: &'a str,
    /// Path launcher relatif terhadap `<plugin_dir>/<version>/`.
    pub entrypoint: &'a str,
    pub max_bytes: u64,
    /// Batas waktu seluruh unduhan.
    pub timeout: Duration,
}

/// Pesan error aman untuk operator: tanpa URL dan tanpa isi environment.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("download failed: {0}")]
    Http(String),
    #[error("download exceeds the size limit")]
    TooLarge,
    #[error("download does not match the pinned SHA-256")]
    HashMismatch,
    #[error("unsafe archive: {0}")]
    UnsafeArchive(String),
    #[error("smoke test failed: {0}")]
    Smoke(String),
    #[error("version mismatch: expected {expected}, found {found}")]
    VersionMismatch { expected: String, found: String },
    #[error("filesystem error: {0}")]
    Io(String),
}

fn io_err(err: std::io::Error) -> InstallError {
    InstallError::Io(format!("{:?}", err.kind()))
}

fn http_err(err: reqwest::Error) -> InstallError {
    InstallError::Http(err.without_url().to_string())
}

fn unsafe_archive(reason: &str) -> InstallError {
    InstallError::UnsafeArchive(reason.to_string())
}

async fn blocking<T, F>(work: F) -> Result<T, InstallError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, InstallError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| InstallError::Io("worker task failed".to_string()))?
}

/// Unduh, verifikasi, ekstrak, smoke test, lalu pasang. Mengembalikan
/// `<plugin_dir>/<version>/<direktori puncak arsip>/<entrypoint>`. Saat gagal, staging dihapus dan `<version>/` tidak disentuh.
pub async fn install<F, Fut>(req: InstallRequest<'_>, smoke: F) -> Result<PathBuf, InstallError>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    if !is_plain_relative(req.entrypoint) {
        return Err(unsafe_archive("invalid entrypoint"));
    }
    let staging = req
        .plugin_dir
        .join(format!("{STAGING_PREFIX}{}", uuid::Uuid::new_v4()));
    let create = staging.clone();
    blocking(move || std::fs::create_dir_all(create).map_err(io_err)).await?;

    let result = run(&req, &staging, smoke).await;
    if result.is_err() {
        // Pembersihan terbaik-usaha; sisa staging juga dibuang `cleanup` saat startup.
        let leftover = staging.clone();
        let _ = blocking(move || {
            let _ = std::fs::remove_dir_all(leftover);
            Ok(())
        })
        .await;
    }
    result
}

async fn run<F, Fut>(
    req: &InstallRequest<'_>,
    staging: &Path,
    smoke: F,
) -> Result<PathBuf, InstallError>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let download_path = staging.join(DOWNLOAD_FILE);
    let digest = tokio::time::timeout(req.timeout, download(req, &download_path))
        .await
        .map_err(|_| InstallError::Http("download timed out".to_string()))??;
    if !digest.eq_ignore_ascii_case(req.sha256_hex) {
        return Err(InstallError::HashMismatch);
    }

    let extract_to = staging.to_path_buf();
    let entrypoint = req.entrypoint.to_string();
    let top = blocking(move || extract(&download_path, &extract_to, &entrypoint)).await?;

    let staged_entrypoint = staging.join(&top).join(req.entrypoint);
    let found = smoke(staged_entrypoint)
        .await
        .map_err(InstallError::Smoke)?;
    let found = found.trim();
    if found != req.version {
        return Err(InstallError::VersionMismatch {
            expected: req.version.to_string(),
            found: found.chars().take(MAX_REPORTED_VERSION_CHARS).collect(),
        });
    }

    let staging = staging.to_path_buf();
    let plugin_dir = req.plugin_dir.to_path_buf();
    let version = req.version.to_string();
    let entrypoint = req.entrypoint.to_string();
    blocking(move || finalize(&staging, &plugin_dir, &version, &top, &entrypoint)).await
}

/// Mengunduh ke `dest` sambil menghitung SHA-256; mengembalikan digest hex.
async fn download(req: &InstallRequest<'_>, dest: &Path) -> Result<String, InstallError> {
    let mut response = req.http.get(&req.url).send().await.map_err(http_err)?;
    let status = response.status();
    if !status.is_success() {
        return Err(InstallError::Http(format!(
            "unexpected status {}",
            status.as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|len| len > req.max_bytes)
    {
        return Err(InstallError::TooLarge);
    }

    let mut file = tokio::fs::File::create(dest).await.map_err(io_err)?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    while let Some(chunk) = response.chunk().await.map_err(http_err)? {
        total += chunk.len() as u64;
        if total > req.max_bytes {
            return Err(InstallError::TooLarge);
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(io_err)?;
    }
    file.flush().await.map_err(io_err)?;
    Ok(hex::encode(hasher.finalize()))
}

/// Path relatif tanpa akar, prefix, `..`, atau `.`.
fn is_plain_relative(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Ekstrak `archive` ke `dest`. Hanya direktori dan file biasa yang dibuat; entri link,
/// path absolut, `..`, atau lebih dari satu direktori puncak ditolak. `entrypoint` relatif terhadap
/// direktori puncak itu; mengembalikan namanya.
fn extract(
    archive: &Path,
    dest: &Path,
    entrypoint: &str,
) -> Result<std::ffi::OsString, InstallError> {
    let file = std::fs::File::open(archive).map_err(io_err)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut top: Option<std::ffi::OsString> = None;

    for entry in tar.entries().map_err(io_err)? {
        let mut entry = entry.map_err(io_err)?;
        let kind = entry.header().entry_type();
        if kind.is_pax_global_extensions() {
            continue;
        }
        let is_dir = kind.is_dir();
        if !is_dir && !kind.is_file() {
            return Err(unsafe_archive("unsupported entry type"));
        }

        let relative = entry_path(&entry)?;
        let Some(first) = relative.components().next() else {
            continue; // entri "./" atau kosong
        };
        let first = first.as_os_str().to_os_string();
        if relative.components().count() == 1 && !is_dir {
            return Err(unsafe_archive("file outside a top-level directory"));
        }
        match &top {
            None => top = Some(first),
            Some(existing) if *existing == first => {}
            Some(_) => return Err(unsafe_archive("more than one top-level directory")),
        }

        let target = dest.join(&relative);
        if is_dir {
            std::fs::create_dir_all(&target).map_err(io_err)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
        let mode = entry.header().mode().unwrap_or(0o644);
        entry.unpack(&target).map_err(io_err)?;
        apply_mode(&target, mode)?;
    }

    let Some(top) = top else {
        return Err(unsafe_archive("empty archive"));
    };
    let entrypoint_ok = std::fs::symlink_metadata(dest.join(&top).join(entrypoint))
        .map(|m| m.is_file())
        .unwrap_or(false);
    if !entrypoint_ok {
        return Err(unsafe_archive("entrypoint missing"));
    }
    std::fs::remove_file(archive).map_err(io_err)?;
    Ok(top)
}

/// Path entri yang sudah divalidasi: hanya komponen biasa (`.` dilewati).
fn entry_path<R: Read>(entry: &tar::Entry<'_, R>) -> Result<PathBuf, InstallError> {
    let raw = entry.path().map_err(io_err)?;
    let mut clean = PathBuf::new();
    for component in raw.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(unsafe_archive("entry path escapes the install directory"));
            }
        }
    }
    Ok(clean)
}

/// Terapkan mode arsip pada file (tanpa bit setuid/sticky, tanpa tulis grup/lainnya).
#[cfg(unix)]
fn apply_mode(path: &Path, mode: u32) -> Result<(), InstallError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = (mode & 0o755) | 0o600;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(io_err)
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: u32) -> Result<(), InstallError> {
    Ok(())
}

/// Tulis marker lalu pindahkan staging ke `<version>/`.
fn finalize(
    staging: &Path,
    plugin_dir: &Path,
    version: &str,
    top: &std::ffi::OsStr,
    entrypoint: &str,
) -> Result<PathBuf, InstallError> {
    std::fs::File::create(staging.join(MARKER)).map_err(io_err)?;

    let target = plugin_dir.join(version);
    if let Some(existing) = installed_entrypoint(plugin_dir, version, entrypoint) {
        // Sudah terpasang lengkap (mis. instalasi paralel): pakai yang ada.
        std::fs::remove_dir_all(staging).map_err(io_err)?;
        return Ok(existing);
    }
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(io_err)?;
    }
    if let Err(err) = std::fs::rename(staging, &target) {
        return match installed_entrypoint(plugin_dir, version, entrypoint) {
            Some(existing) => Ok(existing),
            None => Err(io_err(err)),
        };
    }
    Ok(target.join(top).join(entrypoint))
}

/// `Some` hanya bila `<version>/` membawa marker selesai dan tepat satu direktori puncak.
pub fn installed_entrypoint(plugin_dir: &Path, version: &str, entrypoint: &str) -> Option<PathBuf> {
    let root = plugin_dir.join(version);
    if !root.join(MARKER).is_file() {
        return None;
    }
    let mut dirs = std::fs::read_dir(&root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let top = dirs.next()?;
    if dirs.next().is_some() {
        return None;
    }
    Some(top.path().join(entrypoint))
}

/// Hapus `<version>/` (tanpa peduli marker); tidak ada = sukses. Dipakai sebelum memasang ulang
/// instalasi bermarker yang gagal smoke test: `finalize` selalu mempertahankan `<version>/` yang
/// bermarker, jadi tanpa ini instalasi rusak tidak pernah tergantikan.
pub fn remove_installed(plugin_dir: &Path, version: &str) -> std::io::Result<()> {
    match std::fs::remove_dir_all(plugin_dir.join(version)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Hapus versi lain, `<keep_version>/` tanpa marker, dan sisa `.staging-*`.
pub fn cleanup(plugin_dir: &Path, keep_version: &str) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(plugin_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            let keep = name == keep_version && path.join(MARKER).is_file();
            if !keep {
                std::fs::remove_dir_all(&path)?;
            }
        } else if name.starts_with(STAGING_PREFIX) {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}
