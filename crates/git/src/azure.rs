//! Provider Azure DevOps Services (REST 7.1) dengan PAT.
//!
//! `RepoRef` untuk Azure: `owner` = organization, `project` = GUID project, `name` = nama repo,
//! `external_id` = GUID repo. Semua URL API memakai GUID (Azure menerima id sebagai ganti nama).

use std::collections::HashMap;

use async_trait::async_trait;
use reqwest::{RequestBuilder, Response, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use adus_core::types::is_adus_comment;

use crate::diff::unified_patch;
use crate::text::{MAX_FILES, MAX_LINKED, MAX_STORIES, file_text, percent_decode};
use crate::{
    CloneSpec, FileDiff, FileStatus, GitError, GitProvider, InlineComment, PatOwner, PostedComment,
    PrThread, PrThreadComment, PullRequest, RemoteRepo, RepoRef, RequirementDoc, RequirementKind,
    RequirementSet, RequirementStory, ThreadRef, ThreadStatus, basic_auth_header, decode,
    extract_urls, git_url, html_to_text, normalize_path,
};

const API_VERSION: &str = "7.1";
/// Batas halaman `$top`/`$skip` (30 x 100 = 3000 perubahan).
const MAX_PAGES: usize = 30;
const PAGE_SIZE: usize = 100;
/// Satu subscription per event.
const EVENTS: [&str; 3] = [
    "git.pullrequest.created",
    "git.pullrequest.updated",
    "ms.vss-code.git-pullrequest-comment-event",
];

pub struct AzureProvider {
    http: reqwest::Client,
    base_url: String,
    organization: String,
    token: String,
}

impl AzureProvider {
    /// `http` dibuat pemanggil (timeout diatur di sana). `base_url` contoh `https://dev.azure.com`.
    pub fn new(
        http: reqwest::Client,
        base_url: String,
        organization: String,
        token: String,
    ) -> Self {
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            organization,
            token,
        }
    }

    fn org_url(&self, rest: &str) -> String {
        format!("{}/{}/_apis{}", self.base_url, self.organization, rest)
    }

    /// URL di bawah repo. Memakai GUID project dan GUID repo; `project` wajib.
    fn repo_url(&self, repo: &RepoRef, rest: &str) -> Result<String, GitError> {
        let project = repo
            .project
            .as_deref()
            .ok_or_else(|| GitError::Http("missing project".into()))?;
        Ok(format!(
            "{}/{}/{}/_apis/git/repositories/{}{}",
            self.base_url, self.organization, project, repo.external_id, rest
        ))
    }

    /// PAT dikirim sebagai Basic auth dengan username kosong: `base64(":" + PAT)`.
    fn with_headers(&self, req: RequestBuilder) -> RequestBuilder {
        req.basic_auth("", Some(&self.token))
            .header("User-Agent", "adus")
    }

    fn get(&self, url: &str) -> RequestBuilder {
        self.with_headers(self.http.get(url))
            .query(&[("api-version", API_VERSION)])
    }

    fn post(&self, url: &str) -> RequestBuilder {
        self.with_headers(self.http.post(url))
            .query(&[("api-version", API_VERSION)])
    }

    fn patch(&self, url: &str) -> RequestBuilder {
        self.with_headers(self.http.patch(url))
            .query(&[("api-version", API_VERSION)])
    }

    fn delete(&self, url: &str) -> RequestBuilder {
        self.with_headers(self.http.delete(url))
            .query(&[("api-version", API_VERSION)])
    }

    /// Kirim request lalu petakan status gagal ke `GitError`. Token, URL, dan body tidak pernah
    /// masuk pesan error.
    async fn send(&self, req: RequestBuilder) -> Result<Response, GitError> {
        let resp = req
            .send()
            .await
            .map_err(|e| GitError::Http(e.without_url().to_string()))?;
        let status = resp.status();
        // Azure menjawab PAT salah/kedaluwarsa dengan 203 + halaman HTML sign-in.
        if status == StatusCode::NON_AUTHORITATIVE_INFORMATION {
            return Err(GitError::Unauthorized);
        }
        if status.is_success() {
            return Ok(resp);
        }
        Err(match status {
            StatusCode::UNAUTHORIZED => GitError::Unauthorized,
            StatusCode::TOO_MANY_REQUESTS => GitError::RateLimited,
            StatusCode::NOT_FOUND => GitError::NotFound,
            other => GitError::Status(other.as_u16()),
        })
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, GitError> {
        decode(self.send(self.get(url)).await?).await
    }

    /// Semua iterasi PR. Tiap iterasi punya merge base (`commonRefCommit`) dan head (`sourceRefCommit`).
    async fn iterations(&self, repo: &RepoRef, number: i64) -> Result<Vec<AzIteration>, GitError> {
        let list: AzList<AzIteration> = self
            .get_json(&self.repo_url(repo, &format!("/pullRequests/{number}/iterations"))?)
            .await?;
        Ok(list.value)
    }

    /// Ambil semua perubahan lewat `$top`/`$skip` (maks `MAX_PAGES`). Berlanjut selama respons
    /// bilang masih ada: `nextSkip`/`nextTop` > 0 (iterasi PR) atau `allChangesIncluded == false`
    /// (diff commit).
    async fn get_changes(
        &self,
        url: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<AzChange>, GitError> {
        let mut all: Vec<AzChange> = Vec::new();
        for page in 1..=MAX_PAGES {
            let req = self
                .get(url)
                .query(params)
                .query(&[("$top", PAGE_SIZE)])
                .query(&[("$skip", all.len())]);
            let body: AzChanges = decode(self.send(req).await?).await?;
            let got = body.changes.len();
            let more =
                body.next_skip > 0 || body.next_top > 0 || body.all_changes_included == Some(false);
            all.extend(body.changes);
            if !more || got == 0 {
                return Ok(all);
            }
            if page == MAX_PAGES {
                tracing::warn!(max_pages = MAX_PAGES, "azure changes pagination truncated");
            }
        }
        Ok(all)
    }

    /// Isi file pada commit `sha`. 404 = `NotFound`: pemanggil hanya meminta sisi yang seharusnya
    /// ada, jadi 404 berarti GUID/sha/path salah, bukan file kosong.
    async fn content(&self, repo: &RepoRef, path: &str, sha: &str) -> Result<Vec<u8>, GitError> {
        let slash_path = format!("/{path}");
        let req = self.get(&self.repo_url(repo, "/items")?).query(&[
            ("path", slash_path.as_str()),
            ("versionDescriptor.version", sha),
            ("versionDescriptor.versionType", "commit"),
            ("$format", "octetStream"),
        ]);
        match self.send(req).await {
            Ok(resp) => resp
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| GitError::Http(e.without_url().to_string())),
            Err(e) => Err(e),
        }
    }

    /// Ubah daftar perubahan jadi `FileDiff` dengan mengambil isi file di `base_sha` dan `head_sha`.
    // ponytail: isi file diambil berurutan, 2 request per file (maks 3000 file = 6000 request).
    // Naikkan ke `buffer_unordered(8)` kalau PR besar terasa lambat.
    async fn with_patches(
        &self,
        repo: &RepoRef,
        base_sha: &str,
        head_sha: &str,
        changes: Vec<AzChange>,
    ) -> Result<Vec<FileDiff>, GitError> {
        let mut out = Vec::new();
        for c in changes {
            // Lewati folder, submodule (`commit`), dan entri sisi-lama rename (`sourceRename`).
            let object_type = c.item.git_object_type.as_deref();
            if c.item.is_folder
                || matches!(object_type, Some("tree" | "commit"))
                || c.has_change_type("sourceRename")
            {
                continue;
            }
            let status = c.status();
            // A deleted file has `item.path: null` and its path in `originalPath`.
            let Some(raw_path) = c.item.path.as_deref().or(match status {
                FileStatus::Deleted => c.original_path.as_deref(),
                _ => None,
            }) else {
                continue;
            };
            let path = normalize_path(raw_path);
            let old_path = match status {
                FileStatus::Renamed => c.original_path.as_deref().map(normalize_path),
                _ => None,
            };
            let old_src = old_path.as_deref().unwrap_or(&path);
            let old = match status {
                FileStatus::Added => Vec::new(),
                _ => self.content(repo, old_src, base_sha).await?,
            };
            let new = match status {
                FileStatus::Deleted => Vec::new(),
                _ => self.content(repo, &path, head_sha).await?,
            };
            // Bukan UTF-8 = biner, tanpa patch.
            let patch = match (String::from_utf8(old), String::from_utf8(new)) {
                (Ok(old), Ok(new)) => Some(unified_patch(&old, &new)),
                _ => None,
            };
            out.push(FileDiff {
                path,
                old_path,
                status,
                patch,
            });
        }
        Ok(out)
    }

    async fn post_thread(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        body: &Value,
    ) -> Result<Response, GitError> {
        let url = self.repo_url(repo, &format!("/pullRequests/{pr_number}/threads"))?;
        self.send(self.post(&url).json(body)).await
    }

    /// URL of one thread. The id must be numeric so stored ids cannot reshape the path.
    fn thread_url(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        thread: &ThreadRef,
        rest: &str,
    ) -> Result<String, GitError> {
        let id = numeric_id(&thread.thread_id)?;
        self.repo_url(
            repo,
            &format!("/pullRequests/{pr_number}/threads/{id}{rest}"),
        )
    }

    /// One `wit/workitems` batch with relations. `fields` cannot be combined with `$expand`, so
    /// every field comes back. `errorPolicy=omit` keeps one deleted or inaccessible item from
    /// failing the batch; such entries are dropped.
    async fn work_items(&self, ids: &[i64]) -> Result<Vec<AzWorkItem>, GitError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        let req = self.get(&self.org_url("/wit/workitems")).query(&[
            ("ids", ids.join(",").as_str()),
            ("$expand", "relations"),
            ("errorPolicy", "omit"),
        ]);
        let items: AzWorkItems = decode(self.send(req).await?).await?;
        Ok(items.value.into_iter().flatten().collect())
    }

    /// `"{title}\n\n{description}\n\nAcceptance criteria:\n{AC}"`, empty parts left out.
    fn work_item_doc(&self, item: &AzWorkItem) -> RequirementDoc {
        let title = item.field("System.Title").to_string();
        let mut text = title.clone();
        for (label, field) in [
            ("", "System.Description"),
            (
                "Acceptance criteria:\n",
                "Microsoft.VSTS.Common.AcceptanceCriteria",
            ),
        ] {
            let body = html_to_text(item.field(field));
            if !body.is_empty() {
                text.push_str("\n\n");
                text.push_str(label);
                text.push_str(&body);
            }
        }
        let id = item.id.to_string();
        let project = item.field("System.TeamProject");
        RequirementDoc {
            kind: RequirementKind::WorkItem,
            title,
            url: git_url(
                &self.base_url,
                &[&self.organization, project, "_workitems", "edit", &id],
            ),
            text,
        }
    }

    /// A `_git/{repo}?path=` link inside this organization (`{base}/{org}/…` or
    /// `{org}.visualstudio.com/…`), with its version chosen by the PRD version rule. Anything
    /// else is `None` and never requested.
    fn prd_target(
        &self,
        link: &str,
        repo: &RepoRef,
        pr: &PullRequest,
        changed_paths: &[String],
    ) -> Option<PrdFile> {
        let url = Url::parse(link).ok()?;
        let base = Url::parse(&self.base_url).ok()?;
        let host = url.host_str()?;
        let segments: Vec<&str> = url.path_segments()?.collect();
        let rest = if host == base.host_str()?
            && url.port_or_known_default() == base.port_or_known_default()
            && segments.first()?.eq_ignore_ascii_case(&self.organization)
        {
            &segments[1..]
        } else if host.eq_ignore_ascii_case(&format!("{}.visualstudio.com", self.organization)) {
            &segments[..]
        } else {
            return None;
        };
        let [project, "_git", name, ..] = rest else {
            return None;
        };
        let query = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let path = normalize_path(&query("path")?);
        let name = percent_decode(name)?;
        let version = query("version")
            .and_then(|v| {
                let kind = match v.get(..2)? {
                    "GB" => "branch",
                    "GC" => "commit",
                    "GT" => "tag",
                    _ => return None,
                };
                Some((kind, v.get(2..)?.to_string())).filter(|(_, v)| !v.is_empty())
            })
            .or_else(|| {
                let changed = name.eq_ignore_ascii_case(&repo.name)
                    && changed_paths.iter().any(|c| normalize_path(c) == path);
                changed.then(|| ("commit", pr.head_sha.clone()))
            });
        Some(PrdFile {
            project: percent_decode(project)?,
            repo: name,
            path,
            version,
        })
    }

    /// Fetches one PRD file through the Items API with the PAT. Any failure is `None`.
    async fn prd_file(&self, file: &PrdFile, link: &str) -> Option<RequirementDoc> {
        let url = git_url(
            &self.base_url,
            &[
                &self.organization,
                &file.project,
                "_apis",
                "git",
                "repositories",
                &file.repo,
                "items",
            ],
        )?;
        let slash_path = format!("/{}", file.path);
        let mut req = self
            .get(&url)
            .query(&[("path", slash_path.as_str()), ("$format", "octetStream")]);
        if let Some((kind, version)) = &file.version {
            req = req.query(&[
                ("versionDescriptor.version", version.as_str()),
                ("versionDescriptor.versionType", kind),
            ]);
        }
        let body = match self.send(req).await {
            Ok(resp) => resp
                .bytes()
                .await
                .map_err(|e| GitError::Http(e.without_url().to_string())),
            Err(e) => Err(e),
        };
        let bytes = match body {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::debug!(%error, path = %file.path, "azure requirement file skipped");
                return None;
            }
        };
        let Some(text) = file_text(bytes.to_vec()) else {
            tracing::debug!(path = %file.path, "azure requirement file is not UTF-8");
            return None;
        };
        Some(RequirementDoc {
            kind: RequirementKind::File,
            title: file.path.clone(),
            url: Some(link.to_string()),
            text,
        })
    }
}

/// One PRD file: decoded project and repo names, path without leading `/`, and the
/// `versionDescriptor` (type, version) or `None` for the default branch.
#[derive(Clone, PartialEq, Eq, Hash)]
struct PrdFile {
    project: String,
    repo: String,
    path: String,
    version: Option<(&'static str, String)>,
}

const STORY_TYPES: [&str; 3] = ["User Story", "Product Backlog Item", "Requirement"];

type AzWorkItemRefs = AzList<AzResourceRef>;
/// `null` entries are items `errorPolicy=omit` could not return.
type AzWorkItems = AzList<Option<AzWorkItem>>;

/// A missing PAT scope (401/403) affects every work item, so it fails the call instead of
/// skipping one item.
fn is_auth_error(e: &GitError) -> bool {
    matches!(e, GitError::Unauthorized | GitError::Status(403))
}

/// `ResourceRef`: the id is a string.
#[derive(Deserialize)]
struct AzResourceRef {
    id: String,
}

#[derive(Deserialize)]
struct AzWorkItem {
    id: i64,
    #[serde(default)]
    fields: HashMap<String, Value>,
    relations: Option<Vec<AzRelation>>,
}

#[derive(Deserialize)]
struct AzRelation {
    #[serde(default)]
    rel: String,
    #[serde(default)]
    url: String,
}

impl AzWorkItem {
    fn field(&self, name: &str) -> &str {
        self.fields.get(name).and_then(Value::as_str).unwrap_or("")
    }

    fn is_story(&self) -> bool {
        STORY_TYPES.contains(&self.field("System.WorkItemType"))
    }

    /// Parent id: last path segment of the `Hierarchy-Reverse` relation URL.
    fn parent(&self) -> Option<i64> {
        self.relations
            .iter()
            .flatten()
            .find(|r| r.rel == "System.LinkTypes.Hierarchy-Reverse")
            .and_then(|r| r.url.rsplit('/').next()?.parse().ok())
    }
}

/// Azure ids are integers; anything else cannot name an existing thread or comment.
fn numeric_id(id: &str) -> Result<i64, GitError> {
    id.parse().map_err(|_| GitError::NotFound)
}

/// Thread status `1` = active; `commentType` 1 = text.
/// Azure `CommentThreadStatus` of a finding thread, which waits for the developer.
const THREAD_ACTIVE: i64 = 1;
/// Azure `CommentThreadStatus` of an informational thread (summary, command reply): created
/// closed so an "all comments resolved" branch policy does not block the merge.
const THREAD_CLOSED: i64 = 4;

fn thread_body(content: &str, context: Option<Value>, status: i64) -> Value {
    let mut body = json!({
        "comments": [{ "content": content, "commentType": 1 }],
        "status": status,
    });
    if let Some(ctx) = context {
        body["threadContext"] = ctx;
    }
    body
}

#[derive(Deserialize)]
struct AzId {
    id: i64,
}

/// `POST …/threads` response: the new thread and its comments.
#[derive(Deserialize)]
struct AzCreatedThread {
    id: i64,
    #[serde(default)]
    comments: Vec<AzId>,
}

#[derive(Deserialize)]
struct AzList<T> {
    value: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionData {
    authenticated_user: AuthUser,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthUser {
    id: String,
    provider_display_name: String,
    #[serde(default)]
    properties: AuthProps,
}

#[derive(Default, Deserialize)]
struct AuthProps {
    #[serde(rename = "Account")]
    account: Option<AuthAccount>,
}

#[derive(Deserialize)]
struct AuthAccount {
    #[serde(rename = "$value")]
    value: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzRepo {
    id: String,
    name: String,
    default_branch: Option<String>,
    project: AzProject,
}

#[derive(Deserialize)]
struct AzProject {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzPull {
    pull_request_id: i64,
    title: String,
    description: Option<String>,
    #[serde(default)]
    is_draft: bool,
    last_merge_source_commit: AzCommit,
    source_ref_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzCommit {
    commit_id: String,
}

/// PR discussion thread. Strings (`status`, `commentType`) are the REST GET enum names.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzThread {
    id: i64,
    status: Option<String>,
    thread_context: Option<AzThreadContext>,
    #[serde(default)]
    comments: Vec<AzComment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzThreadContext {
    file_path: Option<String>,
    right_file_start: Option<AzPosition>,
}

#[derive(Deserialize)]
struct AzPosition {
    line: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzComment {
    id: i64,
    #[serde(default)]
    author: Option<AzIdentity>,
    content: Option<String>,
    comment_type: Option<String>,
    #[serde(default)]
    is_deleted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzIdentity {
    #[serde(default)]
    unique_name: Option<String>,
}

impl AzThread {
    /// Drops system and deleted comments and comments without an author name (`uniqueName` is
    /// deprecated in Azure's IdentityRef). Resolved = any status but `active`/`pending`/absent.
    fn into_thread(self) -> PrThread {
        let comments: Vec<PrThreadComment> = self
            .comments
            .into_iter()
            .filter(|c| !c.is_deleted && c.comment_type.as_deref() != Some("system"))
            .filter_map(|c| {
                let author = c.author.and_then(|a| a.unique_name)?;
                let body = c.content.unwrap_or_default();
                Some(PrThreadComment {
                    id: c.id.to_string(),
                    author,
                    by_adus: is_adus_comment(&body),
                    body,
                })
            })
            .collect();
        let ctx = self.thread_context;
        PrThread {
            id: Some(self.id.to_string()),
            resolved: !matches!(self.status.as_deref(), None | Some("active" | "pending")),
            path: ctx
                .as_ref()
                .and_then(|c| c.file_path.as_deref())
                .map(normalize_path),
            line: ctx.and_then(|c| c.right_file_start).map(|p| p.line),
            status: self.status,
            // The threads response carries no web URL and the brief forbids an extra request.
            url: None,
            comments,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzIteration {
    id: i64,
    common_ref_commit: AzCommit,
    source_ref_commit: AzCommit,
}

/// Respons `iterations/{n}/changes` (`changeEntries`) dan `diffs/commits` (`changes`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzChanges {
    #[serde(default, alias = "changeEntries")]
    changes: Vec<AzChange>,
    #[serde(default)]
    next_skip: i64,
    #[serde(default)]
    next_top: i64,
    all_changes_included: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzChange {
    change_type: String,
    item: AzItem,
    original_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzItem {
    /// `null` for a deleted file in iteration changes; its path is then the change's `originalPath`.
    path: Option<String>,
    #[serde(default)]
    is_folder: bool,
    git_object_type: Option<String>,
}

impl AzChange {
    /// `changeType` bisa daftar seperti "edit, rename". Dicocokkan per kata (tanpa huruf besar/kecil)
    /// supaya "undelete" tidak dianggap "delete".
    fn has_change_type(&self, name: &str) -> bool {
        self.change_type
            .split(',')
            .any(|t| t.trim().eq_ignore_ascii_case(name))
    }

    /// `rename` dicek sebelum `add`: "add, rename" adalah file hasil pindah, bukan file baru.
    fn status(&self) -> FileStatus {
        if self.has_change_type("delete") {
            FileStatus::Deleted
        } else if self.has_change_type("rename") {
            FileStatus::Renamed
        } else if self.has_change_type("add") {
            FileStatus::Added
        } else {
            FileStatus::Modified
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AzSubscription {
    id: String,
    event_type: String,
    status: Option<String>,
    consumer_inputs: Option<AzConsumerInputs>,
}

#[derive(Deserialize)]
struct AzConsumerInputs {
    url: Option<String>,
}

impl AzSubscription {
    /// Sehat = aktif dan mengarah ke `url` yang diminta. `disabledBySystem`/`disabledByUser`
    /// atau URL lain dianggap hilang.
    fn is_healthy(&self, url: &str) -> bool {
        let same_url = self.consumer_inputs.as_ref().and_then(|c| c.url.as_deref()) == Some(url);
        self.is_active() && same_url
    }

    fn is_active(&self) -> bool {
        self.status.as_deref().is_some_and(|s| {
            s.eq_ignore_ascii_case("enabled") || s.eq_ignore_ascii_case("onProbation")
        })
    }
}

#[async_trait]
impl GitProvider for AzureProvider {
    /// Threads without any text comment left (system-only, all deleted) are dropped.
    async fn list_pr_threads(
        &self,
        repo: &RepoRef,
        pr_number: i64,
    ) -> Result<Vec<PrThread>, GitError> {
        let list: AzList<AzThread> = self
            .get_json(&self.repo_url(repo, &format!("/pullRequests/{pr_number}/threads"))?)
            .await?;
        Ok(list
            .value
            .into_iter()
            .map(AzThread::into_thread)
            .filter(|t| !t.comments.is_empty())
            .collect())
    }

    async fn verify(&self) -> Result<PatOwner, GitError> {
        // `connectionData` adalah endpoint legacy: dipanggil tanpa `api-version`.
        let url = self.org_url("/connectionData");
        let data: ConnectionData =
            decode(self.send(self.with_headers(self.http.get(&url))).await?).await?;
        let user = data.authenticated_user;
        Ok(PatOwner {
            id: user.id,
            login: user.provider_display_name,
            email: user.properties.account.and_then(|a| a.value),
        })
    }

    async fn list_repos(&self) -> Result<Vec<RemoteRepo>, GitError> {
        let list: AzList<AzRepo> = self.get_json(&self.org_url("/git/repositories")).await?;
        Ok(list
            .value
            .into_iter()
            .map(|r| RemoteRepo {
                project_name: Some(r.project.name),
                r#ref: RepoRef {
                    external_id: r.id,
                    owner: self.organization.clone(),
                    project: Some(r.project.id),
                    name: r.name,
                },
                default_branch: r
                    .default_branch
                    .map(|b| b.strip_prefix("refs/heads/").unwrap_or(&b).to_string()),
            })
            .collect())
    }

    /// Satu subscription per event. Id di `existing` yang masih ada (non-404) dipertahankan;
    /// hanya event yang belum punya subscription sehat yang dibuat. Azure tidak memakai `secret`.
    async fn ensure_webhooks(
        &self,
        repo: &RepoRef,
        url: &str,
        _secret: &str,
        existing: &[String],
    ) -> Result<Vec<String>, GitError> {
        let project = repo
            .project
            .as_deref()
            .ok_or_else(|| GitError::Http("missing project".into()))?;
        let mut alive = Vec::new();
        let mut covered: Vec<String> = Vec::new();
        for id in existing {
            match self
                .get_json::<AzSubscription>(&self.org_url(&format!("/hooks/subscriptions/{id}")))
                .await
            {
                Ok(sub) if sub.is_healthy(url) => {
                    covered.push(sub.event_type);
                    alive.push(id.clone());
                }
                // Nonaktif atau salah URL: hapus lalu dibuat ulang di bawah.
                Ok(_) => self.delete_webhooks(repo, std::slice::from_ref(id)).await?,
                Err(GitError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        for event in EVENTS {
            if covered.iter().any(|c| c == event) {
                continue;
            }
            let body = json!({
                "publisherId": "tfs",
                "eventType": event,
                "consumerId": "webHooks",
                "consumerActionId": "httpRequest",
                "publisherInputs": { "projectId": project, "repository": repo.external_id },
                "consumerInputs": { "url": url },
            });
            let resp = self
                .send(self.post(&self.org_url("/hooks/subscriptions")).json(&body))
                .await?;
            let sub: AzSubscription = decode(resp).await?;
            alive.push(sub.id);
        }
        Ok(alive)
    }

    /// 404 saat menghapus dianggap sukses (subscription sudah hilang).
    async fn delete_webhooks(&self, _repo: &RepoRef, ids: &[String]) -> Result<(), GitError> {
        for id in ids {
            let req = self.delete(&self.org_url(&format!("/hooks/subscriptions/{id}")));
            match self.send(req).await {
                Ok(_) | Err(GitError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    async fn webhooks_exist(
        &self,
        _repo: &RepoRef,
        ids: &[String],
        url: &str,
    ) -> Result<bool, GitError> {
        for id in ids {
            match self
                .get_json::<AzSubscription>(&self.org_url(&format!("/hooks/subscriptions/{id}")))
                .await
            {
                Ok(sub) if sub.is_healthy(url) => {}
                // Nonaktif atau URL lama sama saja dengan hilang.
                Ok(_) | Err(GitError::NotFound) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    async fn get_pr(&self, repo: &RepoRef, number: i64) -> Result<PullRequest, GitError> {
        let pull: AzPull = self
            .get_json(&self.repo_url(repo, &format!("/pullrequests/{number}"))?)
            .await?;
        let iteration = self
            .iterations(repo, number)
            .await?
            .into_iter()
            .max_by_key(|i| i.id)
            .ok_or_else(|| GitError::Decode("pull request has no iterations".into()))?;
        Ok(PullRequest {
            number: pull.pull_request_id,
            title: pull.title,
            description: pull.description.unwrap_or_default(),
            head_sha: pull.last_merge_source_commit.commit_id,
            base_sha: iteration.common_ref_commit.commit_id,
            is_draft: pull.is_draft,
            source_ref: pull.source_ref_name,
        })
    }

    /// Memakai iterasi yang `sourceRefCommit`-nya = `pr.head_sha` (fallback: iterasi terbaru) dan
    /// mengambil isi file di commit milik iterasi itu, supaya daftar perubahan dan isi file
    /// konsisten walau ada push di antara `get_pr` dan `pr_diff`.
    async fn pr_diff(&self, repo: &RepoRef, pr: &PullRequest) -> Result<Vec<FileDiff>, GitError> {
        let mut iterations = self.iterations(repo, pr.number).await?;
        iterations.sort_by_key(|i| i.id);
        let iteration = iterations
            .iter()
            .rfind(|i| i.source_ref_commit.commit_id == pr.head_sha)
            .or(iterations.last())
            .ok_or_else(|| GitError::Decode("pull request has no iterations".into()))?;
        let url = self.repo_url(
            repo,
            &format!(
                "/pullRequests/{}/iterations/{}/changes",
                pr.number, iteration.id
            ),
        )?;
        let changes = self.get_changes(&url, &[("$compareTo", "0")]).await?;
        let base_sha = &iteration.common_ref_commit.commit_id;
        let head_sha = &iteration.source_ref_commit.commit_id;
        self.with_patches(repo, base_sha, head_sha, changes).await
    }

    async fn diff_between(
        &self,
        repo: &RepoRef,
        base_sha: &str,
        head_sha: &str,
    ) -> Result<Vec<FileDiff>, GitError> {
        let url = self.repo_url(repo, "/diffs/commits")?;
        let params = [
            ("baseVersion", base_sha),
            ("baseVersionType", "commit"),
            ("targetVersion", head_sha),
            ("targetVersionType", "commit"),
        ];
        let changes = self.get_changes(&url, &params).await?;
        self.with_patches(repo, base_sha, head_sha, changes).await
    }

    /// Satu thread per komentar inline (path diberi `/` di depan, status active), lalu satu
    /// thread ringkasan tanpa `threadContext`, created closed so it never blocks the merge.
    /// Ids come from each created thread and its first comment.
    async fn post_review(
        &self,
        repo: &RepoRef,
        pr: &PullRequest,
        comments: &[InlineComment],
        summary: &str,
    ) -> Result<Vec<PostedComment>, GitError> {
        let mut posted = Vec::with_capacity(comments.len());
        for (index, c) in comments.iter().enumerate() {
            let (start_line, end_offset) = match c.start_line.filter(|&s| s < c.line) {
                Some(start) => (start, c.end_offset.filter(|&o| o >= 1).unwrap_or(1)),
                None => (c.line, 1),
            };
            let context = json!({
                "filePath": format!("/{}", normalize_path(&c.path)),
                "rightFileStart": { "line": start_line, "offset": 1 },
                "rightFileEnd": { "line": c.line, "offset": end_offset },
            });
            let resp = self
                .post_thread(
                    repo,
                    pr.number,
                    &thread_body(&c.body, Some(context), THREAD_ACTIVE),
                )
                .await?;
            // The thread is already on the PR: an unreadable response must not fail the review,
            // or the retry would post every thread again. Unknown ids stay empty.
            let created: Result<AzCreatedThread, GitError> = decode(resp).await;
            let comment_id = created
                .as_ref()
                .ok()
                .and_then(|t| t.comments.first())
                .map(|c| c.id.to_string());
            match &created {
                Err(err) => tracing::warn!(error = %err, "azure created thread not decoded"),
                Ok(_) if comment_id.is_none() => {
                    tracing::warn!("azure created thread has no comment")
                }
                Ok(_) => {}
            }
            posted.push(PostedComment {
                index,
                thread_id: created.ok().map(|t| t.id.to_string()),
                comment_id: comment_id.unwrap_or_default(),
            });
        }
        self.post_thread(repo, pr.number, &thread_body(summary, None, THREAD_CLOSED))
            .await?;
        Ok(posted)
    }

    /// `commentType` 1 = text.
    async fn reply_in_thread(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        thread: &ThreadRef,
        body: &str,
    ) -> Result<String, GitError> {
        let url = self.thread_url(repo, pr_number, thread, "/comments")?;
        let body = json!({
            "content": body,
            "parentCommentId": numeric_id(&thread.root_comment_id)?,
            "commentType": 1,
        });
        let created: AzId = decode(self.send(self.post(&url).json(&body)).await?).await?;
        Ok(created.id.to_string())
    }

    async fn set_thread_status(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        thread: &ThreadRef,
        status: ThreadStatus,
    ) -> Result<(), GitError> {
        let url = self.thread_url(repo, pr_number, thread, "")?;
        let status = match status {
            ThreadStatus::Active => "active",
            ThreadStatus::Fixed => "fixed",
            // The Azure PR UI no longer offers "By design" and shows `byDesign` as Unknown.
            ThreadStatus::WontFix | ThreadStatus::ByDesign => "wontFix",
        };
        self.send(self.patch(&url).json(&json!({ "status": status })))
            .await?;
        Ok(())
    }

    async fn get_thread(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        thread: &ThreadRef,
    ) -> Result<PrThread, GitError> {
        let thread: AzThread = self
            .get_json(&self.thread_url(repo, pr_number, thread, "")?)
            .await?;
        Ok(thread.into_thread())
    }

    /// A closed thread without `threadContext`: every `post_comment` is informational.
    async fn post_comment(
        &self,
        repo: &RepoRef,
        pr_number: i64,
        body: &str,
    ) -> Result<(), GitError> {
        self.post_thread(repo, pr_number, &thread_body(body, None, THREAD_CLOSED))
            .await?;
        Ok(())
    }

    /// Linked work items (first 10); stories among them plus the `Hierarchy-Reverse` parent of
    /// every other item (one level, at most 3 stories in link order); PRD files linked from
    /// each story's description (at most 3, each fetched once). The linked-items call and a
    /// 401/403 on a work-items batch fail the method; any other failure skips that item or file.
    async fn pr_requirements(
        &self,
        repo: &RepoRef,
        pr: &PullRequest,
        changed_paths: &[String],
    ) -> Result<RequirementSet, GitError> {
        let refs: AzWorkItemRefs = self
            .get_json(&self.repo_url(repo, &format!("/pullRequests/{}/workitems", pr.number))?)
            .await?;
        let ids: Vec<i64> = refs
            .value
            .iter()
            .filter_map(|r| r.id.parse().ok())
            .take(MAX_LINKED)
            .collect();
        let mut items = match self.work_items(&ids).await {
            Ok(items) => items,
            Err(e) if is_auth_error(&e) => return Err(e),
            Err(error) => {
                tracing::debug!(%error, "azure linked work items skipped");
                Vec::new()
            }
        };
        items.sort_by_key(|i| ids.iter().position(|id| *id == i.id));

        let mut set = RequirementSet::default();
        let mut story_ids: Vec<i64> = Vec::new();
        for item in &items {
            let story = if item.is_story() {
                Some(item.id)
            } else {
                set.linked.push(self.work_item_doc(item));
                item.parent().filter(|p| !ids.contains(p))
            };
            if let Some(id) = story.filter(|id| !story_ids.contains(id)) {
                story_ids.push(id);
            }
        }
        story_ids.truncate(MAX_STORIES);
        let parents: Vec<i64> = story_ids
            .iter()
            .copied()
            .filter(|id| !ids.contains(id))
            .collect();
        match self.work_items(&parents).await {
            Ok(found) => items.extend(found),
            Err(e) if is_auth_error(&e) => return Err(e),
            Err(error) => tracing::debug!(%error, "azure parent work items skipped"),
        }

        let mut fetched: HashMap<PrdFile, Option<RequirementDoc>> = HashMap::new();
        for id in story_ids {
            let Some(story) = items.iter().find(|i| i.id == id) else {
                continue;
            };
            let mut targets: Vec<PrdFile> = Vec::new();
            for link in extract_urls(story.field("System.Description")) {
                let Some(target) = self.prd_target(&link, repo, pr, changed_paths) else {
                    continue;
                };
                if targets.contains(&target) {
                    continue;
                }
                if targets.len() == MAX_FILES {
                    break;
                }
                if !fetched.contains_key(&target) {
                    let doc = self.prd_file(&target, &link).await;
                    fetched.insert(target.clone(), doc);
                }
                targets.push(target);
            }
            set.stories.push(RequirementStory {
                key: format!("azure:{id}"),
                doc: self.work_item_doc(story),
                files: targets
                    .iter()
                    .filter_map(|t| fetched.get(t).cloned().flatten())
                    .collect(),
            });
        }
        Ok(set)
    }

    /// Fetches the head commit by SHA; servers that refuse a bare SHA get the source branch.
    fn clone_spec(&self, repo: &RepoRef, pr: &PullRequest) -> Option<CloneSpec> {
        let project = repo.project.as_deref()?;
        let url = git_url(
            &self.base_url,
            &[&self.organization, project, "_git", &repo.name],
        )?;
        Some(CloneSpec {
            url,
            refspec: pr.head_sha.clone(),
            fallback_refspec: pr.source_ref.clone(),
            expected_sha: pr.head_sha.clone(),
            auth_header: basic_auth_header("", &self.token),
        })
    }
}
