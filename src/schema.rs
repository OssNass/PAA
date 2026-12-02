diesel::table! {
    app_users (id) {
        id -> BigInt,
        full_name -> Nullable<Text>,
        email -> Nullable<Text>,
        password_hash -> Nullable<Text>,
        oidc_issuer -> Nullable<Text>,
        oidc_subject -> Nullable<Text>,
        preferred_language -> Text,
        locale -> Text,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    auth_sessions (id) {
        id -> BigInt,
        user_id -> BigInt,
        refresh_token_hash -> Binary,
        device_name -> Nullable<Text>,
        created_at -> Timestamptz,
        last_used_at -> Timestamptz,
        expires_at -> Timestamptz,
        revoked_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    oidc_login_states (state_hash) {
        state_hash -> Binary,
        nonce -> Text,
        pkce_verifier -> Text,
        expires_at -> Timestamptz,
    }
}

diesel::table! {
    accounts (id) {
        id -> BigInt,
        user_id -> BigInt,
        name -> Text,
        kind -> Text,
        currency -> Varchar,
        initial_balance -> Numeric,
        bank_name -> Nullable<Text>,
        account_number -> Nullable<Text>,
        application_name -> Nullable<Text>,
        external_id -> Nullable<Text>,
        created_at -> Timestamptz,
        icon_base64 -> Nullable<Text>,
    }
}

diesel::table! {
    categories (id) {
        id -> BigInt,
        user_id -> BigInt,
        name -> Text,
        icon_base64 -> Nullable<Text>,
        parent_id -> Nullable<BigInt>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    payees (id) {
        id -> BigInt,
        user_id -> BigInt,
        name -> Text,
        last_associated_category_id -> Nullable<BigInt>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    transactions (id) {
        id -> BigInt,
        user_id -> BigInt,
        kind -> Text,
        account_id -> Nullable<BigInt>,
        source_account_id -> Nullable<BigInt>,
        target_account_id -> Nullable<BigInt>,
        amount -> Numeric,
        target_amount -> Nullable<Numeric>,
        category_id -> Nullable<BigInt>,
        payee_id -> Nullable<BigInt>,
        description -> Nullable<Text>,
        occurred_at -> Timestamptz,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    attachments (id) {
        id -> BigInt,
        user_id -> BigInt,
        transaction_id -> BigInt,
        original_filename -> Text,
        content_type -> Text,
        storage_name -> Text,
        size_bytes -> Int8,
        created_at -> Timestamptz,
    }
}

diesel::joinable!(attachments -> transactions (transaction_id));
diesel::joinable!(auth_sessions -> app_users (user_id));
diesel::joinable!(payees -> categories (last_associated_category_id));
diesel::joinable!(transactions -> categories (category_id));
diesel::joinable!(transactions -> payees (payee_id));

diesel::allow_tables_to_appear_in_same_query!(
    accounts,
    app_users,
    auth_sessions,
    categories,
    oidc_login_states,
    payees,
    transactions,
    attachments
);
