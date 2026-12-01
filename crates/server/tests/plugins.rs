mod common;

use std::time::Duration;

use adus_plugins::{
    backend::{Canned, CodeIndexBackend},
    registry::PluginRegistry,
};
use axum::{Router, http::StatusCode};
use common::{Reply, app, app_with_plugins, cookie_pair, get, json_req, post_json, send};
use serde_json::{Value, json};
use sqlx::PgPool;

const PASSWORD: &str = "correct horse";

async fn setup_admin(app: &Router) -> String {
    let body = json!({ "email": "admin@example.com", "password": PASSWORD });
    let reply = send(app, post_json("/api/v1/auth/setup", &body, None)).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    cookie_pair(&reply)
}

async fn login_as_user(app: &Router, admin: &str) -> String {
    let body = json!({ "email": "u@example.com", "password": PASSWORD, "role": "user" });
    let created = send(app, post_json("/api/v1/users", &body, Some(admin))).await;
    assert_eq!(created.status, StatusCode::CREATED);
    let login = json!({ "email": "u@example.com", "password": PASSWORD });
    cookie_pair(&send(app, post_json("/api/v1/auth/login", &login, None)).await)
}

async fn put(app: &Router, uri: &str, body: &Value, cookie: &str) -> Reply {
    send(app, json_req("PUT", uri, body, Some(cookie))).await
}

fn fake_registry() -> PluginRegistry {
    PluginRegistry::with_fake_installer(
        vec![Ok(CodeIndexBackend::Canned(Canned::default()))],
        Duration::from_millis(50),
    )
}

#[sqlx::test(migrations = "../../migrations")]
async fn plugins_are_admin_only(pool: PgPool) {
    let app = app(pool).await;
    let admin = setup_admin(&app).await;
    let user = login_as_user(&app, &admin).await;
    let body = json!({ "enabled": true });
    assert_eq!(
        send(&app, get("/api/v1/plugins", Some(&user))).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        put(&app, "/api/v1/plugins/codegraph", &body, &user)
            .await
            .status,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn lists_codegraph_off_and_not_installed(pool: PgPool) {
    let app = app(pool).await;
    let admin = setup_admin(&app).await;
    let reply = send(&app, get("/api/v1/plugins", Some(&admin))).await;
    assert_eq!(reply.status, StatusCode::OK);
    let plugins = reply.body.as_array().unwrap();
    assert_eq!(plugins.len(), 1);
    let codegraph = &plugins[0];
    assert_eq!(codegraph["id"], "codegraph");
    assert_eq!(codegraph["name"], "codegraph");
    assert_eq!(codegraph["enabled"], false);
    assert_eq!(codegraph["status"], "not_installed");
    assert_eq!(codegraph["version"], Value::Null);
    assert_eq!(codegraph["error"], Value::Null);
}

#[sqlx::test(migrations = "../../migrations")]
async fn enabling_starts_the_install_and_disabling_keeps_the_status(pool: PgPool) {
    let registry = fake_registry();
    let app = app_with_plugins(pool, registry.clone()).await;
    let admin = setup_admin(&app).await;

    let on = put(
        &app,
        "/api/v1/plugins/codegraph",
        &json!({ "enabled": true }),
        &admin,
    )
    .await;
    assert_eq!(on.status, StatusCode::OK, "{}", on.body);
    assert_eq!(on.body["enabled"], true);
    let status = on.body["status"].as_str().unwrap();
    assert!(["installing", "ready"].contains(&status), "{status}");

    let mut ready = Value::Null;
    for _ in 0..100 {
        let listed = send(&app, get("/api/v1/plugins", Some(&admin))).await;
        if listed.body[0]["status"] == "ready" {
            ready = listed.body[0].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(ready["status"], "ready", "the install never finished");
    assert!(ready["version"].is_string());
    assert_eq!(registry.install_attempts(), 1);

    let off = put(
        &app,
        "/api/v1/plugins/codegraph",
        &json!({ "enabled": false }),
        &admin,
    )
    .await;
    assert_eq!(off.body["enabled"], false);
    assert_eq!(off.body["status"], "ready");
    assert_eq!(registry.install_attempts(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn unknown_plugin_and_bad_body_are_rejected(pool: PgPool) {
    let app = app(pool).await;
    let admin = setup_admin(&app).await;

    let unknown = put(
        &app,
        "/api/v1/plugins/nope",
        &json!({ "enabled": true }),
        &admin,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.body["error"]["code"], "not_found");

    let bad = put(
        &app,
        "/api/v1/plugins/codegraph",
        &json!({ "enabled": "yes" }),
        &admin,
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
}
