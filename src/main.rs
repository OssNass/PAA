use std::{env, path::PathBuf};

use paa::{
    api, db,
    oidc::OidcProvider,
    state::{AppState, AuthConfig},
};
use tokio::{fs, net::TcpListener};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let db_username = env::var("POSTGRES_USER").expect("POSTGRES_USER must be set");
    let db_password = env::var("POSTGRES_PASSWORD").expect("POSTGRES_PASSWORD must be set");
    let db_name = env::var("POSTGRES_DB").expect("POSTGRES_DB must be set");
    let db_host = env::var("POSTGRES_HOST").expect("POSTGRES_HOST must be set");
    let db_port = env::var("POSTGRES_PORT").expect("POSTGRES_PORT must be set");
    let pool = db::connect(
        format!(
            "postgres://{POSTGRES_USER}:{POSTGRES_PASSWORD}@{POSTGRES_HOST}:{POSTGRES_PORT}/{POSTGRES_DB}",
            POSTGRES_USER = db_username,POSTGRES_PASSWORD = db_password,POSTGRES_HOST=db_host,POSTGRES_PORT = db_port,POSTGRES_DB = db_name
        ).to_owned()
    )?;
    let oidc_provider = OidcProvider::from_env()?;
    let auth_config = AuthConfig::from_env()?;
    if !auth_config.password_login_enabled() && oidc_provider.is_none() {
        return Err("ENABLE_PASSWORD_LOGIN=false requires a configured OIDC provider".into());
    }
    let attachment_dir =
        PathBuf::from(env::var("ATTACHMENT_DIR").unwrap_or_else(|_| "./uploads".to_owned()));
    #[cfg(not(debug_assertions))]
    let frontend_dir = PathBuf::from(
        env::var("FRONTEND_DIR").unwrap_or_else(|_| "./frontend/dist/frontend/browser".to_owned()),
    );
    fs::create_dir_all(&attachment_dir).await?;

    let app = api::router(AppState::new(
        pool,
        attachment_dir,
        #[cfg(not(debug_assertions))]
        frontend_dir,
        oidc_provider,
        auth_config,
    ));
    let listen_addr = env::var("LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let listener = TcpListener::bind(&listen_addr).await?;
    tracing::info!(address = %listen_addr, "finance API listening");
    axum::serve(listener, app).await?;
    Ok(())
}
