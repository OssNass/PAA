use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::StatusCode,
    middleware,
    routing::{delete, get, post, put},
};
#[cfg(not(debug_assertions))]
use axum::{
    body::Body,
    http::{Method, Request, header::ACCEPT},
    middleware::Next,
    response::{IntoResponse, Response},
};
#[cfg(not(debug_assertions))]
use tower::ServiceExt;
#[cfg(not(debug_assertions))]
use tower_http::services::{ServeDir, ServeFile};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::{
    auth,
    handlers::{
        accounts::{Account, AccountBalance, CreateAccount},
        attachments::{Attachment, UploadAttachmentRequest},
        categories::{Category, CreateCategory},
        payees::{CreatePayee, Payee},
        transactions::{CreateTransaction, Transaction},
    },
    handlers::{
        create_account, create_category, create_payee, create_transaction, delete_attachment,
        download_attachment, get_account, get_account_balance, get_category, get_payee,
        get_transaction, list_accounts, list_attachments, list_categories, list_payees,
        list_transactions, update_account, update_category, update_payee, update_transaction,
        upload_attachment,
    },
    state::AppState,
};

const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

#[utoipa::path(
    get,
    path = "/healthz",
    responses((status = 200, description = "Service is healthy", body = String)),
    tag = "System"
)]
async fn health_check() -> &'static str {
    "ok"
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Personal Accounts API",
        version = "1.0.0",
        description = "Multi-user personal finance API. Resource IDs are decimal-string TSIDs. All finance operations are scoped to the authenticated user."
    ),
    paths(
        health_check,
        auth_config,
        crate::auth::register,
        crate::auth::login,
        crate::auth::refresh,
        crate::auth::oidc_start,
        crate::auth::oidc_callback,
        crate::auth::logout,
        crate::auth::list_sessions,
        crate::auth::revoke_session,
        crate::auth::get_profile,
        crate::auth::update_profile,
        crate::auth::change_password,
        crate::handlers::accounts::list_accounts,
        crate::handlers::accounts::create_account,
        crate::handlers::accounts::update_account,
        crate::handlers::accounts::get_account,
        crate::handlers::accounts::get_account_balance,
        crate::handlers::categories::list_categories,
        crate::handlers::categories::create_category,
        crate::handlers::categories::update_category,
        crate::handlers::categories::get_category,
        crate::handlers::payees::list_payees,
        crate::handlers::payees::create_payee,
        crate::handlers::payees::update_payee,
        crate::handlers::payees::get_payee,
        crate::handlers::transactions::create_transaction,
        crate::handlers::transactions::update_transaction,
        crate::handlers::transactions::list_transactions,
        crate::handlers::transactions::get_transaction,
        crate::handlers::attachments::list_attachments,
        crate::handlers::attachments::upload_attachment,
        crate::handlers::attachments::download_attachment,
        crate::handlers::attachments::delete_attachment
    ),
    components(schemas(
        Account,
        AccountBalance,
        CreateAccount,
        Category,
        CreateCategory,
        Payee,
        CreatePayee,
        Transaction,
        CreateTransaction,
        Attachment,
        UploadAttachmentRequest,
        crate::auth::RegisterRequest,
        PublicAuthConfig,
        crate::auth::LoginRequest,
        crate::auth::RefreshRequest,
        crate::auth::SessionToken,
        crate::auth::SessionSummary,
        crate::auth::UserProfile,
        crate::auth::UpdateProfileRequest,
        crate::auth::ChangePasswordRequest
    )),
    tags(
        (name = "System", description = "Service health"),
        (name = "Authentication", description = "Registration, login, tokens, and sessions"),
        (name = "Accounts", description = "Financial accounts and balances"),
        (name = "Categories", description = "Nested spending categories"),
        (name = "Payees", description = "Transaction payees"),
        (name = "Transactions", description = "Income, expenses, and transfers"),
        (name = "Attachments", description = "Transaction file attachments")
    ),
    modifiers(&BearerAuth)
)]
struct ApiDoc;

struct BearerAuth;

impl utoipa::Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "BearerAuth",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::Http::new(
                        utoipa::openapi::security::HttpAuthScheme::Bearer,
                    ),
                ),
            );
    }
}

#[derive(serde::Serialize, utoipa::ToSchema)]
struct PublicAuthConfig {
    password_login_enabled: bool,
    registration_enabled: bool,
    oidc_enabled: bool,
    oidc_button_caption: String,
}

#[utoipa::path(
    get,
    path = "/auth/config",
    responses(
        (status = 200, description = "Public authentication configuration", body = PublicAuthConfig)
    ),
    tag = "Authentication"
)]
async fn auth_config(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> axum::Json<PublicAuthConfig> {
    axum::Json(PublicAuthConfig {
        password_login_enabled: state.auth_config.password_login_enabled,
        registration_enabled: state.auth_config.registration_enabled,
        oidc_enabled: state.oidc_provider.is_some(),
        oidc_button_caption: state.auth_config.oidc_button_caption.clone(),
    })
}

async fn api_not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

#[cfg(not(debug_assertions))]
async fn serve_frontend_index(
    frontend_dir: std::path::PathBuf,
    request: Request<Body>,
) -> Response {
    match ServeFile::new(frontend_dir.join("index.html"))
        .oneshot(request)
        .await
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(?error, "frontend index serving failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(not(debug_assertions))]
async fn frontend_navigation(
    axum::extract::State(state): axum::extract::State<AppState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let is_client_route = matches!(path, "/accounts" | "/transactions");
    let requests_html = request.method() == Method::GET
        && request
            .headers()
            .get(ACCEPT)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|accept| accept.contains("text/html"));

    // These Angular page paths overlap with API collection endpoints.
    if is_client_route && requests_html {
        return serve_frontend_index(state.frontend_dir, request).await;
    }
    next.run(request).await
}

#[cfg(not(debug_assertions))]
async fn frontend_fallback(
    axum::extract::State(state): axum::extract::State<AppState>,
    request: Request<Body>,
) -> Response {
    let path = request.uri().path();
    if [
        "/auth",
        "/accounts",
        "/categories",
        "/payees",
        "/transactions",
        "/healthz",
        "/api-docs",
        "/swagger-ui",
    ]
    .iter()
    .any(|prefix| {
        path == *prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|suffix| suffix.starts_with('/'))
    }) {
        return api_not_found().await.into_response();
    }

    let frontend_dir = state.frontend_dir;
    match ServeDir::new(frontend_dir.clone())
        .not_found_service(ServeFile::new(frontend_dir.join("index.html")))
        .oneshot(request)
        .await
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(?error, "frontend asset serving failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/auth/logout", post(auth::logout))
        .route("/auth/sessions", get(auth::list_sessions))
        .route("/auth/sessions/{id}", delete(auth::revoke_session))
        .route(
            "/auth/profile",
            get(auth::get_profile).put(auth::update_profile),
        )
        .route("/auth/password", put(auth::change_password))
        .route("/accounts", get(list_accounts).post(create_account))
        .route("/accounts/{id}", get(get_account).put(update_account))
        .route("/accounts/{id}/balance", get(get_account_balance))
        .route("/categories", get(list_categories).post(create_category))
        .route("/categories/{id}", get(get_category).put(update_category))
        .route("/payees", get(list_payees).post(create_payee))
        .route("/payees/{id}", get(get_payee).put(update_payee))
        .route(
            "/transactions",
            get(list_transactions).post(create_transaction),
        )
        .route(
            "/transactions/{id}",
            get(get_transaction).put(update_transaction),
        )
        .route(
            "/transactions/{transaction_id}/attachments",
            get(list_attachments).post(upload_attachment),
        )
        .route(
            "/transactions/{transaction_id}/attachments/{attachment_id}",
            get(download_attachment).delete(delete_attachment),
        )
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 64 * 1024))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authenticate,
        ));

    let router = Router::new()
        .route("/healthz", get(health_check))
        .route("/auth/config", get(auth_config))
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/refresh", post(auth::refresh))
        .route("/auth/oidc/start", get(auth::oidc_start))
        .route("/auth/oidc/callback", get(auth::oidc_callback))
        .merge(protected)
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()));

    #[cfg(debug_assertions)]
    let router = router.fallback(api_not_found).with_state(state);

    #[cfg(not(debug_assertions))]
    let router = router
        .fallback(frontend_fallback)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            frontend_navigation,
        ))
        .with_state(state);

    router
}
