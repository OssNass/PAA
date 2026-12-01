use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use diesel::prelude::*;
use hmac::{Hmac, Mac};
use openidconnect::{
    AuthorizationCode, CsrfToken, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier,
    Scope, TokenResponse, core::CoreAuthenticationFlow,
};
use rand::{RngCore, rngs::OsRng as TokenRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::{IntoParams, ToSchema};

use crate::{
    db::run_db,
    error::ApiError,
    schema::{app_users, auth_sessions, oidc_login_states},
    state::{AppState, AuthConfig},
    tsid::Tsid,
};

const OIDC_STATE_LIFETIME_MINUTES: i64 = 10;
const JWT_ISSUER: &str = "paa";
const JWT_AUDIENCE: &str = "paa-api";

#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub user_id: Tsid,
    pub session_id: Tsid,
}

#[derive(Insertable)]
#[diesel(table_name = app_users)]
struct NewUser {
    full_name: Option<String>,
    email: Option<String>,
    password_hash: Option<String>,
    oidc_issuer: Option<String>,
    oidc_subject: Option<String>,
}

#[derive(Insertable)]
#[diesel(table_name = auth_sessions)]
struct NewSession {
    user_id: Tsid,
    refresh_token_hash: Vec<u8>,
    device_name: Option<String>,
    expires_at: DateTime<Utc>,
}

#[derive(Insertable)]
#[diesel(table_name = oidc_login_states)]
struct NewOidcLoginState {
    state_hash: Vec<u8>,
    nonce: String,
    pkce_verifier: String,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct SessionToken {
    access_token: String,
    token_type: &'static str,
    access_expires_at: DateTime<Utc>,
    refresh_token: String,
    refresh_expires_at: DateTime<Utc>,
    full_name: Option<String>,
    #[schema(value_type = String, example = "1234567890123")]
    session_id: Tsid,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct RefreshRequest {
    refresh_token: String,
}

#[derive(Serialize, Deserialize)]
struct AccessClaims {
    iss: String,
    aud: String,
    sub: String,
    sid: String,
    iat: i64,
    exp: i64,
    token_type: String,
}

#[derive(Deserialize, ToSchema)]
pub struct RegisterRequest {
    full_name: String,
    email: String,
    password: String,
    device_name: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    email: String,
    password: String,
    device_name: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct UserProfile {
    full_name: Option<String>,
    email: Option<String>,
    preferred_language: String,
    locale: String,
    oidc_provided: bool,
    password_change_allowed: bool,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct UpdateProfileRequest {
    full_name: String,
    email: Option<String>,
    #[serde(default)]
    preferred_language: Option<String>,
    #[serde(default)]
    locale: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SessionSummary {
    #[schema(value_type = String, example = "1234567890123")]
    id: Tsid,
    device_name: Option<String>,
    created_at: DateTime<Utc>,
    last_used_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    current: bool,
}

#[derive(Deserialize, IntoParams)]
pub(crate) struct OidcCallback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn argon2_for(state: &AppState) -> Result<Argon2<'static>, ApiError> {
    let config = &state.auth_config;
    let params = Params::new(
        config.argon2_memory_kib,
        config.argon2_iterations,
        config.argon2_parallelism,
        None,
    )
    .map_err(|error| {
        tracing::error!(?error, "invalid Argon2 configuration");
        ApiError::internal()
    })?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn sign_access_token(
    config: &AuthConfig,
    user_id: Tsid,
    session_id: Tsid,
) -> Result<(String, DateTime<Utc>), ApiError> {
    let now = Utc::now();
    let expires_at = now
        .checked_add_signed(ChronoDuration::seconds(config.access_token_ttl_seconds))
        .ok_or_else(ApiError::internal)?;
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let claims = AccessClaims {
        iss: JWT_ISSUER.to_owned(),
        aud: JWT_AUDIENCE.to_owned(),
        sub: user_id.to_string(),
        sid: session_id.to_string(),
        iat: now.timestamp(),
        exp: expires_at.timestamp(),
        token_type: "access".to_owned(),
    };
    let payload = serde_json::to_vec(&claims).map_err(|error| {
        tracing::error!(?error, "JWT claims serialization failed");
        ApiError::internal()
    })?;
    let payload = URL_SAFE_NO_PAD.encode(payload);
    let signing_input = format!("{header}.{payload}");
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&config.jwt_secret).map_err(|_| ApiError::internal())?;
    mac.update(signing_input.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok((format!("{signing_input}.{signature}"), expires_at))
}

fn verify_access_token(config: &AuthConfig, token: &str) -> Result<(Tsid, Tsid), ApiError> {
    let mut parts = token.split('.');
    let (Some(header_segment), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ApiError::unauthorized());
    };
    let header: serde_json::Value = URL_SAFE_NO_PAD
        .decode(header_segment)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(ApiError::unauthorized)?;
    if header["alg"] != "HS256" || header["typ"] != "JWT" {
        return Err(ApiError::unauthorized());
    }

    let signing_input = format!("{header_segment}.{payload}");
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| ApiError::unauthorized())?;
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&config.jwt_secret).map_err(|_| ApiError::internal())?;
    mac.update(signing_input.as_bytes());
    mac.verify_slice(&signature)
        .map_err(|_| ApiError::unauthorized())?;

    let claims: AccessClaims = URL_SAFE_NO_PAD
        .decode(payload)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(ApiError::unauthorized)?;
    if claims.iss != JWT_ISSUER
        || claims.aud != JWT_AUDIENCE
        || claims.token_type != "access"
        || claims.exp <= Utc::now().timestamp()
        || claims.iat > Utc::now().timestamp()
    {
        return Err(ApiError::unauthorized());
    }
    let user_id = claims.sub.parse().map_err(|_| ApiError::unauthorized())?;
    let session_id = claims.sid.parse().map_err(|_| ApiError::unauthorized())?;
    Ok((user_id, session_id))
}

fn normalize_email(email: &str) -> Result<String, ApiError> {
    let email = email.trim().to_ascii_lowercase();
    let Some((local, domain)) = email.split_once('@') else {
        return Err(ApiError::bad_request("email address is invalid"));
    };
    if local.is_empty()
        || domain.is_empty()
        || email.len() > 254
        || email.chars().any(char::is_whitespace)
    {
        return Err(ApiError::bad_request("email address is invalid"));
    }
    Ok(email)
}

fn validate_full_name(full_name: String) -> Result<String, ApiError> {
    let full_name = full_name.trim().to_owned();
    if full_name.is_empty() || full_name.chars().count() > 200 {
        return Err(ApiError::bad_request(
            "full_name must be between 1 and 200 characters",
        ));
    }
    Ok(full_name)
}

fn oidc_provided(issuer: &Option<String>, subject: &Option<String>) -> bool {
    issuer.is_some() || subject.is_some()
}

fn password_change_allowed(password_hash: &Option<String>) -> bool {
    password_hash.is_some()
}

fn validate_preferred_language(language: String) -> Result<String, ApiError> {
    match language.as_str() {
        "en" | "ar" => Ok(language),
        _ => Err(ApiError::bad_request("preferred_language must be en or ar")),
    }
}

fn validate_locale(locale: String) -> Result<String, ApiError> {
    let subtags = locale.split('-').collect::<Vec<_>>();
    if locale.len() > 64
        || subtags.len() < 2
        || !(2..=8).contains(&subtags[0].len())
        || !subtags[0].bytes().all(|byte| byte.is_ascii_alphabetic())
        || subtags[1..].iter().any(|subtag| {
            subtag.is_empty()
                || subtag.len() > 8
                || !subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return Err(ApiError::bad_request(
            "locale must be a valid BCP 47 language tag",
        ));
    }
    Ok(locale)
}

fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < 12 {
        return Err(ApiError::bad_request(
            "password must be at least 12 characters",
        ));
    }
    if password.len() > 1024 {
        return Err(ApiError::bad_request("password is too long"));
    }
    Ok(())
}

fn validate_device_name(device_name: Option<String>) -> Result<Option<String>, ApiError> {
    let name = device_name.and_then(|name| {
        let name = name.trim().to_owned();
        (!name.is_empty()).then_some(name)
    });
    if name.as_ref().is_some_and(|name| name.len() > 100) {
        return Err(ApiError::bad_request(
            "device_name must be at most 100 characters",
        ));
    }
    Ok(name)
}

async fn hash_password(password: String, argon2: Argon2<'static>) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        argon2
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|error| {
                tracing::error!(?error, "password hashing failed");
                ApiError::internal()
            })
    })
    .await
    .map_err(|error| {
        tracing::error!(?error, "password hashing worker failed");
        ApiError::internal()
    })?
}

async fn verify_password(
    password: String,
    hash: String,
    argon2: Argon2<'static>,
) -> Result<bool, ApiError> {
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&hash).map_err(|error| {
            tracing::error!(?error, "stored password hash is invalid");
            ApiError::internal()
        })?;
        Ok(argon2.verify_password(password.as_bytes(), &parsed).is_ok())
    })
    .await
    .map_err(|error| {
        tracing::error!(?error, "password verification worker failed");
        ApiError::internal()
    })?
}

fn new_bearer_token() -> String {
    let mut bytes = [0_u8; 32];
    TokenRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn create_session(
    connection: &mut PgConnection,
    user_id: Tsid,
    refresh_token_hash: Vec<u8>,
    device_name: Option<String>,
    refresh_expires_at: DateTime<Utc>,
) -> Result<(Tsid, DateTime<Utc>), ApiError> {
    let session = diesel::insert_into(auth_sessions::table)
        .values(&NewSession {
            user_id,
            refresh_token_hash,
            device_name,
            expires_at: refresh_expires_at,
        })
        .returning((auth_sessions::id, auth_sessions::expires_at))
        .get_result::<(Tsid, DateTime<Utc>)>(connection)
        .map_err(ApiError::from_database)?;
    Ok(session)
}

fn refresh_expiry(state: &AppState) -> Result<DateTime<Utc>, ApiError> {
    Utc::now()
        .checked_add_signed(ChronoDuration::seconds(
            state.auth_config.refresh_token_ttl_seconds,
        ))
        .ok_or_else(ApiError::internal)
}

fn session_token(
    state: &AppState,
    user_id: Tsid,
    session_id: Tsid,
    full_name: Option<String>,
    refresh_token: String,
    refresh_expires_at: DateTime<Utc>,
) -> Result<SessionToken, ApiError> {
    let (access_token, access_expires_at) =
        sign_access_token(&state.auth_config, user_id, session_id)?;
    Ok(SessionToken {
        access_token,
        token_type: "Bearer",
        access_expires_at,
        refresh_token,
        refresh_expires_at,
        full_name,
        session_id,
    })
}

#[utoipa::path(
    post,
    path = "/auth/register",
    request_body = RegisterRequest,
    responses(
        (status = 201, description = "User created and tokens issued", body = SessionToken),
        (status = 400, description = "Invalid registration data"),
        (status = 403, description = "Password registration is disabled"),
        (status = 409, description = "Email already registered")
    ),
    tag = "Authentication"
)]
pub(crate) async fn register(
    State(state): State<AppState>,
    Json(input): Json<RegisterRequest>,
) -> Result<(StatusCode, Json<SessionToken>), ApiError> {
    if !state.auth_config.password_login_enabled || !state.auth_config.registration_enabled {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "new account registration is disabled",
        ));
    }
    let full_name = validate_full_name(input.full_name)?;
    let email = normalize_email(&input.email)?;
    validate_password(&input.password)?;
    let device_name = validate_device_name(input.device_name)?;
    let password_hash = hash_password(input.password, argon2_for(&state)?).await?;
    let refresh_token = new_bearer_token();
    let refresh_token_hash = hash_token(&refresh_token);
    let refresh_expires_at = refresh_expiry(&state)?;
    let response_full_name = full_name.clone();

    let (user_id, session_id) = run_db(state.pool.clone(), move |connection| {
        connection.transaction(|connection| {
            let user = diesel::insert_into(app_users::table)
                .values(NewUser {
                    full_name: Some(full_name.clone()),
                    email: Some(email),
                    password_hash: Some(password_hash),
                    oidc_issuer: None,
                    oidc_subject: None,
                })
                .returning(app_users::id)
                .get_result::<Tsid>(connection)
                .map_err(ApiError::from_database)?;
            let (session_id, _) = create_session(
                connection,
                user,
                refresh_token_hash,
                device_name,
                refresh_expires_at,
            )?;
            Ok((user, session_id))
        })
    })
    .await?;
    let result = session_token(
        &state,
        user_id,
        session_id,
        Some(response_full_name),
        refresh_token,
        refresh_expires_at,
    )?;
    Ok((StatusCode::CREATED, Json(result)))
}

#[utoipa::path(
    post,
    path = "/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated and tokens issued", body = SessionToken),
        (status = 403, description = "Password login is disabled"),
        (status = 401, description = "Invalid credentials")
    ),
    tag = "Authentication"
)]
pub(crate) async fn login(
    State(state): State<AppState>,
    Json(input): Json<LoginRequest>,
) -> Result<Json<SessionToken>, ApiError> {
    if !state.auth_config.password_login_enabled {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "password login is disabled",
        ));
    }
    let email = normalize_email(&input.email)?;
    let device_name = validate_device_name(input.device_name)?;
    let user = run_db(state.pool.clone(), move |connection| {
        app_users::table
            .filter(app_users::email.eq(Some(email)))
            .select((
                app_users::id,
                app_users::password_hash,
                app_users::full_name,
            ))
            .first::<(Tsid, Option<String>, Option<String>)>(connection)
            .optional()
            .map_err(ApiError::from_database)
    })
    .await?
    .ok_or_else(ApiError::unauthorized)?;
    let (user_id, password_hash, full_name) = user;
    let password_hash = password_hash.ok_or_else(ApiError::unauthorized)?;
    if !verify_password(input.password, password_hash, argon2_for(&state)?).await? {
        return Err(ApiError::unauthorized());
    }

    let refresh_token = new_bearer_token();
    let refresh_token_hash = hash_token(&refresh_token);
    let refresh_expires_at = refresh_expiry(&state)?;
    let (session_id, _) = run_db(state.pool.clone(), move |connection| {
        connection.transaction(|connection| {
            create_session(
                connection,
                user_id,
                refresh_token_hash,
                device_name,
                refresh_expires_at,
            )
        })
    })
    .await?;
    Ok(Json(session_token(
        &state,
        user_id,
        session_id,
        full_name,
        refresh_token,
        refresh_expires_at,
    )?))
}

#[utoipa::path(
    post,
    path = "/auth/refresh",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Access token issued and refresh token rotated", body = SessionToken),
        (status = 401, description = "Refresh token is invalid, expired, or revoked")
    ),
    tag = "Authentication"
)]
pub(crate) async fn refresh(
    State(state): State<AppState>,
    Json(input): Json<RefreshRequest>,
) -> Result<Json<SessionToken>, ApiError> {
    if input.refresh_token.is_empty() || input.refresh_token.len() > 256 {
        return Err(ApiError::unauthorized());
    }
    let old_token_hash = hash_token(&input.refresh_token);
    let refresh_token = new_bearer_token();
    let refresh_token_hash = hash_token(&refresh_token);
    let refresh_expires_at = refresh_expiry(&state)?;
    let now = Utc::now();

    let (user_id, session_id, full_name) = run_db(state.pool.clone(), move |connection| {
        connection.transaction(|connection| {
            let session = auth_sessions::table
                .filter(auth_sessions::refresh_token_hash.eq(old_token_hash))
                .filter(auth_sessions::expires_at.gt(now))
                .filter(auth_sessions::revoked_at.is_null())
                .for_update()
                .select((auth_sessions::id, auth_sessions::user_id))
                .first::<(Tsid, Tsid)>(connection)
                .optional()
                .map_err(ApiError::from_database)?
                .ok_or_else(ApiError::unauthorized)?;
            let (session_id, user_id) = session;
            diesel::update(auth_sessions::table.find(session_id))
                .set((
                    auth_sessions::refresh_token_hash.eq(refresh_token_hash),
                    auth_sessions::expires_at.eq(refresh_expires_at),
                    auth_sessions::last_used_at.eq(now),
                ))
                .execute(connection)
                .map_err(ApiError::from_database)?;
            let full_name = app_users::table
                .find(user_id)
                .select(app_users::full_name)
                .first::<Option<String>>(connection)
                .map_err(ApiError::from_database)?;
            Ok((user_id, session_id, full_name))
        })
    })
    .await?;
    Ok(Json(session_token(
        &state,
        user_id,
        session_id,
        full_name,
        refresh_token,
        refresh_expires_at,
    )?))
}

pub(crate) async fn authenticate(
    State(state): State<AppState>,
    mut request: axum::extract::Request,
    next: Next,
) -> Response {
    let token = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .and_then(|header| header.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty());
    let Some(token) = token else {
        return ApiError::unauthorized().into_response();
    };
    let (user_id, session_id) = match verify_access_token(&state.auth_config, token) {
        Ok(claims) => claims,
        Err(error) => return error.into_response(),
    };
    let result = run_db(state.pool, move |connection| {
        let now = Utc::now();
        let session = auth_sessions::table
            .filter(auth_sessions::id.eq(session_id))
            .filter(auth_sessions::user_id.eq(user_id))
            .filter(auth_sessions::revoked_at.is_null())
            .select(auth_sessions::id)
            .first::<Tsid>(connection)
            .optional()
            .map_err(ApiError::from_database)?;
        let Some(session_id) = session else {
            return Err(ApiError::unauthorized());
        };
        diesel::update(auth_sessions::table.find(session_id))
            .set(auth_sessions::last_used_at.eq(now))
            .execute(connection)
            .map_err(ApiError::from_database)?;
        Ok(AuthUser {
            user_id,
            session_id,
        })
    })
    .await;

    match result {
        Ok(user) => {
            request.extensions_mut().insert(user);
            next.run(request).await
        }
        Err(error) => error.into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/auth/logout",
    responses(
        (status = 204, description = "Current session revoked"),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn logout(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<StatusCode, ApiError> {
    run_db(state.pool, move |connection| {
        diesel::update(
            auth_sessions::table
                .filter(auth_sessions::id.eq(user.session_id))
                .filter(auth_sessions::user_id.eq(user.user_id)),
        )
        .set(auth_sessions::revoked_at.eq(Some(Utc::now())))
        .execute(connection)
        .map_err(ApiError::from_database)?;
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/auth/sessions",
    responses(
        (status = 200, description = "Active sessions for the authenticated user", body = [SessionSummary]),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn list_sessions(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<SessionSummary>>, ApiError> {
    let sessions = run_db(state.pool, move |connection| {
        auth_sessions::table
            .filter(auth_sessions::user_id.eq(user.user_id))
            .filter(auth_sessions::revoked_at.is_null())
            .filter(auth_sessions::expires_at.gt(Utc::now()))
            .order(auth_sessions::created_at.desc())
            .select((
                auth_sessions::id,
                auth_sessions::device_name,
                auth_sessions::created_at,
                auth_sessions::last_used_at,
                auth_sessions::expires_at,
            ))
            .load::<(
                Tsid,
                Option<String>,
                DateTime<Utc>,
                DateTime<Utc>,
                DateTime<Utc>,
            )>(connection)
            .map(|rows| {
                rows.into_iter()
                    .map(
                        |(id, device_name, created_at, last_used_at, expires_at)| SessionSummary {
                            id,
                            device_name,
                            created_at,
                            last_used_at,
                            expires_at,
                            current: id == user.session_id,
                        },
                    )
                    .collect()
            })
            .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(sessions))
}

#[utoipa::path(
    delete,
    path = "/auth/sessions/{id}",
    params(("id" = String, Path, description = "Session TSID")),
    responses(
        (status = 204, description = "Session revoked; revoking the current session invalidates its bearer token for subsequent protected requests"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Session not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn revoke_session(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(session_id): Path<Tsid>,
) -> Result<StatusCode, ApiError> {
    let changed = run_db(state.pool, move |connection| {
        diesel::update(
            auth_sessions::table
                .filter(auth_sessions::id.eq(session_id))
                .filter(auth_sessions::user_id.eq(user.user_id))
                .filter(auth_sessions::revoked_at.is_null()),
        )
        .set(auth_sessions::revoked_at.eq(Some(Utc::now())))
        .execute(connection)
        .map_err(ApiError::from_database)
    })
    .await?;
    if changed == 0 {
        return Err(ApiError::not_found("session not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/auth/profile",
    responses(
        (status = 200, description = "Profile for the authenticated user", body = UserProfile),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn get_profile(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<UserProfile>, ApiError> {
    let password_login_enabled = state.auth_config.password_login_enabled;
    let profile = run_db(state.pool, move |connection| {
        app_users::table
            .filter(app_users::id.eq(user.user_id))
            .select((
                app_users::full_name,
                app_users::email,
                app_users::preferred_language,
                app_users::locale,
                app_users::oidc_issuer,
                app_users::oidc_subject,
                app_users::password_hash,
            ))
            .first::<(
                Option<String>,
                Option<String>,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            )>(connection)
            .map(
                |(full_name, email, preferred_language, locale, issuer, subject, password_hash)| {
                    UserProfile {
                        full_name,
                        email,
                        preferred_language,
                        locale,
                        oidc_provided: oidc_provided(&issuer, &subject),
                        password_change_allowed: password_login_enabled
                            && password_change_allowed(&password_hash),
                    }
                },
            )
            .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(profile))
}

#[utoipa::path(
    put,
    path = "/auth/profile",
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, description = "Profile updated", body = UserProfile),
        (status = 400, description = "Invalid profile data"),
        (status = 409, description = "Email already registered"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "User not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn update_profile(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<UpdateProfileRequest>,
) -> Result<Json<UserProfile>, ApiError> {
    let full_name = validate_full_name(input.full_name)?;
    let email = input
        .email
        .map(|email| normalize_email(&email))
        .transpose()?;
    let preferred_language = input
        .preferred_language
        .map(validate_preferred_language)
        .transpose()?;
    let locale = input.locale.map(validate_locale).transpose()?;
    let password_login_enabled = state.auth_config.password_login_enabled;
    let profile = run_db(state.pool, move |connection| {
        let (current_language, current_locale) = app_users::table
            .filter(app_users::id.eq(user.user_id))
            .select((app_users::preferred_language, app_users::locale))
            .first::<(String, String)>(connection)
            .map_err(ApiError::from_database)?;
        let preferred_language = preferred_language.unwrap_or(current_language);
        let locale = locale.unwrap_or(current_locale);
        let updated = match email {
            Some(email) => diesel::update(app_users::table.filter(app_users::id.eq(user.user_id)))
                .set((
                    app_users::full_name.eq(Some(full_name)),
                    app_users::email.eq(Some(email)),
                    app_users::preferred_language.eq(preferred_language),
                    app_users::locale.eq(locale),
                ))
                .execute(connection),
            None => diesel::update(app_users::table.filter(app_users::id.eq(user.user_id)))
                .set((
                    app_users::full_name.eq(Some(full_name)),
                    app_users::preferred_language.eq(preferred_language),
                    app_users::locale.eq(locale),
                ))
                .execute(connection),
        };
        updated.map_err(ApiError::from_database)?;
        app_users::table
            .filter(app_users::id.eq(user.user_id))
            .select((
                app_users::full_name,
                app_users::email,
                app_users::preferred_language,
                app_users::locale,
                app_users::oidc_issuer,
                app_users::oidc_subject,
                app_users::password_hash,
            ))
            .first::<(
                Option<String>,
                Option<String>,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            )>(connection)
            .map(
                |(full_name, email, preferred_language, locale, issuer, subject, password_hash)| {
                    UserProfile {
                        full_name,
                        email,
                        preferred_language,
                        locale,
                        oidc_provided: oidc_provided(&issuer, &subject),
                        password_change_allowed: password_login_enabled
                            && password_change_allowed(&password_hash),
                    }
                },
            )
            .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(profile))
}

#[utoipa::path(
    put,
    path = "/auth/password",
    request_body = ChangePasswordRequest,
    responses(
        (status = 204, description = "Password changed"),
        (status = 403, description = "Password changes are disabled"),
        (status = 400, description = "Invalid password or current password"),
        (status = 401, description = "Authentication required"),
        (status = 409, description = "The account has no application password to change, or the password changed concurrently")
    ),
    security(("BearerAuth" = [])),
    tag = "Authentication"
)]
pub(crate) async fn change_password(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    if !state.auth_config.password_login_enabled {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "password changes are disabled",
        ));
    }
    if input.current_password.len() > 1024 {
        return Err(ApiError::bad_request("current password is too long"));
    }
    validate_password(&input.new_password)?;

    let password_hash = run_db(state.pool.clone(), move |connection| {
        app_users::table
            .filter(app_users::id.eq(user.user_id))
            .select(app_users::password_hash)
            .first::<Option<String>>(connection)
            .map_err(ApiError::from_database)
    })
    .await?;
    let password_hash = password_hash.ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "account has no application password to change",
        )
    })?;
    if !verify_password(
        input.current_password,
        password_hash.clone(),
        argon2_for(&state)?,
    )
    .await?
    {
        return Err(ApiError::bad_request("current password is incorrect"));
    }

    let new_hash = hash_password(input.new_password, argon2_for(&state)?).await?;
    let updated = run_db(state.pool, move |connection| {
        diesel::update(
            app_users::table
                .filter(app_users::id.eq(user.user_id))
                .filter(app_users::password_hash.eq(Some(password_hash))),
        )
        .set(app_users::password_hash.eq(Some(new_hash)))
        .execute(connection)
        .map_err(ApiError::from_database)
    })
    .await?;
    if updated == 0 {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "password changed before this request completed",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/auth/oidc/start",
    responses(
        (status = 307, description = "Redirect to the configured OpenID Connect provider"),
        (status = 501, description = "OIDC is not configured")
    ),
    tag = "Authentication"
)]
pub(crate) async fn oidc_start(State(state): State<AppState>) -> Result<Redirect, ApiError> {
    let provider = state
        .oidc_provider
        .clone()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_IMPLEMENTED, "OIDC is not configured"))?;
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (authorization_url, csrf_token, nonce) = provider
        .client
        .authorize_url(
            CoreAuthenticationFlow::AuthorizationCode,
            CsrfToken::new_random,
            Nonce::new_random,
        )
        .add_scope(Scope::new("openid".to_owned()))
        .add_scope(Scope::new("email".to_owned()))
        .add_scope(Scope::new("profile".to_owned()))
        .set_pkce_challenge(challenge)
        .url();

    let state_hash = Sha256::digest(csrf_token.secret().as_bytes()).to_vec();
    let new_state = NewOidcLoginState {
        state_hash,
        nonce: nonce.secret().to_owned(),
        pkce_verifier: verifier.secret().to_owned(),
        expires_at: Utc::now() + ChronoDuration::minutes(OIDC_STATE_LIFETIME_MINUTES),
    };
    run_db(state.pool, move |connection| {
        diesel::insert_into(oidc_login_states::table)
            .values(&new_state)
            .execute(connection)
            .map_err(ApiError::from_database)?;
        Ok(())
    })
    .await?;
    Ok(Redirect::temporary(authorization_url.as_str()))
}

#[utoipa::path(
    get,
    path = "/auth/oidc/callback",
    params(OidcCallback),
    responses(
        (status = 200, description = "OIDC login successful; session sent to the login window"),
        (status = 400, description = "Invalid callback parameters"),
        (status = 401, description = "OIDC authentication failed")
    ),
    tag = "Authentication"
)]
pub(crate) async fn oidc_callback(
    State(state): State<AppState>,
    Query(callback): Query<OidcCallback>,
) -> Result<Html<String>, ApiError> {
    if callback.error.is_some() {
        return Err(ApiError::unauthorized());
    }
    let code = callback
        .code
        .ok_or_else(|| ApiError::bad_request("OIDC authorization code is required"))?;
    let csrf_state = callback
        .state
        .ok_or_else(|| ApiError::bad_request("OIDC state is required"))?;
    let provider = state
        .oidc_provider
        .clone()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_IMPLEMENTED, "OIDC is not configured"))?;
    let state_hash = Sha256::digest(csrf_state.as_bytes()).to_vec();
    let (nonce_value, pkce_verifier) = run_db(state.pool.clone(), move |connection| {
        let now = Utc::now();
        connection.transaction(|connection| {
            diesel::delete(
                oidc_login_states::table
                    .filter(oidc_login_states::state_hash.eq(state_hash))
                    .filter(oidc_login_states::expires_at.gt(now)),
            )
            .returning((oidc_login_states::nonce, oidc_login_states::pkce_verifier))
            .get_result::<(String, String)>(connection)
            .map_err(ApiError::from_database)
        })
    })
    .await?;
    let nonce = Nonce::new(nonce_value);
    let client = provider.client.clone();
    let http_client = provider.http_client.clone();
    let claims = tokio::task::spawn_blocking(move || {
        let token_response = client
            .exchange_code(AuthorizationCode::new(code))
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier))
            .request(&http_client)
            .map_err(|error| {
                tracing::warn!(?error, "OIDC token request failed");
                ApiError::unauthorized()
            })?;
        let id_token = token_response
            .id_token()
            .ok_or_else(ApiError::unauthorized)?;
        let verifier = client.id_token_verifier();
        let claims = id_token.claims(&verifier, &nonce).map_err(|error| {
            tracing::warn!(?error, "OIDC token verification failed");
            ApiError::unauthorized()
        })?;
        if let Some(expected_hash) = claims.access_token_hash() {
            let actual_hash = openidconnect::AccessTokenHash::from_token(
                token_response.access_token(),
                id_token
                    .signing_alg()
                    .map_err(|_| ApiError::unauthorized())?,
                id_token
                    .signing_key(&verifier)
                    .map_err(|_| ApiError::unauthorized())?,
            )
            .map_err(|_| ApiError::unauthorized())?;
            if actual_hash != *expected_hash {
                return Err(ApiError::unauthorized());
            }
        }
        let email = claims
            .email()
            .filter(|_| claims.email_verified().unwrap_or(false))
            .map(|email| email.as_str().to_ascii_lowercase());
        let full_name = claims
            .name()
            .and_then(|name| name.get(None))
            .map(|name| (**name).to_owned());
        Ok::<_, ApiError>((claims.subject().as_str().to_owned(), email, full_name))
    })
    .await
    .map_err(|error| {
        tracing::error!(?error, "OIDC verification worker failed");
        ApiError::internal()
    })??;

    let refresh_token = new_bearer_token();
    let refresh_token_hash = hash_token(&refresh_token);
    let refresh_expires_at = refresh_expiry(&state)?;
    let issuer = provider.issuer.clone();
    let device_name = None;
    let (user_id, session_id, full_name) = run_db(state.pool.clone(), move |connection| {
        connection.transaction(|connection| {
            let existing_user = app_users::table
                .filter(app_users::oidc_issuer.eq(Some(issuer.clone())))
                .filter(app_users::oidc_subject.eq(Some(claims.0.clone())))
                .select((app_users::id, app_users::full_name))
                .first::<(Tsid, Option<String>)>(connection)
                .optional()
                .map_err(ApiError::from_database)?;
            let (user_id, full_name) = if let Some(user) = existing_user {
                user
            } else {
                diesel::sql_query("SELECT pg_advisory_xact_lock(752183001)")
                    .execute(connection)
                    .map_err(ApiError::from_database)?;
                let existing_user = app_users::table
                    .filter(app_users::oidc_issuer.eq(Some(issuer.clone())))
                    .filter(app_users::oidc_subject.eq(Some(claims.0.clone())))
                    .select((app_users::id, app_users::full_name))
                    .first::<(Tsid, Option<String>)>(connection)
                    .optional()
                    .map_err(ApiError::from_database)?;
                if let Some(user) = existing_user {
                    user
                } else {
                    diesel::insert_into(app_users::table)
                        .values(NewUser {
                            full_name: claims.2,
                            email: claims.1,
                            password_hash: None,
                            oidc_issuer: Some(issuer),
                            oidc_subject: Some(claims.0),
                        })
                        .returning((app_users::id, app_users::full_name))
                        .get_result::<(Tsid, Option<String>)>(connection)
                        .map_err(ApiError::from_database)?
                }
            };
            let (session_id, _) = create_session(
                connection,
                user_id,
                refresh_token_hash,
                device_name,
                refresh_expires_at,
            )?;
            Ok((user_id, session_id, full_name))
        })
    })
    .await?;
    let session = session_token(
        &state,
        user_id,
        session_id,
        full_name,
        refresh_token,
        refresh_expires_at,
    )?;
    let encoded_session =
        STANDARD.encode(serde_json::to_vec(&session).map_err(|_| ApiError::internal())?);
    Ok(Html(format!(
        r#"<!doctype html>
<html lang="en">
  <meta charset="utf-8">
  <title>Sign-in complete</title>
  <p>Sign-in complete. You can close this window.</p>
  <script>
    const bytes = Uint8Array.from(atob("{encoded_session}"), character => character.charCodeAt(0));
    const session = JSON.parse(new TextDecoder().decode(bytes));
    if (window.opener) {{
      window.opener.postMessage({{ type: "paa-oidc-success", session }}, window.location.origin);
      window.close();
    }}
  </script>
</html>"#
    )))
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::{
        hash_token, normalize_email, oidc_provided, password_change_allowed, sign_access_token,
        validate_full_name, validate_locale, validate_password, validate_preferred_language,
        verify_access_token,
    };
    use crate::{state::AuthConfig, tsid::Tsid};

    fn test_auth_config() -> AuthConfig {
        AuthConfig {
            jwt_secret: b"test-signing-key-with-at-least-32-bytes".to_vec(),
            password_login_enabled: true,
            registration_enabled: true,
            oidc_button_caption: "Sign in with OpenID Connect".to_owned(),
            access_token_ttl_seconds: 300,
            refresh_token_ttl_seconds: 1_296_000,
            argon2_memory_kib: 19_456,
            argon2_iterations: 2,
            argon2_parallelism: 1,
        }
    }

    #[test]
    fn signs_and_verifies_access_jwts() {
        let config = test_auth_config();
        let user_id = Tsid::from_i64(123);
        let session_id = Tsid::from_i64(456);
        let (token, expires_at) = sign_access_token(&config, user_id, session_id).unwrap();

        assert!(expires_at > Utc::now());
        assert_eq!(
            verify_access_token(&config, &token).unwrap(),
            (user_id, session_id)
        );

        let mut tampered = token.into_bytes();
        let signature_start = tampered.iter().rposition(|byte| *byte == b'.').unwrap() + 1;
        tampered[signature_start] = if tampered[signature_start] == b'A' {
            b'B'
        } else {
            b'A'
        };
        assert!(verify_access_token(&config, std::str::from_utf8(&tampered).unwrap()).is_err());
    }

    #[test]
    fn trims_and_validates_full_names() {
        assert_eq!(
            validate_full_name("  Alex Smith  ".to_owned()).unwrap(),
            "Alex Smith"
        );
        assert!(validate_full_name("  ".to_owned()).is_err());
        assert!(validate_full_name("a".repeat(201)).is_err());
    }

    #[test]
    fn normalizes_email_addresses() {
        assert_eq!(
            normalize_email("  Person@Example.com ").unwrap(),
            "person@example.com"
        );
    }

    #[test]
    fn rejects_invalid_email_addresses() {
        assert!(normalize_email("not-an-email").is_err());
        assert!(normalize_email("person @example.com").is_err());
    }

    #[test]
    fn validates_password_length_limits() {
        assert!(validate_password("123456789012").is_ok());
        assert!(validate_password("12345678901").is_err());
        assert!(validate_password(&"a".repeat(1025)).is_err());
    }

    #[test]
    fn validates_profile_language_and_locale_choices() {
        assert_eq!(validate_preferred_language("ar".to_owned()).unwrap(), "ar");
        assert!(validate_preferred_language("fr".to_owned()).is_err());
        assert_eq!(validate_locale("ar-EG".to_owned()).unwrap(), "ar-EG");
        assert_eq!(
            validate_locale("zh-Hant-HK".to_owned()).unwrap(),
            "zh-Hant-HK"
        );
        assert!(validate_locale("invalid-".to_owned()).is_err());
        assert!(validate_locale("a".to_owned()).is_err());
    }

    #[test]
    fn recognizes_partial_oidc_identity_as_oidc_provided() {
        assert!(oidc_provided(&Some("issuer".to_owned()), &None));
        assert!(oidc_provided(&None, &Some("subject".to_owned())));
        assert!(!oidc_provided(&None, &None));
    }

    #[test]
    fn application_password_is_changeable_even_when_account_has_oidc_identity() {
        let hash = Some("stored hash".to_owned());
        assert!(password_change_allowed(&hash));
        assert!(!password_change_allowed(&None));
    }

    #[test]
    fn hashes_session_tokens_deterministically() {
        assert_eq!(hash_token("token"), hash_token("token"));
        assert_ne!(hash_token("token"), hash_token("another"));
    }
}
