//! What every job of [`Engine`] needs before and around its work: the repo's connection, git
//! client and models, and how provider errors map to [`EngineError`].

use std::sync::Arc;

use adus_core::types::ConnectionKind;
use adus_db::ai;
use adus_db::connections::{self, Connection, ConnectionStatus};
use adus_db::repositories::Repository;
use adus_db::settings::Settings;
use adus_git::{GitError, GitProvider, PullRequest, RepoRef};
use uuid::Uuid;

use super::Engine;
use crate::error::{EngineError, db_error};

/// The pull request a job works on, and how to reach it.
#[derive(Clone, Copy)]
pub(crate) struct PrContext<'a> {
    pub conn: &'a Connection,
    pub git: &'a dyn GitProvider,
    pub repo_ref: &'a RepoRef,
    pub repo: &'a Repository,
    pub pr: &'a PullRequest,
}

impl Engine {
    /// The repo's review provider (else the default one) when it is enabled and has a model:
    /// `(provider id, primary model, fast model)`, the fast model falling back to the primary.
    pub(crate) async fn models(
        &self,
        repo: &Repository,
        settings: &Settings,
    ) -> Result<Option<(Uuid, String, String)>, EngineError> {
        let provider = match repo.review_provider_id.or(settings.default_provider_id) {
            Some(id) => ai::get_provider(&self.db, id).await.map_err(db_error)?,
            None => None,
        }
        .filter(|p| p.enabled);
        Ok(provider.as_ref().and_then(|p| {
            let primary = p.primary_model()?;
            let fast = p.effective_fast_model().unwrap_or(primary);
            Some((p.id, primary.to_string(), fast.to_string()))
        }))
    }

    /// Connection milik repo.
    pub(crate) async fn connection(&self, repo: &Repository) -> Result<Connection, EngineError> {
        connections::get(&self.db, repo.connection_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| EngineError::Fatal("connection not found".into()))
    }

    /// Provider git dengan PAT connection yang sudah didekripsi, plus referensi repo-nya.
    pub(crate) fn provider(
        &self,
        conn: &Connection,
        repo: &Repository,
    ) -> Result<(Arc<dyn GitProvider>, RepoRef), EngineError> {
        let token = self
            .cipher
            .decrypt(&conn.encrypted_token)
            .map_err(|_| EngineError::Fatal("cannot decrypt the connection token".into()))?;
        let git = self.git.create(conn.kind, &conn.org_or_owner, &token);
        let repo_ref = RepoRef {
            external_id: repo.external_id.clone(),
            owner: repo.owner.clone(),
            project: repo.project.clone(),
            name: repo.name.clone(),
        };
        Ok((git, repo_ref))
    }

    /// The pull request; one that no longer exists is Fatal.
    pub(crate) async fn fetch_pr(
        &self,
        conn: &Connection,
        git: &dyn GitProvider,
        repo_ref: &RepoRef,
        pr_number: i64,
    ) -> Result<PullRequest, EngineError> {
        match git.get_pr(repo_ref, pr_number).await {
            Ok(pr) => Ok(pr),
            Err(GitError::NotFound) => Err(EngineError::Fatal("pull request not found".into())),
            Err(err) => Err(self.fetch_error(conn, err).await),
        }
    }

    /// Saat mengambil data, semua error selain token ditolak dianggap sementara.
    pub(crate) async fn fetch_error(&self, conn: &Connection, err: GitError) -> EngineError {
        match err {
            GitError::Unauthorized => self.unauthorized(conn).await,
            other => EngineError::Retryable(format!("git provider: {other}"), None),
        }
    }

    /// GitHub memposting review dalam satu request, jadi aman diulang saat rate limit, 5xx atau
    /// gangguan jaringan; 4xx lain (mis. 422) tidak akan berubah, jadi fatal. Azure memposting
    /// thread satu per satu: mengulang akan menggandakan thread yang sudah terposting, jadi
    /// selalu fatal.
    pub(super) async fn post_error(&self, conn: &Connection, err: GitError) -> EngineError {
        let message = format!("posting the review failed: {err}");
        match (err, conn.kind) {
            (GitError::Unauthorized, _) => self.unauthorized(conn).await,
            (GitError::RateLimited | GitError::Http(_), ConnectionKind::Github) => {
                EngineError::Retryable(message, None)
            }
            (GitError::Status(status), ConnectionKind::Github) if status >= 500 => {
                EngineError::Retryable(message, None)
            }
            _ => EngineError::Fatal(message),
        }
    }

    /// PAT ditolak: tandai connection `invalid` supaya admin melihatnya di dashboard.
    pub(crate) async fn unauthorized(&self, conn: &Connection) -> EngineError {
        if let Err(err) =
            connections::set_status(&self.db, conn.id, ConnectionStatus::Invalid).await
        {
            return db_error(err);
        }
        EngineError::Fatal(format!(
            "the git provider rejected the token of connection \"{}\"",
            conn.name
        ))
    }

    /// Token ditolak → connection `invalid` dan fatal; rate limit / HTTP → boleh diulang.
    pub(crate) async fn reply_error(&self, conn: &Connection, err: GitError) -> EngineError {
        let message = format!("posting the reply failed: {err}");
        match err {
            GitError::Unauthorized => self.unauthorized(conn).await,
            GitError::RateLimited | GitError::Http(_) | GitError::Status(_) => {
                EngineError::Retryable(message, None)
            }
            GitError::NotFound | GitError::Decode(_) => EngineError::Fatal(message),
        }
    }
}
