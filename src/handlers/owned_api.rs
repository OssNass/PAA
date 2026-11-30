use axum::{Json, http::StatusCode};
use diesel::PgConnection;
use serde::Serialize;

use crate::{
    db::{DbPool, run_db},
    error::ApiError,
    tsid::Tsid,
};

pub(crate) struct OwnedApi {
    pool: DbPool,
    user_id: Tsid,
}

impl OwnedApi {
    pub(crate) fn new(pool: DbPool, user_id: Tsid) -> Self {
        Self { pool, user_id }
    }

    pub(crate) async fn list<T, F>(&self, query: F) -> Result<Json<Vec<T>>, ApiError>
    where
        T: Serialize + Send + 'static,
        F: FnOnce(&mut PgConnection, Tsid) -> Result<Vec<T>, ApiError> + Send + 'static,
    {
        let rows = run_db(self.pool.clone(), {
            let user_id = self.user_id;
            move |connection| query(connection, user_id)
        })
        .await?;
        Ok(Json(rows))
    }

    pub(crate) async fn get<T, F>(&self, id: Tsid, query: F) -> Result<Json<T>, ApiError>
    where
        T: Serialize + Send + 'static,
        F: FnOnce(&mut PgConnection, Tsid, Tsid) -> Result<T, ApiError> + Send + 'static,
    {
        let record = run_db(self.pool.clone(), {
            let user_id = self.user_id;
            move |connection| query(connection, id, user_id)
        })
        .await?;
        Ok(Json(record))
    }

    pub(crate) async fn create<T, F>(&self, insert: F) -> Result<(StatusCode, Json<T>), ApiError>
    where
        T: Serialize + Send + 'static,
        F: FnOnce(&mut PgConnection, Tsid) -> Result<T, ApiError> + Send + 'static,
    {
        let record = run_db(self.pool.clone(), {
            let user_id = self.user_id;
            move |connection| insert(connection, user_id)
        })
        .await?;
        Ok((StatusCode::CREATED, Json(record)))
    }
}
