CREATE TABLE IF NOT EXISTS tsid_id_registry (
    id BIGINT PRIMARY KEY
);

CREATE OR REPLACE FUNCTION tsid_id() RETURNS BIGINT AS
$$
DECLARE
    C_MILLI_PREC BIGINT := 10 ^ 3;
    C_RANDOM_LEN BIGINT := 2 ^ 22;
    C_TSID_EPOCH BIGINT := 1577836800;
    generated_id BIGINT;
BEGIN
    LOOP
        generated_id :=
            ((floor((extract('epoch' from clock_timestamp()) - C_TSID_EPOCH) * C_MILLI_PREC) *
              C_RANDOM_LEN)::BIGINT) + (floor(random() * C_RANDOM_LEN)::BIGINT);
        BEGIN
            INSERT INTO tsid_id_registry (id) VALUES (generated_id);
            RETURN generated_id;
        EXCEPTION WHEN unique_violation THEN
            NULL;
        END;
    END LOOP;
END
$$
LANGUAGE plpgsql;

CREATE TABLE IF NOT EXISTS app_users (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    full_name TEXT,
    email TEXT,
    password_hash TEXT,
    oidc_issuer TEXT,
    oidc_subject TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (email IS NOT NULL AND password_hash IS NOT NULL)
        OR (oidc_issuer IS NOT NULL AND oidc_subject IS NOT NULL)
    )
);
ALTER TABLE app_users ADD COLUMN IF NOT EXISTS full_name TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS app_users_email_lower_unique_idx
    ON app_users (lower(email))
    WHERE email IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS app_users_oidc_identity_unique_idx
    ON app_users (oidc_issuer, oidc_subject)
    WHERE oidc_issuer IS NOT NULL AND oidc_subject IS NOT NULL;

CREATE TABLE IF NOT EXISTS accounts (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('checking', 'savings', 'cash', 'virtual')),
    currency VARCHAR(3) NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    bank_name TEXT,
    account_number TEXT,
    application_name TEXT,
    external_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (kind IN ('checking', 'savings')
            AND bank_name IS NOT NULL AND length(trim(bank_name)) > 0
            AND account_number IS NOT NULL AND length(trim(account_number)) > 0
            AND application_name IS NULL AND external_id IS NULL)
        OR (kind = 'virtual'
            AND application_name IS NOT NULL AND length(trim(application_name)) > 0
            AND external_id IS NOT NULL AND length(trim(external_id)) > 0
            AND bank_name IS NULL AND account_number IS NULL)
        OR (kind = 'cash'
            AND bank_name IS NULL AND account_number IS NULL
            AND application_name IS NULL AND external_id IS NULL)
    ),
    UNIQUE (id, user_id)
);

CREATE TABLE IF NOT EXISTS categories (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    icon_base64 TEXT,
    parent_id BIGINT REFERENCES categories(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (parent_id IS NULL OR parent_id <> id),
    UNIQUE (id, user_id)
);

CREATE TABLE IF NOT EXISTS payees (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    last_associated_category_id BIGINT REFERENCES categories(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (id, user_id)
);

CREATE TABLE IF NOT EXISTS transactions (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('income', 'expense', 'transfer')),
    account_id BIGINT,
    source_account_id BIGINT,
    target_account_id BIGINT,
    amount NUMERIC NOT NULL CHECK (amount > 0),
    target_amount NUMERIC CHECK (target_amount > 0),
    category_id BIGINT,
    payee_id BIGINT,
    description TEXT,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (kind IN ('income', 'expense')
            AND account_id IS NOT NULL
            AND source_account_id IS NULL AND target_account_id IS NULL
            AND target_amount IS NULL
            AND category_id IS NOT NULL AND payee_id IS NOT NULL)
        OR (kind = 'transfer'
            AND account_id IS NULL
            AND source_account_id IS NOT NULL AND target_account_id IS NOT NULL
            AND source_account_id <> target_account_id
            AND target_amount IS NOT NULL
            AND category_id IS NULL AND payee_id IS NULL)
    ),
    UNIQUE (id, user_id),
    FOREIGN KEY (account_id, user_id) REFERENCES accounts(id, user_id) ON DELETE RESTRICT,
    FOREIGN KEY (source_account_id, user_id) REFERENCES accounts(id, user_id) ON DELETE RESTRICT,
    FOREIGN KEY (target_account_id, user_id) REFERENCES accounts(id, user_id) ON DELETE RESTRICT,
    FOREIGN KEY (category_id, user_id) REFERENCES categories(id, user_id) ON DELETE RESTRICT,
    FOREIGN KEY (payee_id, user_id) REFERENCES payees(id, user_id) ON DELETE RESTRICT
);

CREATE TABLE IF NOT EXISTS attachments (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    transaction_id BIGINT NOT NULL,
    original_filename TEXT NOT NULL,
    content_type TEXT NOT NULL CHECK (
        content_type IN (
            'application/pdf', 'image/jpeg', 'image/png',
            'image/gif', 'image/webp'
        )
    ),
    storage_name TEXT NOT NULL UNIQUE,
    size_bytes BIGINT NOT NULL CHECK (size_bytes > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (transaction_id, user_id) REFERENCES transactions(id, user_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS auth_sessions (
    id BIGINT PRIMARY KEY DEFAULT tsid_id(),
    user_id BIGINT NOT NULL REFERENCES app_users(id) ON DELETE CASCADE,
    refresh_token_hash BYTEA NOT NULL UNIQUE,
    device_name TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS oidc_login_states (
    state_hash BYTEA PRIMARY KEY,
    nonce TEXT NOT NULL,
    pkce_verifier TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM accounts WHERE user_id IS NULL)
        OR EXISTS (SELECT 1 FROM categories WHERE user_id IS NULL)
        OR EXISTS (SELECT 1 FROM payees WHERE user_id IS NULL)
        OR EXISTS (SELECT 1 FROM transactions WHERE user_id IS NULL)
        OR EXISTS (SELECT 1 FROM attachments WHERE user_id IS NULL)
    THEN
        RAISE EXCEPTION
            'finance rows with NULL user_id exist; assign each row to its owner before applying this migration';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'auth_sessions'
          AND column_name = 'token_hash'
    ) AND NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'auth_sessions'
          AND column_name = 'refresh_token_hash'
    ) THEN
        ALTER TABLE auth_sessions RENAME COLUMN token_hash TO refresh_token_hash;
        DELETE FROM auth_sessions;
    END IF;
END
$$;

ALTER TABLE accounts ALTER COLUMN user_id SET NOT NULL;
ALTER TABLE categories ALTER COLUMN user_id SET NOT NULL;
ALTER TABLE payees ALTER COLUMN user_id SET NOT NULL;
ALTER TABLE transactions ALTER COLUMN user_id SET NOT NULL;
ALTER TABLE attachments ALTER COLUMN user_id SET NOT NULL;
ALTER TABLE auth_sessions ALTER COLUMN refresh_token_hash SET NOT NULL;

CREATE INDEX IF NOT EXISTS accounts_user_id_idx ON accounts (user_id);
CREATE INDEX IF NOT EXISTS categories_user_id_idx ON categories (user_id);
CREATE INDEX IF NOT EXISTS categories_parent_id_idx ON categories (parent_id);
CREATE INDEX IF NOT EXISTS payees_user_id_idx ON payees (user_id);
CREATE INDEX IF NOT EXISTS payees_last_associated_category_id_idx
    ON payees (last_associated_category_id);
CREATE INDEX IF NOT EXISTS transactions_user_id_idx ON transactions (user_id, occurred_at DESC);
CREATE INDEX IF NOT EXISTS transactions_account_id_idx ON transactions (account_id);
CREATE INDEX IF NOT EXISTS transactions_source_account_id_idx ON transactions (source_account_id);
CREATE INDEX IF NOT EXISTS transactions_target_account_id_idx ON transactions (target_account_id);
CREATE INDEX IF NOT EXISTS transactions_category_id_idx ON transactions (category_id);
CREATE INDEX IF NOT EXISTS transactions_payee_id_idx ON transactions (payee_id);
CREATE INDEX IF NOT EXISTS attachments_user_id_idx ON attachments (user_id);
CREATE INDEX IF NOT EXISTS attachments_transaction_id_idx ON attachments (transaction_id);
CREATE INDEX IF NOT EXISTS auth_sessions_user_id_idx ON auth_sessions (user_id);
CREATE INDEX IF NOT EXISTS auth_sessions_expires_at_idx ON auth_sessions (expires_at);
