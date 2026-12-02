use adus_core::types::ConnectionKind;
use adus_db::{connections, requirement_briefs};
use sqlx::PgPool;

async fn conn(pool: &PgPool, name: &str) -> uuid::Uuid {
    connections::insert(
        pool,
        ConnectionKind::Github,
        name,
        "acme",
        "enc",
        "1234",
        "octocat",
    )
    .await
    .unwrap()
    .id
}

#[sqlx::test(migrations = "../../migrations")]
async fn insert_then_get_and_conflict_keeps_first(pool: PgPool) {
    let c = conn(&pool, "c1").await;
    let other = conn(&pool, "c2").await;
    requirement_briefs::insert(&pool, c, "abc", "b1", "m")
        .await
        .unwrap();
    requirement_briefs::insert(&pool, c, "abc", "b2", "m")
        .await
        .unwrap();
    assert_eq!(
        requirement_briefs::get(&pool, c, "abc")
            .await
            .unwrap()
            .as_deref(),
        Some("b1")
    );
    assert_eq!(
        requirement_briefs::get(&pool, other, "abc").await.unwrap(),
        None
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn deleting_connection_removes_briefs(pool: PgPool) {
    let c = conn(&pool, "c1").await;
    requirement_briefs::insert(&pool, c, "abc", "b1", "m")
        .await
        .unwrap();
    sqlx::query("DELETE FROM connections WHERE id = $1")
        .bind(c)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        requirement_briefs::get(&pool, c, "abc").await.unwrap(),
        None
    );
}
