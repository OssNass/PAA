use diesel::{
    pg::PgConnection,
    prelude::*,
    r2d2::{ConnectionManager, Pool},
    sql_types::BigInt,
};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};

use crate::error::ApiError;
use crate::tsid::Tsid;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!();

pub type DbPool = Pool<ConnectionManager<PgConnection>>;

#[derive(QueryableByName)]
struct GeneratedTsid {
    #[diesel(sql_type = BigInt)]
    id: Tsid,
}

pub fn connect(database_url: String) -> Result<DbPool, Box<dyn std::error::Error + Send + Sync>> {
    let manager = ConnectionManager::<PgConnection>::new(database_url);
    let pool = Pool::builder().build(manager)?;
    pool.get()?.run_pending_migrations(MIGRATIONS)?;
    Ok(pool)
}

pub(crate) fn generate_tsid(connection: &mut PgConnection) -> Result<Tsid, ApiError> {
    diesel::sql_query("SELECT tsid_id() AS id")
        .get_result::<GeneratedTsid>(connection)
        .map(|row| row.id)
        .map_err(ApiError::from_database)
}

pub(crate) async fn run_db<T, F>(pool: DbPool, operation: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&mut PgConnection) -> Result<T, ApiError> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut connection = pool.get().map_err(|error| {
            tracing::error!(?error, "could not get a database connection");
            ApiError::internal()
        })?;
        operation(&mut connection)
    })
    .await
    .map_err(|error| {
        tracing::error!(?error, "database worker failed");
        ApiError::internal()
    })?
}
