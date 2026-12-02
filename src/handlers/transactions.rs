use crate::tsid::Tsid;
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bigdecimal::BigDecimal;
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::AuthUser,
    db::run_db,
    error::ApiError,
    schema::{accounts, categories, payees, transactions},
    state::AppState,
};

use super::owned_api::OwnedApi;

#[derive(Queryable, Selectable, Identifiable, Serialize, ToSchema)]
#[diesel(table_name = transactions)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct Transaction {
    #[schema(value_type = String, example = "1234567890123")]
    pub(crate) id: Tsid,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    user_id: Tsid,
    pub(crate) kind: String,
    #[schema(value_type = Option<String>)]
    pub(crate) account_id: Option<Tsid>,
    #[schema(value_type = Option<String>)]
    pub(crate) source_account_id: Option<Tsid>,
    #[schema(value_type = Option<String>)]
    pub(crate) target_account_id: Option<Tsid>,
    #[schema(value_type = String, example = "125.50")]
    pub(crate) amount: BigDecimal,
    #[schema(value_type = Option<String>)]
    pub(crate) target_amount: Option<BigDecimal>,
    #[schema(value_type = Option<String>)]
    pub(crate) category_id: Option<Tsid>,
    #[schema(value_type = Option<String>)]
    pub(crate) payee_id: Option<Tsid>,
    pub(crate) description: Option<String>,
    pub(crate) occurred_at: DateTime<Utc>,
    pub(crate) created_at: DateTime<Utc>,
}

#[derive(Insertable)]
#[diesel(table_name = transactions)]
struct NewTransaction {
    user_id: Tsid,
    kind: String,
    account_id: Option<Tsid>,
    source_account_id: Option<Tsid>,
    target_account_id: Option<Tsid>,
    amount: BigDecimal,
    target_amount: Option<BigDecimal>,
    category_id: Option<Tsid>,
    payee_id: Option<Tsid>,
    description: Option<String>,
    occurred_at: DateTime<Utc>,
}

#[derive(AsChangeset)]
#[diesel(table_name = transactions)]
struct TransactionChangeset {
    kind: String,
    account_id: Option<Option<Tsid>>,
    source_account_id: Option<Option<Tsid>>,
    target_account_id: Option<Option<Tsid>>,
    amount: BigDecimal,
    target_amount: Option<Option<BigDecimal>>,
    category_id: Option<Option<Tsid>>,
    payee_id: Option<Option<Tsid>>,
    description: Option<Option<String>>,
    occurred_at: DateTime<Utc>,
}

struct TransactionDraft {
    kind: String,
    account_id: Option<Tsid>,
    source_account_id: Option<Tsid>,
    target_account_id: Option<Tsid>,
    amount: BigDecimal,
    target_amount: Option<BigDecimal>,
    category_id: Option<Tsid>,
    payee_id: Option<Tsid>,
    description: Option<String>,
    occurred_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum CreateTransaction {
    Income {
        #[schema(value_type = String, example = "1234567890123")]
        account_id: Tsid,
        amount: String,
        #[schema(value_type = String, example = "1234567890123")]
        category_id: Tsid,
        #[schema(value_type = String, example = "1234567890123")]
        payee_id: Tsid,
        description: Option<String>,
        occurred_at: Option<DateTime<Utc>>,
    },
    Expense {
        #[schema(value_type = String, example = "1234567890123")]
        account_id: Tsid,
        amount: String,
        #[schema(value_type = String, example = "1234567890123")]
        category_id: Tsid,
        #[schema(value_type = String, example = "1234567890123")]
        payee_id: Tsid,
        description: Option<String>,
        occurred_at: Option<DateTime<Utc>>,
    },
    Transfer {
        #[schema(value_type = String, example = "1234567890123")]
        source_account_id: Tsid,
        #[schema(value_type = String, example = "1234567890123")]
        target_account_id: Tsid,
        amount: String,
        target_amount: String,
        description: Option<String>,
        occurred_at: Option<DateTime<Utc>>,
    },
}

fn parse_amount(value: &str) -> Result<BigDecimal, ApiError> {
    let amount = value
        .parse::<BigDecimal>()
        .map_err(|_| ApiError::bad_request("amount must be a valid decimal string"))?;
    if amount <= 0 {
        return Err(ApiError::bad_request("amount must be greater than zero"));
    }
    Ok(amount)
}

fn clean_description(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim().to_owned();
        (!trimmed.is_empty()).then_some(trimmed)
    })
}

fn account_exists(
    connection: &mut PgConnection,
    id: Tsid,
    user_id: Tsid,
) -> Result<bool, ApiError> {
    accounts::table
        .find(id)
        .filter(accounts::user_id.eq(user_id))
        .select(accounts::id)
        .first::<Tsid>(connection)
        .optional()
        .map(|account| account.is_some())
        .map_err(ApiError::from_database)
}

fn category_exists(
    connection: &mut PgConnection,
    id: Tsid,
    user_id: Tsid,
) -> Result<bool, ApiError> {
    categories::table
        .find(id)
        .filter(categories::user_id.eq(user_id))
        .select(categories::id)
        .first::<Tsid>(connection)
        .optional()
        .map(|category| category.is_some())
        .map_err(ApiError::from_database)
}

fn payee_exists(connection: &mut PgConnection, id: Tsid, user_id: Tsid) -> Result<bool, ApiError> {
    payees::table
        .find(id)
        .filter(payees::user_id.eq(user_id))
        .select(payees::id)
        .first::<Tsid>(connection)
        .optional()
        .map(|payee| payee.is_some())
        .map_err(ApiError::from_database)
}

fn make_income_or_expense(
    kind: &str,
    account_id: Tsid,
    amount: String,
    category_id: Tsid,
    payee_id: Tsid,
    description: Option<String>,
    occurred_at: Option<DateTime<Utc>>,
) -> Result<TransactionDraft, ApiError> {
    Ok(TransactionDraft {
        kind: kind.to_owned(),
        account_id: Some(account_id),
        source_account_id: None,
        target_account_id: None,
        amount: parse_amount(&amount)?,
        target_amount: None,
        category_id: Some(category_id),
        payee_id: Some(payee_id),
        description: clean_description(description),
        occurred_at: occurred_at.unwrap_or_else(Utc::now),
    })
}

fn validate_transaction(
    input: CreateTransaction,
    connection: &mut diesel::PgConnection,
    user_id: Tsid,
) -> Result<TransactionDraft, ApiError> {
    match input {
        CreateTransaction::Income {
            account_id,
            amount,
            category_id,
            payee_id,
            description,
            occurred_at,
        } => validate_income_or_expense(
            "income",
            account_id,
            amount,
            category_id,
            payee_id,
            description,
            occurred_at,
            connection,
            user_id,
        ),
        CreateTransaction::Expense {
            account_id,
            amount,
            category_id,
            payee_id,
            description,
            occurred_at,
        } => validate_income_or_expense(
            "expense",
            account_id,
            amount,
            category_id,
            payee_id,
            description,
            occurred_at,
            connection,
            user_id,
        ),
        CreateTransaction::Transfer {
            source_account_id,
            target_account_id,
            amount,
            target_amount,
            description,
            occurred_at,
        } => {
            if source_account_id == target_account_id {
                return Err(ApiError::bad_request(
                    "source and target accounts must be different",
                ));
            }
            if !account_exists(connection, source_account_id, user_id)?
                || !account_exists(connection, target_account_id, user_id)?
            {
                return Err(ApiError::not_found("source or target account not found"));
            }
            Ok(TransactionDraft {
                kind: "transfer".to_owned(),
                account_id: None,
                source_account_id: Some(source_account_id),
                target_account_id: Some(target_account_id),
                amount: parse_amount(&amount)?,
                target_amount: Some(parse_amount(&target_amount)?),
                category_id: None,
                payee_id: None,
                description: clean_description(description),
                occurred_at: occurred_at.unwrap_or_else(Utc::now),
            })
        }
    }
}

fn validate_income_or_expense(
    kind: &str,
    account_id: Tsid,
    amount: String,
    category_id: Tsid,
    payee_id: Tsid,
    description: Option<String>,
    occurred_at: Option<DateTime<Utc>>,
    connection: &mut diesel::PgConnection,
    user_id: Tsid,
) -> Result<TransactionDraft, ApiError> {
    let transaction = make_income_or_expense(
        kind,
        account_id,
        amount,
        category_id,
        payee_id,
        description,
        occurred_at,
    )?;
    if !account_exists(connection, account_id, user_id)?
        || !category_exists(connection, category_id, user_id)?
        || !payee_exists(connection, payee_id, user_id)?
    {
        return Err(ApiError::not_found("account, category, or payee not found"));
    }
    Ok(transaction)
}

#[utoipa::path(
    post,
    path = "/transactions",
    request_body = CreateTransaction,
    responses(
        (status = 201, description = "Transaction created", body = Transaction),
        (status = 400, description = "Invalid transaction data"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Referenced account, category, or payee not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Transactions"
)]
pub(crate) async fn create_transaction(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(input): Json<CreateTransaction>,
) -> Result<(StatusCode, Json<Transaction>), ApiError> {
    let draft = run_db(state.pool.clone(), move |connection| {
        validate_transaction(input, connection, user.user_id)
    })
    .await?;
    let new_transaction = NewTransaction {
        user_id: user.user_id,
        kind: draft.kind,
        account_id: draft.account_id,
        source_account_id: draft.source_account_id,
        target_account_id: draft.target_account_id,
        amount: draft.amount,
        target_amount: draft.target_amount,
        category_id: draft.category_id,
        payee_id: draft.payee_id,
        description: draft.description,
        occurred_at: draft.occurred_at,
    };

    let transaction = run_db(state.pool, move |connection| {
        connection.transaction(|connection| {
            let transaction = diesel::insert_into(transactions::table)
                .values(&new_transaction)
                .returning(Transaction::as_returning())
                .get_result(connection)
                .map_err(ApiError::from_database)?;
            if let (Some(category_id), Some(payee_id)) =
                (transaction.category_id, transaction.payee_id)
            {
                diesel::update(
                    payees::table
                        .find(payee_id)
                        .filter(payees::user_id.eq(user.user_id)),
                )
                .set(payees::last_associated_category_id.eq(Some(category_id)))
                .execute(connection)
                .map_err(ApiError::from_database)?;
            }
            Ok(transaction)
        })
    })
    .await?;
    Ok((StatusCode::CREATED, Json(transaction)))
}

#[utoipa::path(
    put,
    path = "/transactions/{id}",
    params(("id" = String, Path, description = "Transaction TSID")),
    request_body = CreateTransaction,
    responses(
        (status = 200, description = "Transaction updated", body = Transaction),
        (status = 400, description = "Invalid transaction data"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Transaction or a referenced resource not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Transactions"
)]
pub(crate) async fn update_transaction(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
    Json(input): Json<CreateTransaction>,
) -> Result<Json<Transaction>, ApiError> {
    let draft = run_db(state.pool.clone(), move |connection| {
        validate_transaction(input, connection, user.user_id)
    })
    .await?;
    let changes = TransactionChangeset {
        kind: draft.kind,
        account_id: Some(draft.account_id),
        source_account_id: Some(draft.source_account_id),
        target_account_id: Some(draft.target_account_id),
        amount: draft.amount,
        target_amount: Some(draft.target_amount),
        category_id: Some(draft.category_id),
        payee_id: Some(draft.payee_id),
        description: Some(draft.description),
        occurred_at: draft.occurred_at,
    };
    let transaction = run_db(state.pool, move |connection| {
        connection.transaction(|connection| {
            let transaction = diesel::update(
                transactions::table
                    .find(id)
                    .filter(transactions::user_id.eq(user.user_id)),
            )
            .set(&changes)
            .returning(Transaction::as_returning())
            .get_result(connection)
            .map_err(ApiError::from_database)?;
            if let (Some(category_id), Some(payee_id)) =
                (transaction.category_id, transaction.payee_id)
            {
                diesel::update(
                    payees::table
                        .find(payee_id)
                        .filter(payees::user_id.eq(user.user_id)),
                )
                .set(payees::last_associated_category_id.eq(Some(category_id)))
                .execute(connection)
                .map_err(ApiError::from_database)?;
            }
            Ok(transaction)
        })
    })
    .await?;
    Ok(Json(transaction))
}

#[derive(Deserialize, IntoParams)]
pub(crate) struct TransactionFilters {
    #[param(value_type = Option<String>, example = "1234567890123")]
    account_id: Option<Tsid>,
    #[param(example = "expense")]
    kind: Option<String>,
    #[param(value_type = Option<String>, example = "1234567890123")]
    category_id: Option<Tsid>,
    #[param(value_type = Option<String>, example = "1234567890123")]
    payee_id: Option<Tsid>,
    #[param(example = "2026-01-01")]
    from: Option<NaiveDate>,
    #[param(example = "2026-12-31")]
    to: Option<NaiveDate>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/transactions",
    params(TransactionFilters),
    responses(
        (status = 200, description = "Transactions for the authenticated user", body = [Transaction]),
        (status = 400, description = "Invalid transaction filters"),
        (status = 401, description = "Authentication required")
    ),
    security(("BearerAuth" = [])),
    tag = "Transactions"
)]
pub(crate) async fn list_transactions(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(filters): Query<TransactionFilters>,
) -> Result<Json<Vec<Transaction>>, ApiError> {
    if filters
        .kind
        .as_ref()
        .is_some_and(|kind| !matches!(kind.as_str(), "income" | "expense" | "transfer"))
    {
        return Err(ApiError::bad_request(
            "kind must be income, expense, or transfer",
        ));
    }
    if filters
        .from
        .zip(filters.to)
        .is_some_and(|(from, to)| from > to)
    {
        return Err(ApiError::bad_request(
            "from date must be on or before to date",
        ));
    }

    let result = run_db(state.pool, move |connection| {
        let mut query = transactions::table
            .filter(transactions::user_id.eq(user.user_id))
            .select(Transaction::as_select())
            .into_boxed::<diesel::pg::Pg>();
        if let Some(account_id) = filters.account_id {
            query = query.filter(
                transactions::account_id
                    .eq(account_id)
                    .or(transactions::source_account_id.eq(account_id))
                    .or(transactions::target_account_id.eq(account_id)),
            );
        }
        if let Some(kind) = filters.kind {
            query = query.filter(transactions::kind.eq(kind));
        }
        if let Some(category_id) = filters.category_id {
            query = query.filter(transactions::category_id.eq(category_id));
        }
        if let Some(payee_id) = filters.payee_id {
            query = query.filter(transactions::payee_id.eq(payee_id));
        }
        if let Some(from) = filters.from {
            query =
                query.filter(transactions::occurred_at.ge(from.and_time(NaiveTime::MIN).and_utc()));
        }
        if let Some(to) = filters.to.and_then(|date| date.succ_opt()) {
            query =
                query.filter(transactions::occurred_at.lt(to.and_time(NaiveTime::MIN).and_utc()));
        }
        query
            .order(transactions::occurred_at.desc())
            .limit(filters.limit.unwrap_or(50).clamp(1, 100))
            .offset(filters.offset.unwrap_or(0).max(0))
            .load(connection)
            .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(result))
}

#[utoipa::path(
    get,
    path = "/transactions/{id}",
    params(("id" = String, Path, description = "Transaction TSID")),
    responses(
        (status = 200, description = "Transaction details", body = Transaction),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Transaction not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Transactions"
)]
pub(crate) async fn get_transaction(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Tsid>,
) -> Result<Json<Transaction>, ApiError> {
    OwnedApi::new(state.pool, user.user_id)
        .get(id, |connection, id, user_id| {
            transactions::table
                .find(id)
                .filter(transactions::user_id.eq(user_id))
                .select(Transaction::as_select())
                .first(connection)
                .map_err(ApiError::from_database)
        })
        .await
}
