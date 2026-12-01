use std::{env, path::PathBuf, sync::Arc};

use crate::db::DbPool;
use crate::oidc::OidcProvider;
use argon2::Params;

#[derive(Clone)]
pub struct AuthConfig {
    pub(crate) jwt_secret: Vec<u8>,
    pub(crate) password_login_enabled: bool,
    pub(crate) registration_enabled: bool,
    pub(crate) oidc_button_caption: String,
    pub(crate) access_token_ttl_seconds: i64,
    pub(crate) refresh_token_ttl_seconds: i64,
    pub(crate) argon2_memory_kib: u32,
    pub(crate) argon2_iterations: u32,
    pub(crate) argon2_parallelism: u32,
}

impl AuthConfig {
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let jwt_secret = env::var("JWT_SECRET")?;
        if jwt_secret.len() < 32 {
            return Err("JWT_SECRET must be at least 32 bytes".into());
        }
        let access_token_ttl_seconds = positive_env("ACCESS_TOKEN_TTL_SECONDS", 300)?;
        let refresh_token_ttl_seconds = positive_env("REFRESH_TOKEN_TTL_SECONDS", 1_296_000)?;
        let password_login_enabled = boolean_env("ENABLE_PASSWORD_LOGIN", true)?;
        let registration_enabled =
            password_login_enabled && boolean_env("ENABLE_REGISTRATION", true)?;
        let oidc_button_caption = env::var("OIDC_BUTTON_CAPTION")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Sign in with OpenID Connect".to_owned());
        let argon2_memory_kib = positive_env("ARGON2_MEMORY_KIB", 19_456)?;
        let argon2_iterations = positive_env("ARGON2_ITERATIONS", 2)?;
        let argon2_parallelism = positive_env("ARGON2_PARALLELISM", 1)?;
        if Params::new(
            argon2_memory_kib,
            argon2_iterations,
            argon2_parallelism,
            None,
        )
        .is_err()
        {
            return Err("invalid Argon2 parameters".into());
        }

        Ok(Self {
            jwt_secret: jwt_secret.into_bytes(),
            password_login_enabled,
            registration_enabled,
            oidc_button_caption,
            access_token_ttl_seconds: i64::from(access_token_ttl_seconds),
            refresh_token_ttl_seconds: i64::from(refresh_token_ttl_seconds),
            argon2_memory_kib,
            argon2_iterations,
            argon2_parallelism,
        })
    }

    pub fn password_login_enabled(&self) -> bool {
        self.password_login_enabled
    }
}

fn boolean_env(
    name: &str,
    default: bool,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    match env::var(name) {
        Ok(value) => parse_boolean(name, &value),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(error.into()),
    }
}

fn parse_boolean(
    name: &str,
    value: &str,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    match value.to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("{name} must be 'true' or 'false'").into()),
    }
}

fn positive_env(name: &str, default: u32) -> Result<u32, Box<dyn std::error::Error + Send + Sync>> {
    match env::var(name) {
        Ok(value) => {
            let parsed = value.parse::<u32>()?;
            if parsed == 0 {
                return Err(format!("{name} must be greater than zero").into());
            }
            Ok(parsed)
        }
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(error.into()),
    }
}

#[derive(Clone)]
pub struct AppState {
    pub(crate) pool: DbPool,
    pub(crate) attachment_dir: PathBuf,
    #[cfg(not(debug_assertions))]
    pub(crate) frontend_dir: PathBuf,
    pub(crate) oidc_provider: Option<Arc<OidcProvider>>,
    pub(crate) auth_config: AuthConfig,
}

impl AppState {
    pub fn new(
        pool: DbPool,
        attachment_dir: PathBuf,
        #[cfg(not(debug_assertions))] frontend_dir: PathBuf,
        oidc_provider: Option<Arc<OidcProvider>>,
        auth_config: AuthConfig,
    ) -> Self {
        Self {
            pool,
            attachment_dir,
            #[cfg(not(debug_assertions))]
            frontend_dir,
            oidc_provider,
            auth_config,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_boolean;

    #[test]
    fn parses_boolean_environment_values_case_insensitively() {
        assert!(parse_boolean("ENABLE_REGISTRATION", "true").unwrap());
        assert!(!parse_boolean("ENABLE_REGISTRATION", "FALSE").unwrap());
        assert!(parse_boolean("ENABLE_REGISTRATION", "yes").is_err());
    }
}
