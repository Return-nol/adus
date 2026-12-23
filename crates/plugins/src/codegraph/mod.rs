//! Integrasi codegraph: versi dan hash rilis yang dipin, serta runner CLI-nya.

mod json;
pub mod pin;
mod runner;

pub use json::{CallerHit, CallersResult, SymbolHit};
pub use runner::{
    CODEGRAPH_COMMAND_TIMEOUT, CODEGRAPH_INDEX_TIMEOUT, CodegraphBin, RunError, SMOKE_TIMEOUT,
};

use std::path::PathBuf;

use crate::backend::CodeIndexBackend;
use crate::install::{self, InstallRequest};
use crate::registry::RegistryConfig;

/// Batas unduhan arsip rilis.
const DOWNLOAD_MAX_BYTES: u64 = 150 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
/// Batas teks versi asing yang ikut ke pesan error.
const MAX_REPORTED_VERSION_CHARS: usize = 64;

/// Versi yang ditemukan harus sama persis dengan yang dipin.
pub fn check_version(found: &str, expected: &str) -> Result<(), String> {
    let found = found.trim();
    if found == expected {
        return Ok(());
    }
    let shown: String = found.chars().take(MAX_REPORTED_VERSION_CHARS).collect();
    Err(format!(
        "version mismatch: expected {expected}, found {shown}"
    ))
}

/// Smoke test satu launcher; error berupa teks pendek yang aman untuk operator.
async fn probe(program: PathBuf) -> Result<CodegraphBin, String> {
    CodegraphBin::probe(program)
        .await
        .map_err(|err| err.to_string())
}

async fn remove_existing(plugin_dir: &std::path::Path) {
    let dir = plugin_dir.to_path_buf();
    match tokio::task::spawn_blocking(move || {
        install::remove_installed(&dir, pin::CODEGRAPH_VERSION)
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            tracing::warn!(kind = ?err.kind(), "cannot remove the unusable codegraph install");
        }
        Err(join) => tracing::warn!(error = %join, "codegraph removal task failed"),
    }
}

/// Menyiapkan backend codegraph: override `ADUS_CODEGRAPH_BIN` (tanpa unduhan), instalasi yang
/// sudah ada, atau unduhan terverifikasi. Semua kegagalan menjadi alasan yang aman ditampilkan.
pub async fn provision(cfg: &RegistryConfig) -> Result<CodeIndexBackend, String> {
    if let Some(program) = &cfg.codegraph_bin {
        let bin = probe(program.clone()).await?;
        check_version(&bin.version, pin::CODEGRAPH_VERSION)?;
        return Ok(CodeIndexBackend::Codegraph(bin));
    }

    let plugin_dir = cfg.data_dir.join("plugins").join("codegraph");
    // Instalasi untuk satu plugin berjalan satu-satu, jadi membersihkan sisa di sini aman.
    let cleanup_dir = plugin_dir.clone();
    match tokio::task::spawn_blocking(move || {
        install::cleanup(&cleanup_dir, pin::CODEGRAPH_VERSION)
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            tracing::warn!(kind = ?err.kind(), "cannot clean up old codegraph installs");
        }
        Err(join) => tracing::warn!(error = %join, "codegraph cleanup task failed"),
    }

    let asset = pin::host_asset();
    let entrypoint = asset.as_ref().map_or("bin/codegraph", |a| a.entrypoint);
    let existing_dir = plugin_dir.clone();
    let existing = tokio::task::spawn_blocking(move || {
        install::installed_entrypoint(&existing_dir, pin::CODEGRAPH_VERSION, entrypoint)
    })
    .await
    .map_err(|_| "install task failed".to_string())?;
    if let Some(program) = existing {
        let usable = match probe(program).await {
            Ok(bin) => check_version(&bin.version, pin::CODEGRAPH_VERSION).map(|()| bin),
            Err(reason) => Err(reason),
        };
        match usable {
            Ok(bin) => return Ok(CodeIndexBackend::Codegraph(bin)),
            Err(reason) => {
                // `install` keeps a marked `<version>/`, so a broken one must go before the
                // download or it would be reinstalled over forever.
                tracing::warn!(%reason, "existing codegraph install is unusable; reinstalling");
                remove_existing(&plugin_dir).await;
            }
        }
    }

    let Some(asset) = asset else {
        return Err("no codegraph download for this platform; set ADUS_CODEGRAPH_BIN".to_string());
    };
    let request = InstallRequest {
        http: &cfg.http,
        url: pin::asset_url(&asset),
        sha256_hex: asset.sha256_hex,
        plugin_dir: &plugin_dir,
        version: pin::CODEGRAPH_VERSION,
        entrypoint: asset.entrypoint,
        max_bytes: DOWNLOAD_MAX_BYTES,
        timeout: DOWNLOAD_TIMEOUT,
    };
    // `install` membandingkan versi smoke dengan `version` memakai teks galat yang sama dengan
    // `check_version`, jadi smoke cukup mengembalikan versi yang dibaca `probe`.
    let program = install::install(request, |entry| async move {
        probe(entry).await.map(|bin| bin.version)
    })
    .await
    .map_err(|err| err.to_string())?;
    let bin = probe(program).await?;
    check_version(&bin.version, pin::CODEGRAPH_VERSION)?;
    Ok(CodeIndexBackend::Codegraph(bin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_version_requires_the_exact_version() {
        assert_eq!(check_version("1.6.7\n", "1.6.7"), Ok(()));
        assert_eq!(
            check_version("1.6.6", "1.6.7"),
            Err("version mismatch: expected 1.6.7, found 1.6.6".to_string())
        );
    }

    #[test]
    fn version_mismatch_clips_foreign_text() {
        let long = "9".repeat(200);
        let reason = check_version(&long, "1.6.7").expect_err("mismatch");
        assert_eq!(
            reason,
            format!("version mismatch: expected 1.6.7, found {}", "9".repeat(64))
        );
    }
}
