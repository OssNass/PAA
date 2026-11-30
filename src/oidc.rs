use std::{env, sync::Arc};

use openidconnect::{
    ClientId, ClientSecret, EndpointMaybeSet, EndpointNotSet, EndpointSet, IssuerUrl, RedirectUrl,
    core::{CoreClient, CoreProviderMetadata},
};

pub type ConfiguredClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointMaybeSet,
>;

#[derive(Clone)]
pub struct OidcProvider {
    pub client: ConfiguredClient,
    pub http_client: reqwest::blocking::Client,
    pub issuer: String,
}

impl OidcProvider {
    pub fn from_env() -> Result<Option<Arc<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        let issuer = optional_env("OIDC_ISSUER_URL");
        let client_id = optional_env("OIDC_CLIENT_ID");
        let client_secret = optional_env("OIDC_CLIENT_SECRET");
        let redirect_url = optional_env("OIDC_REDIRECT_URL");
        let values = [issuer, client_id, client_secret, redirect_url];

        if values.iter().all(Option::is_none) {
            return Ok(None);
        }
        if values.iter().any(Option::is_none) {
            return Err("configure all OIDC_* settings or none".into());
        }

        let [
            Some(issuer),
            Some(client_id),
            Some(client_secret),
            Some(redirect_url),
        ] = values
        else {
            unreachable!()
        };
        let http_client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let provider_metadata =
            CoreProviderMetadata::discover(&IssuerUrl::new(issuer.clone())?, &http_client)?;
        let token_url = provider_metadata
            .token_endpoint()
            .ok_or("OIDC discovery document has no token endpoint")?
            .clone();
        let client = CoreClient::from_provider_metadata(
            provider_metadata,
            ClientId::new(client_id),
            Some(ClientSecret::new(client_secret)),
        )
        .set_token_uri(token_url)
        .set_redirect_uri(RedirectUrl::new(redirect_url)?);

        Ok(Some(Arc::new(Self {
            client,
            http_client,
            issuer,
        })))
    }
}

fn optional_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.trim().is_empty())
}
