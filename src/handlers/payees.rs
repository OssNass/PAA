use crate::tsid::Tsid;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::owned_api::OwnedApi;
use crate::{
    auth::AuthUser,
    error::ApiError,
    schema::{categories, payees},
    state::AppState,
};

#[derive(Queryable, Selectable, Identifiable, Serialize, ToSchema)]
#[diesel(table_name = payees)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct Payee {
    #[schema(value_type = String, example = "1234567890123")]
    id: Tsid,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    user_id: Tsid,
    name: String,
    #[schema(value_type = Option<String>, example = json!(null))]
    last_associated_category_id: Option<Tsid>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct CreatePayee {
    name: String,
    #[schema(value_type = Option<String>, example = json!(null))]
    last_associated_category_id: Option<Tsid>,
}

#[derive(Insertable)]
#[diesel(table_name = payees)]
struct NewPayee {
    user_id: Tsid,
    name: String,
    last_associated_category_id: Option<Tsid>,
}

#[derive(AsChangeset)]
#[diesel(table_name = payees)]
struct PayeeChangeset {
    name: String,
    last_associated_category_id: Option<Option<Tsid>>,
}

#[utoipa::path(
    get,
    path = "/payees",
    responses(
        (status = 200, description = "Payees owned by the authenticated user", body = [Payee]),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Payees"
)]
pub(crate) async fn list_payees(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<Payee>>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .list(|connection, user_id| {
            payees::table
                .filter(payees::user_id.eq(user_id))
                .order(payees::name.asc())
                .select(Payee::as_select())
                .load(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    post,
    path = "/payees",
    request_body = CreatePayee,
    responses(
        (status = 201, description = "Payee created", body = Payee),
        (status = 400, description = "Invalid name"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Associated category not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Payees"
)]
pub(crate) async fn create_payee(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<CreatePayee>,
) -> Result<(StatusCode, Json<Payee>), ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }

    OwnedApi::new(state.pool, user.user_id)
        .create(move |connection, user_id| {
            if let Some(category_id) = input.last_associated_category_id {
                let category_exists = categories::table
                    .find(category_id)
                    .filter(categories::user_id.eq(user_id))
                    .select(categories::id)
                    .first::<Tsid>(connection)
                    .optional()
                    .map_err(ApiError::from_database)?
                    .is_some();
                if !category_exists {
                    return Err(ApiError::not_found("associated category not found"));
                }
            }
            let new_payee = NewPayee {
                user_id,
                name,
                last_associated_category_id: input.last_associated_category_id,
            };
            diesel::insert_into(payees::table)
                .values(&new_payee)
                .returning(Payee::as_returning())
                .get_result(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    put,
    path = "/payees/{id}",
    params(("id" = String, Path, description = "Payee TSID")),
    request_body = CreatePayee,
    responses(
        (status = 200, description = "Payee updated", body = Payee),
        (status = 400, description = "Invalid name"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Payee or associated category not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Payees"
)]
pub(crate) async fn update_payee(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
    Json(input): Json<CreatePayee>,
) -> Result<Json<Payee>, ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let category_id = input.last_associated_category_id;
    let changes = PayeeChangeset {
        name,
        last_associated_category_id: Some(category_id),
    };
    let payee = crate::db::run_db(state.pool, move |connection| {
        connection.transaction(|connection| {
            if let Some(category_id) = category_id {
                let category_exists = categories::table
                    .find(category_id)
                    .filter(categories::user_id.eq(user.user_id))
                    .select(categories::id)
                    .first::<Tsid>(connection)
                    .optional()
                    .map_err(ApiError::from_database)?
                    .is_some();
                if !category_exists {
                    return Err(ApiError::not_found("associated category not found"));
                }
            }
            diesel::update(
                payees::table
                    .find(id)
                    .filter(payees::user_id.eq(user.user_id)),
            )
            .set(&changes)
            .returning(Payee::as_returning())
            .get_result(connection)
            .map_err(ApiError::from_database)
        })
    })
    .await?;
    Ok(Json(payee))
}

#[utoipa::path(
    get,
    path = "/payees/{id}",
    params(("id" = String, Path, description = "Payee TSID")),
    responses(
        (status = 200, description = "Payee details", body = Payee),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Payee not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Payees"
)]
pub(crate) async fn get_payee(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
) -> Result<Json<Payee>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .get(id, |connection, id, user_id| {
            payees::table
                .find(id)
                .filter(payees::user_id.eq(user_id))
                .select(Payee::as_select())
                .first(connection)
                .map_err(ApiError::from_database)
        })
        .await
}
