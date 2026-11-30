//! Versi codegraph dan SHA-256 tiap aset rilis, dipin di source Adus.
//! Naik versi berarti merilis Adus baru dengan konstanta yang diganti (spec §5.3).

pub const CODEGRAPH_VERSION: &str = "1.6.7";

const DOWNLOAD_BASE: &str = "https://github.com/colbymchenry/codegraph/releases/download";

/// Satu aset rilis yang boleh diunduh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asset {
    pub name: &'static str,
    pub sha256_hex: &'static str,
    /// Path launcher relatif terhadap satu-satunya direktori puncak arsip (nama direktori tidak di-hardcode, spec A.1).
    pub entrypoint: &'static str,
}

pub const LINUX_X64: Asset = Asset {
    name: "codegraph-linux-x64.tar.gz",
    sha256_hex: "55910bef8053997c5ffd0224e87d6543a498f0ad7ac320458fb33df662217a16",
    entrypoint: "bin/codegraph",
};

// Susunan arsip arm64 diasumsikan sama dengan x64 (spec A.1, belum diverifikasi).
pub const LINUX_ARM64: Asset = Asset {
    name: "codegraph-linux-arm64.tar.gz",
    sha256_hex: "bc1628a1c1aed58db08976fcbf7f297c9a166b6a112c09ca08c588549c4e4dec",
    entrypoint: "bin/codegraph",
};

/// Aset untuk pasangan OS/arsitektur (nilai `std::env::consts`); hanya Linux x64/arm64.
pub fn asset_for(os: &str, arch: &str) -> Option<Asset> {
    match (os, arch) {
        ("linux", "x86_64") => Some(LINUX_X64),
        ("linux", "aarch64") => Some(LINUX_ARM64),
        _ => None,
    }
}

/// Aset untuk host ini; `None` berarti hanya `ADUS_CODEGRAPH_BIN` yang bisa dipakai.
pub fn host_asset() -> Option<Asset> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn asset_url(asset: &Asset) -> String {
    format!("{DOWNLOAD_BASE}/v{CODEGRAPH_VERSION}/{}", asset.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_for_covers_only_linux_x64_and_arm64() {
        assert_eq!(asset_for("linux", "x86_64"), Some(LINUX_X64));
        assert_eq!(asset_for("linux", "aarch64"), Some(LINUX_ARM64));
        assert_eq!(asset_for("windows", "x86_64"), None);
        assert_eq!(asset_for("macos", "aarch64"), None);
        assert_eq!(asset_for("linux", "riscv64"), None);
    }

    #[test]
    fn asset_url_points_at_the_pinned_release() {
        assert_eq!(
            asset_url(&LINUX_X64),
            "https://github.com/colbymchenry/codegraph/releases/download/v1.6.7/codegraph-linux-x64.tar.gz"
        );
    }
}
