use std::collections::HashMap;

use crate::tsid::Tsid;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{auth::AuthUser, error::ApiError, schema::categories, state::AppState};

use super::owned_api::OwnedApi;

const MAX_ICON_BYTES: usize = 512 * 1024;

#[derive(Queryable, Selectable, Identifiable, Serialize, ToSchema)]
#[diesel(table_name = categories)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct Category {
    #[schema(value_type = String, example = "1234567890123")]
    id: Tsid,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    user_id: Tsid,
    name: String,
    icon_base64: Option<String>,
    #[schema(value_type = Option<String>, example = json!(null))]
    parent_id: Option<Tsid>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct CreateCategory {
    name: String,
    icon_base64: Option<String>,
    #[schema(value_type = Option<String>, example = json!(null))]
    parent_id: Option<Tsid>,
}

#[derive(Insertable)]
#[diesel(table_name = categories)]
struct NewCategory {
    user_id: Tsid,
    name: String,
    icon_base64: Option<String>,
    parent_id: Option<Tsid>,
}

#[derive(AsChangeset)]
#[diesel(table_name = categories)]
struct CategoryChangeset {
    name: String,
    icon_base64: Option<Option<String>>,
    parent_id: Option<Option<Tsid>>,
}

fn is_supported_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
        || (bytes.len() >= 6
            && bytes[0..4] == [0, 0, 1, 0]
            && u16::from_le_bytes([bytes[4], bytes[5]]) > 0)
}

pub(super) fn validate_icon(icon: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(icon) = icon else {
        return Ok(None);
    };
    let bytes = STANDARD
        .decode(&icon)
        .map_err(|_| ApiError::bad_request("icon_base64 must contain valid base64 data"))?;
    if bytes.len() > MAX_ICON_BYTES {
        return Err(ApiError::bad_request(
            "icons must be no larger than 512 KiB",
        ));
    }
    if !is_supported_image(&bytes) {
        return Err(ApiError::bad_request(
            "icon_base64 must encode a PNG, JPEG, GIF, WebP, or ICO image",
        ));
    }
    Ok(Some(icon))
}

#[utoipa::path(
    get,
    path = "/categories",
    responses(
        (status = 200, description = "Categories including their parent IDs", body = [Category]),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Categories"
)]
pub(crate) async fn list_categories(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<Category>>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .list(|connection, user_id| {
            categories::table
                .filter(categories::user_id.eq(user_id))
                .order((
                    categories::parent_id.asc().nulls_first(),
                    categories::name.asc(),
                ))
                .select(Category::as_select())
                .load(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    post,
    path = "/categories",
    request_body = CreateCategory,
    responses(
        (status = 201, description = "Category created", body = Category),
        (status = 400, description = "Invalid name or icon"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Parent category not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Categories"
)]
pub(crate) async fn create_category(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<CreateCategory>,
) -> Result<(StatusCode, Json<Category>), ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let icon_base64 = validate_icon(input.icon_base64)?;
    let parent_id = input.parent_id;

    OwnedApi::new(state.pool, user.user_id)
        .create(move |connection, user_id| {
            if let Some(parent_id) = parent_id {
                let parent_exists = categories::table
                    .find(parent_id)
                    .filter(categories::user_id.eq(user_id))
                    .select(categories::id)
                    .first::<Tsid>(connection)
                    .optional()
                    .map_err(ApiError::from_database)?
                    .is_some();
                if !parent_exists {
                    return Err(ApiError::not_found("parent category not found"));
                }
            }

            let new_category = NewCategory {
                user_id,
                name,
                icon_base64,
                parent_id,
            };
            diesel::insert_into(categories::table)
                .values(&new_category)
                .returning(Category::as_returning())
                .get_result(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    put,
    path = "/categories/{id}",
    params(("id" = String, Path, description = "Category TSID")),
    request_body = CreateCategory,
    responses(
        (status = 200, description = "Category updated", body = Category),
        (status = 400, description = "Invalid name or icon"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Category or parent category not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Categories"
)]
pub(crate) async fn update_category(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
    Json(input): Json<CreateCategory>,
) -> Result<Json<Category>, ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let icon_base64 = validate_icon(input.icon_base64)?;
    let parent_id = input.parent_id;
    if parent_id == Some(id) {
        return Err(ApiError::bad_request("a category cannot be its own parent"));
    }
    let changes = CategoryChangeset {
        name,
        icon_base64: Some(icon_base64),
        parent_id: Some(parent_id),
    };
    let category = crate::db::run_db(state.pool, move |connection| {
        connection.transaction(|connection| {
            let existing = categories::table
                .find(id)
                .filter(categories::user_id.eq(user.user_id))
                .select(categories::id)
                .first::<Tsid>(connection)
                .optional()
                .map_err(ApiError::from_database)?;
            if existing.is_none() {
                return Err(ApiError::not_found("category not found"));
            }
            if let Some(parent_id) = parent_id {
                let parents = categories::table
                    .filter(categories::user_id.eq(user.user_id))
                    .select((categories::id, categories::parent_id))
                    .load::<(Tsid, Option<Tsid>)>(connection)
                    .map_err(ApiError::from_database)?
                    .into_iter()
                    .collect::<HashMap<_, _>>();
                if !parents.contains_key(&parent_id) {
                    return Err(ApiError::not_found("parent category not found"));
                }
                let mut ancestor = Some(parent_id);
                let mut visited = std::collections::HashSet::new();
                while let Some(ancestor_id) = ancestor {
                    if ancestor_id == id || !visited.insert(ancestor_id) {
                        return Err(ApiError::bad_request(
                            "category hierarchy cannot contain a cycle",
                        ));
                    }
                    ancestor = parents.get(&ancestor_id).copied().flatten();
                }
            }
            diesel::update(
                categories::table
                    .find(id)
                    .filter(categories::user_id.eq(user.user_id)),
            )
            .set(&changes)
            .returning(Category::as_returning())
            .get_result(connection)
            .map_err(ApiError::from_database)
        })
    })
    .await?;
    Ok(Json(category))
}

#[utoipa::path(
    get,
    path = "/categories/{id}",
    params(("id" = String, Path, description = "Category TSID")),
    responses(
        (status = 200, description = "Category details", body = Category),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Category not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Categories"
)]
pub(crate) async fn get_category(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
) -> Result<Json<Category>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .get(id, |connection, id, user_id| {
            categories::table
                .find(id)
                .filter(categories::user_id.eq(user_id))
                .select(Category::as_select())
                .first(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::is_supported_image;

    #[test]
    fn accepts_png_and_ico_signatures() {
        assert!(is_supported_image(b"\x89PNG\r\n\x1a\n"));
        assert!(is_supported_image(&[0, 0, 1, 0, 1, 0]));
    }

    #[test]
    fn rejects_invalid_ico_signatures() {
        assert!(!is_supported_image(&[0, 0, 1, 0, 0, 0]));
        assert!(!is_supported_image(&[0, 0, 2, 0, 1, 0]));
    }
}
