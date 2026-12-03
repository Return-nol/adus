use adus_git::{
    FileStatus, GitError, GitProvider, GithubProvider, InlineComment, PostedComment, PullRequest,
    RepoRef, RequirementKind, ThreadRef, ThreadStatus,
};
use serde_json::{Value, json};
use wiremock::matchers::{
    body_json, body_partial_json, body_string_contains, header, method, path, query_param,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    let p = format!(
        "{}/../../tests/fixtures/github/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(p).unwrap()
}

fn json_body(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

fn provider(server: &MockServer) -> GithubProvider {
    GithubProvider::new(reqwest::Client::new(), server.uri(), "ghp_secret".into())
}

fn repo() -> RepoRef {
    RepoRef {
        external_id: "1".into(),
        owner: "octocat".into(),
        project: None,
        name: "alpha".into(),
    }
}

fn pr() -> PullRequest {
    PullRequest {
        number: 7,
        title: "t".into(),
        description: String::new(),
        head_sha: "headsha".into(),
        base_sha: "mergebase".into(),
        is_draft: false,
        source_ref: None,
    }
}

#[tokio::test]
async fn verify_returns_login() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", "Bearer ghp_secret"))
        .and(header("accept", "application/vnd.github+json"))
        .and(header("x-github-api-version", "2022-11-28"))
        .and(header("user-agent", "adus"))
        .respond_with(json_body("user.json"))
        .mount(&server)
        .await;

    let owner = provider(&server).verify().await.unwrap();
    assert_eq!(owner.id, "4242");
    assert_eq!(owner.login, "octocat");
    assert_eq!(owner.email.as_deref(), Some("octo@example.com"));
}

#[tokio::test]
async fn verify_401_is_unauthorized() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = provider(&server).verify().await.unwrap_err();
    assert_eq!(err, GitError::Unauthorized);
}

#[tokio::test]
async fn rate_limit_403_maps_to_rate_limited() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(403).insert_header("x-ratelimit-remaining", "0"))
        .mount(&server)
        .await;

    let err = provider(&server).verify().await.unwrap_err();
    assert_eq!(err, GitError::RateLimited);
}

#[tokio::test]
async fn plain_403_is_status_error_without_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;

    let err = provider(&server).verify().await.unwrap_err();
    assert_eq!(err, GitError::Status(403));
    assert!(!err.to_string().contains("ghp_secret"));
}

#[tokio::test]
async fn list_repos_follows_link_pagination() {
    let server = MockServer::start().await;
    // Koma literal di URL `next` (persis query yang dikirim `list_repos`) tidak boleh merusak parser.
    let next = format!(
        "<{0}/user/repos?per_page=100&affiliation=owner,collaborator,organization_member&page=2>; rel=\"next\", <{0}/user/repos?page=9>; rel=\"last\"",
        server.uri()
    );
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("page", "2"))
        .and(query_param(
            "affiliation",
            "owner,collaborator,organization_member",
        ))
        .respond_with(json_body("repos_page2.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("per_page", "100"))
        .and(query_param(
            "affiliation",
            "owner,collaborator,organization_member",
        ))
        .and(wiremock::matchers::query_param_is_missing("page"))
        .respond_with(json_body("repos_page1.json").insert_header("link", next.as_str()))
        .mount(&server)
        .await;

    let repos = provider(&server).list_repos().await.unwrap();
    assert_eq!(repos.len(), 2);
    assert_eq!(repos[0].r#ref.external_id, "1");
    assert_eq!(repos[0].r#ref.owner, "octocat");
    assert_eq!(repos[0].r#ref.name, "alpha");
    assert_eq!(repos[0].r#ref.project, None);
    assert_eq!(repos[0].default_branch.as_deref(), Some("main"));
    assert_eq!(repos[1].r#ref.owner, "acme");
    assert_eq!(repos[1].default_branch, None);
}

#[tokio::test]
async fn ensure_webhooks_recreates_missing_hook() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/hooks"))
        .and(body_json(json!({
            "name": "web",
            "active": true,
            "events": ["pull_request", "issue_comment", "pull_request_review_comment"],
            "config": { "url": "https://adus.example/hook", "content_type": "json", "secret": "s3" },
        })))
        .respond_with(json_body("hook_created.json"))
        .expect(1)
        .mount(&server)
        .await;

    let ids = provider(&server)
        .ensure_webhooks(&repo(), "https://adus.example/hook", "s3", &["55".into()])
        .await
        .unwrap();
    assert_eq!(ids, vec!["999".to_string()]);
}

fn hook(id: i64, url: &str, active: bool) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "id": id,
        "active": active,
        "config": { "url": url, "content_type": "json", "insecure_ssl": "0" },
    }))
}

#[tokio::test]
async fn ensure_webhooks_keeps_existing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(hook(55, "https://adus.example/hook", true))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/hooks"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    let ids = provider(&server)
        .ensure_webhooks(&repo(), "https://adus.example/hook", "s3", &["55".into()])
        .await
        .unwrap();
    assert_eq!(ids, vec!["55".to_string()]);
}

#[tokio::test]
async fn ensure_webhooks_patches_hook_with_old_url() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(hook(55, "https://old.example/hook", true))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .and(body_json(json!({
            "config": { "url": "https://adus.example/hook", "content_type": "json", "secret": "s3" },
            "events": ["pull_request", "issue_comment", "pull_request_review_comment"],
            "active": true,
        })))
        .respond_with(hook(55, "https://adus.example/hook", true))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    let ids = provider(&server)
        .ensure_webhooks(&repo(), "https://adus.example/hook", "s3", &["55".into()])
        .await
        .unwrap();
    assert_eq!(ids, vec!["55".to_string()]);
}

#[tokio::test]
async fn ensure_webhooks_patches_inactive_hook() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(hook(55, "https://adus.example/hook", false))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(hook(55, "https://adus.example/hook", true))
        .expect(1)
        .mount(&server)
        .await;

    let ids = provider(&server)
        .ensure_webhooks(&repo(), "https://adus.example/hook", "s3", &["55".into()])
        .await
        .unwrap();
    assert_eq!(ids, vec!["55".to_string()]);
}

#[tokio::test]
async fn webhooks_exist_false_when_one_missing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(hook(55, "https://adus.example/hook", true))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/56"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    let p = provider(&server);
    assert!(
        p.webhooks_exist(&repo(), &["55".to_string()], "https://adus.example/hook")
            .await
            .unwrap()
    );
    assert!(
        !p.webhooks_exist(
            &repo(),
            &["55".to_string(), "56".into()],
            "https://adus.example/hook"
        )
        .await
        .unwrap()
    );
    // URL publik berubah: hook lama tidak lagi dianggap ada.
    assert!(
        !p.webhooks_exist(&repo(), &["55".to_string()], "https://new.example/hook")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn delete_webhooks_treats_404_as_success() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/repos/octocat/alpha/hooks/1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/repos/octocat/alpha/hooks/2"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;

    provider(&server)
        .delete_webhooks(&repo(), &["1".into(), "2".into()])
        .await
        .unwrap();
}

#[tokio::test]
async fn get_pr_uses_merge_base_from_compare() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7"))
        .respond_with(json_body("pull.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/compare/basesha...headsha"))
        .respond_with(json_body("compare.json"))
        .mount(&server)
        .await;

    let got = provider(&server).get_pr(&repo(), 7).await.unwrap();
    assert_eq!(got.number, 7);
    assert_eq!(got.title, "Add feature");
    assert_eq!(got.description, "");
    assert_eq!(got.head_sha, "headsha");
    assert_eq!(got.base_sha, "mergebase");
    assert!(got.is_draft);
    assert_eq!(got.source_ref, None);
}

#[tokio::test]
async fn pr_diff_paginates_and_marks_binary_patch_none() {
    let server = MockServer::start().await;
    let next = format!(
        "<{}/repos/octocat/alpha/pulls/7/files?page=2>; rel=\"next\", <{}/x?page=9>; rel=\"last\"",
        server.uri(),
        server.uri()
    );
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7/files"))
        .and(query_param("page", "2"))
        .respond_with(json_body("pr_files_page2.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7/files"))
        .and(query_param("per_page", "100"))
        .respond_with(json_body("pr_files_page1.json").insert_header("link", next.as_str()))
        .mount(&server)
        .await;

    let files = provider(&server).pr_diff(&repo(), &pr()).await.unwrap();
    assert_eq!(files.len(), 4);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!(files[0].status, FileStatus::Modified);
    assert!(files[0].patch.is_some());
    assert_eq!(files[1].path, "logo.png");
    assert_eq!(files[1].status, FileStatus::Added);
    assert_eq!(files[1].patch, None);
    assert_eq!(files[2].path, "src/new_name.rs");
    assert_eq!(files[2].old_path.as_deref(), Some("src/old_name.rs"));
    assert_eq!(files[2].status, FileStatus::Renamed);
    assert_eq!(files[3].status, FileStatus::Deleted);
}

#[tokio::test]
async fn diff_between_reads_compare_files() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/compare/aaa...bbb"))
        .respond_with(json_body("compare.json"))
        .mount(&server)
        .await;

    let files = provider(&server)
        .diff_between(&repo(), "aaa", "bbb")
        .await
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "src/new.rs");
    assert_eq!(files[0].status, FileStatus::Added);
}

#[tokio::test]
async fn post_review_returns_comment_ids() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews"))
        .and(body_json(json!({
            "commit_id": "headsha",
            "event": "COMMENT",
            "body": "ringkasan",
            "comments": [
                { "path": "src/a.rs", "line": 12, "side": "RIGHT", "body": "perbaiki" },
                { "path": "src/b.rs", "line": 3, "side": "RIGHT", "body": "oke?" },
            ],
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 55 })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews/55/comments"))
        .and(query_param("per_page", "100"))
        .respond_with(json_body("review_comments_of_review.json"))
        .expect(1)
        .mount(&server)
        .await;

    let comments = vec![
        InlineComment {
            path: "src/a.rs".into(),
            start_line: None,
            line: 12,
            end_offset: None,
            body: "perbaiki".into(),
        },
        InlineComment {
            path: "src/b.rs".into(),
            start_line: None,
            line: 3,
            end_offset: None,
            body: "oke?".into(),
        },
    ];
    let posted = provider(&server)
        .post_review(&repo(), &pr(), &comments, "ringkasan")
        .await
        .unwrap();
    assert_eq!(
        posted,
        [
            PostedComment {
                index: 0,
                thread_id: None,
                comment_id: "101".into(),
            },
            PostedComment {
                index: 1,
                thread_id: None,
                comment_id: "102".into(),
            },
        ]
    );
}

#[tokio::test]
async fn post_review_sends_multiline_start_line_and_drops_invalid_start_line() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews"))
        .and(body_json(json!({
            "commit_id": "headsha",
            "event": "COMMENT",
            "body": "summary",
            "comments": [
                {
                    "path": "src/a.rs",
                    "start_line": 10,
                    "start_side": "RIGHT",
                    "line": 12,
                    "side": "RIGHT",
                    "body": "multi",
                },
                {
                    "path": "src/b.rs",
                    "line": 5,
                    "side": "RIGHT",
                    "body": "equal",
                },
                {
                    "path": "src/c.rs",
                    "line": 4,
                    "side": "RIGHT",
                    "body": "inverted",
                },
            ],
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 1 })))
        .expect(1)
        .mount(&server)
        .await;

    let comments = vec![
        InlineComment {
            path: "src/a.rs".into(),
            start_line: Some(10),
            line: 12,
            end_offset: Some(18),
            body: "multi".into(),
        },
        InlineComment {
            path: "src/b.rs".into(),
            start_line: Some(5),
            line: 5,
            end_offset: None,
            body: "equal".into(),
        },
        InlineComment {
            path: "src/c.rs".into(),
            start_line: Some(8),
            line: 4,
            end_offset: None,
            body: "inverted".into(),
        },
    ];
    // The review's comments cannot be read back (404): the posted review still succeeds,
    // one entry per comment without ids, so the job does not retry and post it twice.
    let posted = provider(&server)
        .post_review(&repo(), &pr(), &comments, "summary")
        .await
        .unwrap();
    assert_eq!(posted.len(), 3);
    assert!(posted.iter().all(|p| p.comment_id.is_empty()));
}

#[tokio::test]
async fn post_review_matches_duplicate_spots_by_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 55 })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews/55/comments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": 201, "path": "src/a.rs", "line": 4, "body": "second" },
            { "id": 202, "path": "src/a.rs", "line": 4, "body": "first" },
        ])))
        .mount(&server)
        .await;

    let at = |line, body: &str| InlineComment {
        path: "src/a.rs".into(),
        start_line: None,
        line,
        end_offset: None,
        body: body.into(),
    };
    let comments = [at(4, "first"), at(4, "second"), at(9, "not echoed")];
    let posted = provider(&server)
        .post_review(&repo(), &pr(), &comments, "summary")
        .await
        .unwrap();
    let ids: Vec<(usize, &str)> = posted
        .iter()
        .map(|p| (p.index, p.comment_id.as_str()))
        .collect();
    assert_eq!(ids, [(0, "202"), (1, "201"), (2, "")]);
}

#[tokio::test]
async fn post_review_without_comments_still_posts_summary() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/pulls/7/reviews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 1 })))
        .expect(1)
        .mount(&server)
        .await;

    let posted = provider(&server)
        .post_review(&repo(), &pr(), &[], "ringkasan")
        .await
        .unwrap();
    assert!(posted.is_empty());
}

#[tokio::test]
async fn post_comment_posts_to_issue_comments() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/issues/7/comments"))
        .and(body_json(json!({ "body": "halo" })))
        .respond_with(ResponseTemplate::new(201).set_body_json(Value::Null))
        .expect(1)
        .mount(&server)
        .await;

    provider(&server)
        .post_comment(&repo(), 7, "halo")
        .await
        .unwrap();
}

#[tokio::test]
async fn not_found_and_decode_errors() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/404"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;

    let p = provider(&server);
    assert_eq!(
        p.get_pr(&repo(), 404).await.unwrap_err(),
        GitError::NotFound
    );
    assert!(matches!(p.verify().await.unwrap_err(), GitError::Decode(_)));
}

#[tokio::test]
async fn pagination_accepts_unquoted_rel_and_next_after_other_rels() {
    let server = MockServer::start().await;
    let link = format!(
        "<{0}/user/repos?page=1>; rel=prev, <{0}/user/repos?page=2>; rel=next",
        server.uri()
    );
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("page", "2"))
        .respond_with(json_body("repos_page2.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(wiremock::matchers::query_param_is_missing("page"))
        .respond_with(json_body("repos_page1.json").insert_header("link", link.as_str()))
        .mount(&server)
        .await;

    let repos = provider(&server).list_repos().await.unwrap();
    assert_eq!(repos.len(), 2);
}

#[tokio::test]
async fn pagination_refuses_foreign_host() {
    let server = MockServer::start().await;
    let evil = MockServer::start().await;
    let link = format!("<{}/user/repos?page=2>; rel=\"next\"", evil.uri());
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(json_body("repos_page1.json").insert_header("link", link.as_str()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(0)
        .mount(&evil)
        .await;

    let err = provider(&server).list_repos().await.unwrap_err();
    assert_eq!(err, GitError::Http("unexpected pagination host".into()));
}

#[tokio::test]
async fn pagination_stops_at_page_cap() {
    let server = MockServer::start().await;
    let link = format!("<{}/user/repos?page=2>; rel=\"next\"", server.uri());
    // Setiap halaman menunjuk halaman berikutnya tanpa akhir; harus berhenti di 30 request.
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(json_body("repos_page1.json").insert_header("link", link.as_str()))
        .expect(30)
        .mount(&server)
        .await;

    let repos = provider(&server).list_repos().await.unwrap();
    assert_eq!(repos.len(), 30);
}

#[tokio::test]
async fn secondary_rate_limit_403_with_retry_after_is_rate_limited() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(403).insert_header("retry-after", "60"))
        .mount(&server)
        .await;

    let err = provider(&server).verify().await.unwrap_err();
    assert_eq!(err, GitError::RateLimited);
}

#[tokio::test]
async fn ensure_webhooks_returns_non_404_error_and_creates_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/hooks"))
        .respond_with(json_body("hook_created.json"))
        .expect(0)
        .mount(&server)
        .await;

    let err = provider(&server)
        .ensure_webhooks(&repo(), "https://adus.example/hook", "s3", &["55".into()])
        .await
        .unwrap_err();
    assert_eq!(err, GitError::Status(500));
}

#[tokio::test]
async fn ensure_webhooks_keeps_live_hook_and_drops_missing_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/55"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/hooks/56"))
        .respond_with(hook(56, "https://adus.example/hook", true))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/hooks"))
        .respond_with(json_body("hook_created.json"))
        .expect(0)
        .mount(&server)
        .await;

    let ids = provider(&server)
        .ensure_webhooks(
            &repo(),
            "https://adus.example/hook",
            "s3",
            &["55".into(), "56".into()],
        )
        .await
        .unwrap();
    assert_eq!(ids, vec!["56".to_string()]);
}

fn basic(user_pass: &str) -> String {
    use base64::Engine;
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(user_pass)
    )
}

#[test]
fn github_clone_spec_uses_pr_ref_and_x_access_token() {
    let p = GithubProvider::new(
        reqwest::Client::new(),
        "https://api.github.com".into(),
        "ghp_secret".into(),
    );
    let spec = p.clone_spec(&repo(), &pr()).unwrap();
    assert_eq!(spec.url, "https://github.com/octocat/alpha.git");
    assert_eq!(spec.refspec, "refs/pull/7/head");
    assert_eq!(spec.fallback_refspec, None);
    assert_eq!(spec.expected_sha, "headsha");
    assert_eq!(spec.auth_header, basic("x-access-token:ghp_secret"));
    assert!(!format!("{spec:?}").contains(&spec.auth_header));
}

#[test]
fn github_clone_spec_maps_ghes_and_test_servers_and_encodes_segments() {
    let ghes = GithubProvider::new(
        reqwest::Client::new(),
        "https://ghe.example.com/api/v3/".into(),
        "t".into(),
    );
    let spec = ghes.clone_spec(&repo(), &pr()).unwrap();
    assert_eq!(spec.url, "https://ghe.example.com/octocat/alpha.git");

    let local = GithubProvider::new(
        reqwest::Client::new(),
        "http://127.0.0.1:9999".into(),
        "t".into(),
    );
    let mut odd = repo();
    odd.name = "my repo#1".into();
    let spec = local.clone_spec(&odd, &pr()).unwrap();
    assert_eq!(spec.url, "http://127.0.0.1:9999/octocat/my%20repo%231.git");

    let mut empty = repo();
    empty.owner = String::new();
    assert!(local.clone_spec(&empty, &pr()).is_none());
    let mut dots = repo();
    dots.owner = "..".into();
    assert!(local.clone_spec(&dots, &pr()).is_none());
}

async fn mount_thread_endpoints(
    server: &MockServer,
    review: ResponseTemplate,
    issue: ResponseTemplate,
    reviews: ResponseTemplate,
) {
    for (p, resp) in [
        ("/repos/octocat/alpha/pulls/7/comments", review),
        ("/repos/octocat/alpha/issues/7/comments", issue),
        ("/repos/octocat/alpha/pulls/7/reviews", reviews),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .and(query_param("per_page", "100"))
            .respond_with(resp)
            .mount(server)
            .await;
    }
}

#[tokio::test]
async fn list_pr_threads_groups_review_comments_by_reply() {
    let server = MockServer::start().await;
    mount_thread_endpoints(
        &server,
        json_body("pr_review_comments.json"),
        json_body("pr_issue_comments.json"),
        json_body("pr_reviews.json"),
    )
    .await;

    let threads = provider(&server).list_pr_threads(&repo(), 7).await.unwrap();
    assert_eq!(threads.len(), 4);

    let a = threads
        .iter()
        .find(|t| t.path.as_deref() == Some("src/a.rs"))
        .unwrap();
    assert_eq!(
        a.id.as_deref(),
        Some("101"),
        "thread id = root review comment id"
    );
    assert_eq!(a.line, Some(12));
    assert_eq!(a.status, None);
    assert_eq!(
        a.url.as_deref(),
        Some("https://github.com/octocat/alpha/pull/7#discussion_r101")
    );
    let authors: Vec<&str> = a.comments.iter().map(|c| c.author.as_str()).collect();
    assert_eq!(authors, ["alice", "carol"]);
    assert_eq!(a.comments[1].body, "By design: the value is checked above.");
    assert!(!a.comments[0].by_adus);

    let b = threads
        .iter()
        .find(|t| t.path.as_deref() == Some("src/b.rs"))
        .unwrap();
    assert_eq!(b.line, None, "outdated comment has no line");

    let top: Vec<&str> = threads
        .iter()
        .filter(|t| t.path.is_none())
        .map(|t| t.comments[0].body.as_str())
        .collect();
    assert_eq!(top.len(), 2, "issue comment + one non-empty review body");
    assert!(
        threads
            .iter()
            .filter(|t| t.path.is_none())
            .all(|t| t.id.is_none())
    );
    assert!(top.contains(&"Looks fine overall."));
    assert!(top.contains(&"Please split this PR."));
}

#[tokio::test]
async fn list_pr_threads_skips_bot_users_and_flags_adus() {
    let server = MockServer::start().await;
    let empty = || ResponseTemplate::new(200).set_body_json(json!([]));
    let issue = json!([
        {
            "id": 1,
            "user": { "login": "dependabot[bot]", "type": "Bot" },
            "body": "Bumped a dependency.",
            "html_url": "https://github.com/octocat/alpha/pull/7#issuecomment-1"
        },
        {
            "id": 2,
            "user": { "login": "octocat", "type": "User" },
            "body": "<!-- adudu -->\n🤖 **Adudu** · **⚠️ Warning:** leak",
            "html_url": "javascript:alert(1)"
        }
    ]);
    mount_thread_endpoints(
        &server,
        empty(),
        ResponseTemplate::new(200).set_body_json(issue),
        empty(),
    )
    .await;

    let threads = provider(&server).list_pr_threads(&repo(), 7).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].comments[0].author, "octocat");
    assert!(threads[0].comments[0].by_adus);
    assert_eq!(threads[0].url, None, "only http(s) urls are kept");
}

#[tokio::test]
async fn list_pr_threads_401_is_unauthorized() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = provider(&server)
        .list_pr_threads(&repo(), 7)
        .await
        .unwrap_err();
    assert_eq!(err, GitError::Unauthorized);
}

fn thread_ref(root: &str) -> ThreadRef {
    ThreadRef {
        thread_id: root.into(),
        root_comment_id: root.into(),
    }
}

async fn mount_review_threads_query(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("reviewThreads"))
        .and(body_partial_json(json!({
            "variables": { "owner": "octocat", "name": "alpha", "number": 7 }
        })))
        .respond_with(json_body("review_threads_graphql.json"))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn reply_in_thread_posts_reply() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/repos/octocat/alpha/pulls/7/comments/101/replies"))
        .and(body_json(json!({ "body": "Thanks, noted." })))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_raw(fixture("reply_created.json"), "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let id = provider(&server)
        .reply_in_thread(&repo(), 7, &thread_ref("101"), "Thanks, noted.")
        .await
        .unwrap();
    assert_eq!(id, "103");
}

#[tokio::test]
async fn set_thread_status_resolves_via_graphql() {
    for (status, mutation) in [
        (ThreadStatus::Fixed, "{ resolveReviewThread("),
        (ThreadStatus::ByDesign, "{ resolveReviewThread("),
        (ThreadStatus::Active, "{ unresolveReviewThread("),
    ] {
        let server = MockServer::start().await;
        mount_review_threads_query(&server).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(mutation))
            .and(body_partial_json(
                json!({ "variables": { "id": "PRRT_x" } }),
            ))
            .respond_with(json_body("resolve_review_thread.json"))
            .expect(1)
            .mount(&server)
            .await;

        provider(&server)
            .set_thread_status(&repo(), 7, &thread_ref("101"), status)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn set_thread_status_unknown_thread_is_not_found() {
    let server = MockServer::start().await;
    mount_review_threads_query(&server).await;

    let err = provider(&server)
        .set_thread_status(&repo(), 7, &thread_ref("999"), ThreadStatus::Fixed)
        .await
        .unwrap_err();
    assert_eq!(err, GitError::NotFound);
}

#[tokio::test]
async fn set_thread_status_follows_cursor_and_maps_graphql_not_found() {
    let server = MockServer::start().await;
    let page1 = json!({ "data": { "repository": { "pullRequest": { "reviewThreads": {
        "nodes": [{ "id": "PRRT_y", "isResolved": false,
                    "comments": { "nodes": [{ "fullDatabaseId": "102" }] } }],
        "pageInfo": { "hasNextPage": true, "endCursor": "c1" }
    } } } } });
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_partial_json(json!({ "variables": { "after": null } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(page1))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_partial_json(json!({ "variables": { "after": "c1" } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": null,
            "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve to a PullRequest." }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let err = provider(&server)
        .set_thread_status(&repo(), 7, &thread_ref("101"), ThreadStatus::Fixed)
        .await
        .unwrap_err();
    assert_eq!(err, GitError::NotFound);
}

#[tokio::test]
async fn get_thread_collects_replies_and_resolution() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/alpha/pulls/7/comments"))
        .and(query_param("per_page", "100"))
        .respond_with(json_body("pr_review_comments.json"))
        .mount(&server)
        .await;
    mount_review_threads_query(&server).await;

    let thread = provider(&server)
        .get_thread(&repo(), 7, &thread_ref("101"))
        .await
        .unwrap();
    assert_eq!(thread.id.as_deref(), Some("101"));
    assert!(thread.resolved);
    assert_eq!(thread.path.as_deref(), Some("src/a.rs"));
    assert_eq!(thread.line, Some(12));
    let ids: Vec<&str> = thread.comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["101", "103"], "the unrelated thread 102 is left out");
}

fn acme_app() -> RepoRef {
    RepoRef {
        external_id: "9".into(),
        owner: "acme".into(),
        project: None,
        name: "app".into(),
    }
}

fn issue(number: i64, title: &str, body: &str, parent: Option<Value>) -> Value {
    json!({
        "number": number,
        "title": title,
        "body": body,
        "url": format!("https://github.com/acme/app/issues/{number}"),
        "repository": { "nameWithOwner": "acme/app" },
        "parent": parent,
    })
}

fn closing_issues(nodes: Vec<Value>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "data": { "repository": { "pullRequest": {
        "closingIssuesReferences": { "nodes": nodes }
    } } } }))
}

#[tokio::test]
async fn github_pr_requirements_follows_issue_to_parent_and_prd() {
    let server = MockServer::start().await;
    let parent_body = "Story.\nSee https://github.com/acme/docs/blob/main/prd/refund.md and \
        [the same](https://github.com/acme/docs/blob/main/prd/refund.md#L3), plus \
        https://github.com/ACME/app/blob/main/docs/PRD%20v2.md";
    let parent = issue(2, "Refunds", parent_body, None);
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(header("authorization", "Bearer ghp_secret"))
        .and(body_string_contains("closingIssuesReferences(first: 10)"))
        .and(body_partial_json(json!({
            "variables": { "owner": "acme", "name": "app", "number": 7 }
        })))
        .respond_with(closing_issues(vec![issue(
            5,
            "Refund API",
            "Task body",
            Some(parent),
        )]))
        .expect(1)
        .mount(&server)
        .await;
    let prd = "# Refund PRD\nRefunds within 7 days.\n";
    Mock::given(method("GET"))
        .and(path("/repos/acme/docs/contents/prd/refund.md"))
        .and(query_param("ref", "main"))
        .and(header("accept", "application/vnd.github.raw"))
        .and(header("authorization", "Bearer ghp_secret"))
        .respond_with(ResponseTemplate::new(200).set_body_string(prd))
        .expect(1)
        .mount(&server)
        .await;
    // Changed in this PR, so read at the PR head; the path segment with a space is encoded.
    Mock::given(method("GET"))
        .and(path("/repos/acme/app/contents/docs/PRD%20v2.md"))
        .and(query_param("ref", "headsha"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v2"))
        .expect(1)
        .mount(&server)
        .await;

    let set = provider(&server)
        .pr_requirements(&acme_app(), &pr(), &["docs/PRD v2.md".into()])
        .await
        .unwrap();
    assert_eq!(set.linked.len(), 1);
    assert_eq!(set.linked[0].kind, RequirementKind::Issue);
    assert_eq!(set.linked[0].text, "Refund API\n\nTask body");
    assert_eq!(set.stories.len(), 1);
    let story = &set.stories[0];
    assert_eq!(story.key, "github:acme/app#2");
    assert_eq!(story.doc.text, format!("Refunds\n\n{parent_body}"));
    assert_eq!(
        story.doc.url.as_deref(),
        Some("https://github.com/acme/app/issues/2")
    );
    let files: Vec<(&str, &str)> = story
        .files
        .iter()
        .map(|f| (f.title.as_str(), f.text.as_str()))
        .collect();
    assert_eq!(files, [("prd/refund.md", prd), ("docs/PRD v2.md", "v2")]);
    assert_eq!(story.files[0].kind, RequirementKind::File);
}

#[tokio::test]
async fn github_requirement_links_stay_on_owner() {
    let server = MockServer::start().await;
    let body = "https://github.com/other/docs/blob/main/x.md \
        https://evil.example/acme/docs/blob/main/x.md";
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(closing_issues(vec![issue(5, "Story", body, None)]))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("leak"))
        .expect(0)
        .mount(&server)
        .await;

    let set = provider(&server)
        .pr_requirements(&acme_app(), &pr(), &[])
        .await
        .unwrap();
    assert_eq!(set.stories.len(), 1);
    assert!(set.stories[0].files.is_empty());
}

#[tokio::test]
async fn github_requirements_retry_without_parent_on_old_ghes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("parent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{ "message": "Field 'parent' doesn't exist on type 'Issue'" }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(closing_issues(vec![issue(5, "Story", "Body", None)]))
        .expect(1)
        .mount(&server)
        .await;

    let set = provider(&server)
        .pr_requirements(&acme_app(), &pr(), &[])
        .await
        .unwrap();
    assert!(set.linked.is_empty());
    let keys: Vec<&str> = set.stories.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["github:acme/app#5"]);
    assert_eq!(set.stories[0].doc.text, "Story\n\nBody");
}

#[tokio::test]
async fn github_requirements_skip_inaccessible_parent() {
    let server = MockServer::start().await;
    let parent = issue(
        2,
        "Refunds",
        "https://github.com/acme/docs/blob/main/prd/refund.md",
        None,
    );
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "repository": { "pullRequest": { "closingIssuesReferences": { "nodes": [
                issue(5, "Task A", "A", None),
                issue(6, "Task B", "B", Some(parent)),
            ] } } } },
            "errors": [{
                "type": "FORBIDDEN",
                "message": "Resource not accessible by personal access token",
                "path": ["repository", "pullRequest", "closingIssuesReferences", "nodes", 0, "parent"]
            }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/docs/contents/prd/refund.md"))
        .respond_with(ResponseTemplate::new(200).set_body_string("prd"))
        .expect(1)
        .mount(&server)
        .await;

    let set = provider(&server)
        .pr_requirements(&acme_app(), &pr(), &[])
        .await
        .unwrap();
    let keys: Vec<&str> = set.stories.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["github:acme/app#5", "github:acme/app#2"]);
    assert_eq!(set.stories[1].files[0].text, "prd");
    let linked: Vec<&str> = set.linked.iter().map(|d| d.title.as_str()).collect();
    assert_eq!(linked, ["Task B"]);
}

#[tokio::test]
async fn github_requirements_forbidden_without_data_is_err() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": null,
            "errors": [{ "type": "FORBIDDEN", "message": "Resource not accessible" }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let err = provider(&server)
        .pr_requirements(&acme_app(), &pr(), &[])
        .await
        .unwrap_err();
    assert_eq!(err, GitError::Status(403));
}
