//! Registri plugin: status per proses dan instalasi satu-penerbangan (spec §5.1).
//!
//! Registri tidak tahu aturan plugin mana pun; tiap plugin punya `provision()` sendiri
//! dan satu cabang `match` di [`Installer::run`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use crate::backend::CodeIndexBackend;
use crate::catalog::PluginId;
use crate::codegraph;
use crate::status::PluginStatus;

pub struct RegistryConfig {
    pub data_dir: PathBuf,
    /// `ADUS_CODEGRAPH_BIN`: bila ada, tidak ada unduhan.
    pub codegraph_bin: Option<PathBuf>,
    /// Klien unduhan; pemanggil mengaktifkan redirect (GitHub mengalihkan aset rilis).
    pub http: reqwest::Client,
}

/// Pemicu `reconcile`. `Startup`/`Toggle` mengulang plugin `Failed`; `Review` tidak pernah.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Startup,
    Toggle,
    Review,
}

#[derive(Clone)]
pub struct PluginRegistry {
    inner: Arc<Inner>,
}

struct Inner {
    installer: Installer,
    slots: RwLock<HashMap<PluginId, Slot>>,
}

struct Slot {
    status: PluginStatus,
    /// Terisi hanya saat `status` adalah `Ready`.
    backend: Option<CodeIndexBackend>,
}

impl Slot {
    fn new() -> Self {
        Slot {
            status: PluginStatus::NotInstalled,
            backend: None,
        }
    }

    fn set(&mut self, status: PluginStatus, backend: Option<CodeIndexBackend>) {
        self.status = status;
        self.backend = backend;
    }
}

enum Installer {
    Real(RegistryConfig),
    Disabled,
    #[cfg(feature = "test-support")]
    Fake(fake::FakeInstaller),
}

impl Installer {
    async fn run(&self, id: PluginId) -> Result<CodeIndexBackend, String> {
        match self {
            Installer::Real(cfg) => match id {
                PluginId::Codegraph => codegraph::provision(cfg).await,
            },
            Installer::Disabled => Err("plugins are disabled".to_string()),
            #[cfg(feature = "test-support")]
            Installer::Fake(fake) => fake.run().await,
        }
    }
}

impl PluginRegistry {
    pub fn new(cfg: RegistryConfig) -> Self {
        Self::with_installer(Installer::Real(cfg))
    }

    /// Tidak pernah memasang apa pun; status selalu `NotInstalled` (test dan `doctor`).
    pub fn disabled() -> Self {
        Self::with_installer(Installer::Disabled)
    }

    fn with_installer(installer: Installer) -> Self {
        PluginRegistry {
            inner: Arc::new(Inner {
                installer,
                slots: RwLock::new(HashMap::new()),
            }),
        }
    }

    pub fn status(&self, id: PluginId) -> PluginStatus {
        let slots = self
            .inner
            .slots
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        slots
            .get(&id)
            .map_or(PluginStatus::NotInstalled, |slot| slot.status.clone())
    }

    /// Tidak memblokir. Memulai paling banyak satu tugas instalasi per plugin; tidak berbuat apa-apa
    /// bila `enabled` false, bila instalasi sedang berjalan, atau bila plugin sudah `Ready`.
    /// Harus dipanggil dari dalam runtime tokio.
    pub fn reconcile(&self, id: PluginId, enabled: bool, trigger: Trigger) {
        if !enabled || matches!(self.inner.installer, Installer::Disabled) {
            return;
        }
        {
            let mut slots = self
                .inner
                .slots
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let slot = slots.entry(id).or_insert_with(Slot::new);
            let start = matches!(
                (&slot.status, trigger),
                (PluginStatus::NotInstalled, _)
                    | (
                        PluginStatus::Failed { .. },
                        Trigger::Startup | Trigger::Toggle
                    )
            );
            if !start {
                return;
            }
            slot.set(PluginStatus::Installing, None);
        }

        let inner = Arc::clone(&self.inner);
        tokio::spawn(async move {
            // Instalasi berjalan di tugas sendiri supaya panic-nya tidak menyisakan `Installing`.
            let worker = Arc::clone(&inner);
            let outcome = tokio::spawn(async move { worker.installer.run(id).await })
                .await
                .unwrap_or_else(|_| Err("install task failed".to_string()));
            let mut slots = inner.slots.write().unwrap_or_else(PoisonError::into_inner);
            let slot = slots.entry(id).or_insert_with(Slot::new);
            match outcome {
                Ok(backend) => {
                    let version = backend.version();
                    slot.set(PluginStatus::Ready { version }, Some(backend));
                }
                Err(reason) => slot.set(PluginStatus::Failed { reason }, None),
            }
        });
    }

    /// `Some` hanya bila `enabled` dan codegraph `Ready`. Bila `enabled` tetapi belum terpasang,
    /// memicu instalasi (`Trigger::Review`) dan mengembalikan `None` untuk review ini.
    pub fn codegraph_for_review(&self, enabled: bool) -> Option<CodeIndexBackend> {
        if !enabled {
            return None;
        }
        let missing = {
            let slots = self
                .inner
                .slots
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            match slots.get(&PluginId::Codegraph) {
                Some(slot) if matches!(slot.status, PluginStatus::Ready { .. }) => {
                    return slot.backend.clone();
                }
                Some(slot) => matches!(slot.status, PluginStatus::NotInstalled),
                None => true,
            }
        };
        if missing {
            self.reconcile(PluginId::Codegraph, true, Trigger::Review);
        }
        None
    }
}

#[cfg(feature = "test-support")]
mod fake {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    pub(super) struct FakeInstaller {
        results: Mutex<VecDeque<Result<CodeIndexBackend, String>>>,
        delay: Duration,
        pub(super) attempts: AtomicUsize,
    }

    impl FakeInstaller {
        pub(super) fn new(results: Vec<Result<CodeIndexBackend, String>>, delay: Duration) -> Self {
            FakeInstaller {
                results: Mutex::new(results.into()),
                delay,
                attempts: AtomicUsize::new(0),
            }
        }

        pub(super) async fn run(&self) -> Result<CodeIndexBackend, String> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            self.results
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or_else(|| Err("no fake install result queued".to_string()))
        }
    }
}

#[cfg(feature = "test-support")]
impl PluginRegistry {
    /// Tiap percobaan instalasi menunggu `delay` lalu mengambil hasil berikutnya dari `results`.
    pub fn with_fake_installer(
        results: Vec<Result<CodeIndexBackend, String>>,
        delay: std::time::Duration,
    ) -> Self {
        Self::with_installer(Installer::Fake(fake::FakeInstaller::new(results, delay)))
    }

    /// Jumlah percobaan instalasi sejauh ini (hanya registri berpenginstal palsu).
    pub fn install_attempts(&self) -> usize {
        match &self.inner.installer {
            Installer::Fake(fake) => fake.attempts.load(std::sync::atomic::Ordering::SeqCst),
            _ => 0,
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::backend::Canned;

    const SLOW: Duration = Duration::from_millis(150);

    fn canned() -> CodeIndexBackend {
        CodeIndexBackend::Canned(Canned::default())
    }

    async fn settle(registry: &PluginRegistry) -> PluginStatus {
        let started = Instant::now();
        loop {
            let status = registry.status(PluginId::Codegraph);
            if status != PluginStatus::Installing {
                return status;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "install never settled"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn reconcile_single_flight() {
        let registry = PluginRegistry::with_fake_installer(vec![Ok(canned()), Ok(canned())], SLOW);
        registry.reconcile(PluginId::Codegraph, true, Trigger::Toggle);
        registry.reconcile(PluginId::Codegraph, true, Trigger::Toggle);
        assert_eq!(
            registry.status(PluginId::Codegraph),
            PluginStatus::Installing
        );
        assert!(matches!(
            settle(&registry).await,
            PluginStatus::Ready { .. }
        ));
        assert_eq!(registry.install_attempts(), 1);
    }

    #[tokio::test]
    async fn review_trigger_skips_failed() {
        let registry = PluginRegistry::with_fake_installer(
            vec![Err("boom".into()), Ok(canned())],
            Duration::ZERO,
        );
        registry.reconcile(PluginId::Codegraph, true, Trigger::Toggle);
        assert_eq!(
            settle(&registry).await,
            PluginStatus::Failed {
                reason: "boom".into()
            }
        );
        assert!(registry.codegraph_for_review(true).is_none());
        assert_eq!(registry.install_attempts(), 1);
        assert!(matches!(
            registry.status(PluginId::Codegraph),
            PluginStatus::Failed { .. }
        ));

        registry.reconcile(PluginId::Codegraph, true, Trigger::Toggle);
        assert!(matches!(
            settle(&registry).await,
            PluginStatus::Ready { .. }
        ));
        assert_eq!(registry.install_attempts(), 2);
    }

    #[tokio::test]
    async fn disabled_plugin_not_offered() {
        let registry = PluginRegistry::with_fake_installer(vec![Ok(canned())], Duration::ZERO);
        registry.reconcile(PluginId::Codegraph, true, Trigger::Startup);
        assert!(matches!(
            settle(&registry).await,
            PluginStatus::Ready { .. }
        ));
        assert!(registry.codegraph_for_review(false).is_none());
        assert!(registry.codegraph_for_review(true).is_some());
    }

    #[tokio::test]
    async fn review_trigger_installs_when_missing() {
        let registry = PluginRegistry::with_fake_installer(vec![Ok(canned())], Duration::ZERO);
        assert!(registry.codegraph_for_review(true).is_none());
        assert!(matches!(
            settle(&registry).await,
            PluginStatus::Ready { .. }
        ));
        assert_eq!(registry.install_attempts(), 1);
        assert!(registry.codegraph_for_review(true).is_some());
    }

    #[tokio::test]
    async fn reconcile_when_not_enabled_does_nothing() {
        let registry = PluginRegistry::with_fake_installer(vec![Ok(canned())], Duration::ZERO);
        registry.reconcile(PluginId::Codegraph, false, Trigger::Toggle);
        assert_eq!(
            registry.status(PluginId::Codegraph),
            PluginStatus::NotInstalled
        );
        assert_eq!(registry.install_attempts(), 0);
    }

    #[tokio::test]
    async fn disabled_registry_never_installs() {
        let registry = PluginRegistry::disabled();
        registry.reconcile(PluginId::Codegraph, true, Trigger::Toggle);
        assert!(registry.codegraph_for_review(true).is_none());
        assert_eq!(
            registry.status(PluginId::Codegraph),
            PluginStatus::NotInstalled
        );
    }
}
