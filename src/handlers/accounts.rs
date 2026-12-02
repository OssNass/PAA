use crate::tsid::Tsid;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use bigdecimal::BigDecimal;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::categories::validate_icon;
use super::owned_api::OwnedApi;
use super::transactions::Transaction;
use crate::{
    auth::AuthUser,
    db::run_db,
    error::ApiError,
    schema::{accounts, transactions},
    state::AppState,
};

#[derive(Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum AccountKind {
    Checking,
    Savings,
    Cash,
    Virtual,
}

impl AccountKind {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Savings => "savings",
            Self::Cash => "cash",
            Self::Virtual => "virtual",
        }
    }
}

#[derive(Queryable, Selectable, Identifiable, Serialize, ToSchema)]
#[diesel(table_name = accounts)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct Account {
    #[schema(value_type = String, example = "1234567890123")]
    id: Tsid,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    user_id: Tsid,
    #[schema(example = "Everyday account")]
    name: String,
    kind: String,
    #[schema(example = "EUR")]
    currency: String,
    #[schema(value_type = String, example = "100.00")]
    initial_balance: BigDecimal,
    bank_name: Option<String>,
    account_number: Option<String>,
    application_name: Option<String>,
    external_id: Option<String>,
    created_at: DateTime<Utc>,
    icon_base64: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct CreateAccount {
    name: String,
    kind: AccountKind,
    currency: String,
    #[serde(default = "zero_balance")]
    initial_balance: String,
    bank_name: Option<String>,
    account_number: Option<String>,
    application_name: Option<String>,
    external_id: Option<String>,
    icon_base64: Option<String>,
}

#[derive(Insertable)]
#[diesel(table_name = accounts)]
struct NewAccount {
    user_id: Tsid,
    name: String,
    kind: String,
    currency: String,
    initial_balance: BigDecimal,
    bank_name: Option<String>,
    account_number: Option<String>,
    application_name: Option<String>,
    external_id: Option<String>,
    icon_base64: Option<String>,
}

#[derive(AsChangeset)]
#[diesel(table_name = accounts)]
struct AccountChangeset {
    name: String,
    kind: String,
    currency: String,
    initial_balance: Option<BigDecimal>,
    bank_name: Option<Option<String>>,
    account_number: Option<Option<String>>,
    application_name: Option<Option<String>>,
    external_id: Option<Option<String>>,
    icon_base64: Option<Option<String>>,
}

fn trim_optional(value: Option<String>) -> Option<String> {
    value.map(|item| item.trim().to_owned())
}

fn nonempty(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|item| !item.is_empty())
}

fn zero_balance() -> String {
    "0".to_owned()
}

fn parse_initial_balance(value: &str) -> Result<BigDecimal, ApiError> {
    value
        .trim()
        .parse::<BigDecimal>()
        .map_err(|_| ApiError::bad_request("initial_balance must be a valid decimal string"))
}

fn account_fields(
    input: CreateAccount,
) -> Result<
    (
        String,
        String,
        String,
        BigDecimal,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ),
    ApiError,
> {
    let name = input.name.trim().to_owned();
    let currency = input.currency.trim().to_ascii_uppercase();
    let initial_balance = parse_initial_balance(&input.initial_balance)?;
    let bank_name = trim_optional(input.bank_name);
    let account_number = trim_optional(input.account_number);
    let application_name = trim_optional(input.application_name);
    let external_id = trim_optional(input.external_id);
    let icon_base64 = validate_icon(input.icon_base64)?;

    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(ApiError::bad_request(
            "currency must be a three-letter ISO currency code",
        ));
    }
    match input.kind {
        AccountKind::Checking | AccountKind::Savings => {
            if !nonempty(&bank_name) || !nonempty(&account_number) {
                return Err(ApiError::bad_request(
                    "checking and savings accounts require bank_name and account_number",
                ));
            }
            if application_name.is_some() || external_id.is_some() {
                return Err(ApiError::bad_request(
                    "bank accounts cannot have virtual account details",
                ));
            }
        }
        AccountKind::Virtual => {
            if !nonempty(&application_name) || !nonempty(&external_id) {
                return Err(ApiError::bad_request(
                    "virtual accounts require application_name and external_id",
                ));
            }
            if bank_name.is_some() || account_number.is_some() {
                return Err(ApiError::bad_request(
                    "virtual accounts cannot have bank details",
                ));
            }
        }
        AccountKind::Cash => {
            if bank_name.is_some()
                || account_number.is_some()
                || application_name.is_some()
                || external_id.is_some()
            {
                return Err(ApiError::bad_request(
                    "cash accounts cannot have bank or virtual account details",
                ));
            }
        }
    }
    Ok((
        name,
        input.kind.as_str().to_owned(),
        currency,
        initial_balance,
        bank_name,
        account_number,
        application_name,
        external_id,
        icon_base64,
    ))
}

#[utoipa::path(
    get,
    path = "/accounts",
    responses(
        (status = 200, description = "Accounts owned by the authenticated user", body = [Account]),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Accounts"
)]
pub(crate) async fn list_accounts(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<Account>>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .list(|connection, user_id| {
            accounts::table
                .filter(accounts::user_id.eq(user_id))
                .order(accounts::created_at.asc())
                .select(Account::as_select())
                .load(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    post,
    path = "/accounts",
    request_body = CreateAccount,
    responses(
        (status = 201, description = "Account created", body = Account),
        (status = 400, description = "Invalid account data"),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Accounts"
)]
pub(crate) async fn create_account(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<CreateAccount>,
) -> Result<(StatusCode, Json<Account>), ApiError> {
    let (
        name,
        kind,
        currency,
        initial_balance,
        bank_name,
        account_number,
        application_name,
        external_id,
        icon_base64,
    ) = account_fields(input)?;

    let new_account = NewAccount {
        user_id: user.user_id,
        name,
        kind,
        currency,
        initial_balance,
        bank_name,
        account_number,
        application_name,
        external_id,
        icon_base64,
    };
    OwnedApi::new(state.pool, user.user_id)
        .create(move |connection, _user_id| {
            diesel::insert_into(accounts::table)
                .values(&new_account)
                .returning(Account::as_returning())
                .get_result(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[utoipa::path(
    put,
    path = "/accounts/{id}",
    params(("id" = String, Path, description = "Account TSID")),
    request_body = CreateAccount,
    responses(
        (status = 200, description = "Account updated", body = Account),
        (status = 400, description = "Invalid account data"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Account not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Accounts"
)]
pub(crate) async fn update_account(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
    Json(input): Json<CreateAccount>,
) -> Result<Json<Account>, ApiError> {
    let (
        name,
        kind,
        currency,
        initial_balance,
        bank_name,
        account_number,
        application_name,
        external_id,
        icon_base64,
    ) = account_fields(input)?;
    let changes = AccountChangeset {
        name,
        kind,
        currency,
        initial_balance: Some(initial_balance),
        bank_name: Some(bank_name),
        account_number: Some(account_number),
        application_name: Some(application_name),
        external_id: Some(external_id),
        icon_base64: Some(icon_base64),
    };
    let account = run_db(state.pool, move |connection| {
        diesel::update(
            accounts::table
                .find(id)
                .filter(accounts::user_id.eq(user.user_id)),
        )
        .set(&changes)
        .returning(Account::as_returning())
        .get_result(connection)
        .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(account))
}

#[utoipa::path(
    get,
    path = "/accounts/{id}",
    params(("id" = String, Path, description = "Account TSID")),
    responses(
        (status = 200, description = "Account details", body = Account),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Account not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Accounts"
)]
pub(crate) async fn get_account(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
) -> Result<Json<Account>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .get(id, |connection, id, user_id| {
            accounts::table
                .find(id)
                .filter(accounts::user_id.eq(user_id))
                .select(Account::as_select())
                .first(connection)
                .map_err(ApiError::from_database)
        })
        .await
}

#[derive(Serialize, ToSchema)]
pub(crate) struct AccountBalance {
    #[schema(value_type = String, example = "1234567890123")]
    account_id: Tsid,
    currency: String,
    #[schema(value_type = String, example = "123.45")]
    balance: BigDecimal,
}

#[utoipa::path(
    get,
    path = "/accounts/{id}/balance",
    params(("id" = String, Path, description = "Account TSID")),
    responses(
        (status = 200, description = "Account balance in its currency", body = AccountBalance),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Account not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Accounts"
)]
pub(crate) async fn get_account_balance(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
) -> Result<Json<AccountBalance>, ApiError> {
    let balance = run_db(state.pool, move |connection| {
        let account = accounts::table
            .find(id)
            .filter(accounts::user_id.eq(user.user_id))
            .select(Account::as_select())
            .first::<Account>(connection)
            .map_err(ApiError::from_database)?;
        let entries = transactions::table
            .filter(transactions::user_id.eq(user.user_id))
            .filter(
                transactions::account_id
                    .eq(id)
                    .or(transactions::source_account_id.eq(id))
                    .or(transactions::target_account_id.eq(id)),
            )
            .select(Transaction::as_select())
            .load::<Transaction>(connection)
            .map_err(ApiError::from_database)?;

        let mut total = account.initial_balance.clone();
        for transaction in entries {
            match transaction.kind.as_str() {
                "income" if transaction.account_id == Some(id) => total += transaction.amount,
                "expense" if transaction.account_id == Some(id) => total -= transaction.amount,
                "transfer" if transaction.source_account_id == Some(id) => {
                    total -= transaction.amount
                }
                "transfer" if transaction.target_account_id == Some(id) => {
                    total += transaction.target_amount.ok_or_else(ApiError::internal)?
                }
                _ => {}
            }
        }
        Ok(AccountBalance {
            account_id: id,
            currency: account.currency,
            balance: total,
        })
    })
    .await?;
    Ok(Json(balance))
}

#[cfg(test)]
mod tests {
    use super::{parse_initial_balance, zero_balance};

    #[test]
    fn parses_signed_initial_balances() {
        assert_eq!(
            parse_initial_balance(" -10.25 ").unwrap().to_string(),
            "-10.25"
        );
        assert_eq!(parse_initial_balance("0").unwrap().to_string(), "0");
    }

    #[test]
    fn rejects_invalid_initial_balances() {
        assert!(parse_initial_balance("").is_err());
        assert!(parse_initial_balance("not-a-number").is_err());
        assert_eq!(zero_balance(), "0");
    }
}
