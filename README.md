# Personal finance API
**VIBE CODED**

A REST API backed by PostgreSQL. Diesel migrations run automatically at startup.
Building on Linux also requires PostgreSQL client development libraries (for
example, `libpq-dev` on Debian/Ubuntu or `postgresql-libs` on Arch/CachyOS).

All resource IDs are PostgreSQL-generated TSIDs stored as `BIGINT` and returned
as decimal strings in JSON to avoid JavaScript integer precision loss. Send IDs
as strings in request bodies and query parameters too.

## Run

Copy `.env.example` to `.env`, set `DATABASE_URL` and a strong `JWT_SECRET`,
then run `cargo run`. The service listens on `127.0.0.1:3000` by default.
Interactive Swagger UI is available at `/swagger-ui`; the OpenAPI document is
available at `/api-docs/openapi.json`.

## Docker

Copy `.env.example` to `.env`, set a strong `JWT_SECRET` and database
credentials, then build and start the complete application:

```sh
docker compose up --build
```

Docker Compose builds the Angular frontend and Rust backend into a versioned
image, starts PostgreSQL, and serves the application at
<http://127.0.0.1:3000/>. Set `PAA_VERSION` in `.env` to select the image tag;
the default in `.env.example` matches the application version. Published images
receive version tags when a `v*` Git tag is pushed. Set `SITE_DOMAIN`,
`POSTGRES_DATA`, and `PAA_DATA` in `.env` for server deployment. PostgreSQL data
and uploaded attachments use the configured host paths.

## Angular frontend

Build the Angular app with `cd frontend && npm install && npm run build`, then
start the API; it serves the built application at <http://127.0.0.1:3000/>.
For frontend development, use `cd frontend && npm start` and open
<http://localhost:4200>; the Angular dev server proxies API requests and Swagger
UI to the backend. See `frontend/README.md` for details.

## Settings

- `LISTEN_ADDR`: bind address (default `127.0.0.1:3000`)
- `ATTACHMENT_DIR`: local directory for uploaded files (default `./uploads`)
- `FRONTEND_DIR`: Angular build output to serve (default `./frontend/dist/frontend/browser`)
- `ENABLE_REGISTRATION`: allow local email/password registration (default `true`);
  set to `false` to disable new local accounts. This does not disable OIDC.
- `ENABLE_PASSWORD_LOGIN`: set to `false` for OIDC-only authentication. This
  disables password login, local registration, and password changes; the service
  requires a configured OIDC provider in this mode.
- `OIDC_BUTTON_CAPTION`: optional custom label for the OIDC sign-in button.
- `RUST_LOG`: tracing filter (default `info`)
- `JWT_SECRET`: required stable signing secret of at least 32 bytes
- `ACCESS_TOKEN_TTL_SECONDS`: JWT access-token lifetime (default `300`)
- `REFRESH_TOKEN_TTL_SECONDS`: rotating refresh-token lifetime (default `1296000`)
- `ARGON2_MEMORY_KIB`, `ARGON2_ITERATIONS`, and `ARGON2_PARALLELISM`:
  Argon2id password-hash parameters (defaults `19456`, `2`, and `1`)
- `OIDC_ISSUER_URL`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, and
  `OIDC_REDIRECT_URL`: configure all four to enable one standards-based OIDC
  provider. For deployment, set `OIDC_REDIRECT_URL` to the public HTTPS
  callback URL and register that exact URL with the identity provider. OIDC
  discovery is used; authorization codes are validated with state, nonce, and
  PKCE.

Accounts of every type accept an initial balance. It is included in the balance
reported by `GET /accounts/{id}/balance` alongside subsequent transactions.

Keep the service bound to localhost unless it is deployed behind suitable
transport security. Generate a strong `JWT_SECRET` (for example with
`openssl rand -base64 48`) and keep it stable across restarts. The API supports
local email/password authentication and, optionally, OIDC. Configure HTTPS at
the reverse proxy for non-local deployments.

Set `ENABLE_REGISTRATION=false` to reject new local email/password registrations
with HTTP 403 and hide the registration option in the frontend. Existing users
can still sign in, and OIDC login and user creation are unaffected.

## Endpoints

- `GET /healthz`
- `GET /auth/config`
- `POST /auth/register`
- `POST /auth/login`
- `POST /auth/refresh`
- `GET /auth/oidc/start` and `GET /auth/oidc/callback` (when OIDC is configured)
- `POST /auth/logout`
- `GET /auth/sessions`
- `DELETE /auth/sessions/{id}`
- `GET, PUT /auth/profile`
- `PUT /auth/password`
- `GET, POST /accounts`
- `GET /accounts/{id}`
- `PUT /accounts/{id}`
- `GET /accounts/{id}/balance`
- `GET, POST /categories`
- `GET /categories/{id}`
- `PUT /categories/{id}`
- `GET, POST /payees`
- `GET /payees/{id}`
- `PUT /payees/{id}`
- `GET, POST /transactions`
- `GET /transactions/{id}`
- `PUT /transactions/{id}`
- `GET, POST /transactions/{transaction_id}/attachments`
- `GET, DELETE /transactions/{transaction_id}/attachments/{attachment_id}`

Simple owner-scoped list, create, and get operations share a generic `OwnedApi`
service, while resource handlers keep their validation and domain-specific
queries. Balances, transfers, authentication, and attachment storage remain
specialized because their behavior differs materially.

Register with JSON containing `full_name`, `email`, `password`, and optional
`device_name`; `full_name` must be 1–200 characters. Log in with `email`,
`password`, and optional `device_name`. Passwords must be at least 12
characters. Responses return a bearer access token and the user's `full_name`.
Include the access token in each protected request's `Authorization` header.
Access JWTs expire after five minutes by default. Responses also include a
refresh token, which expires after 15 days by default. Submit it as
`{"refresh_token":"..."}` to `POST /auth/refresh`; each successful refresh
rotates the token, so discard the old refresh token. Each login creates a
separate device session; list sessions and revoke any individual session, or
log out the current session. `DELETE /auth/sessions/{id}` also permits revoking
the current session; the current request completes, but its bearer token is
rejected on subsequent protected requests. Refresh tokens are stored as hashes.

`GET /auth/profile` returns `full_name`, `email`, `oidc_provided`, and
`password_change_allowed` (true only when a local password exists and no OIDC
issuer or subject is set). `PUT /auth/profile` accepts
`{"full_name":"...","email":"..."}`; email is optional, normalized using the
same rules as registration, and conflicts with an existing email return `409`.
`PUT /auth/password` accepts
`{"current_password":"...","new_password":"..."}`. New passwords must be
at least 12 characters and no more than 1024 bytes; password changes are
unavailable to any OIDC-provided account (even if it also has a password hash)
and return `409`.

All finance data is scoped to the authenticated user, and every finance record
requires an owner. There is no automatic ownership claiming. OIDC identities
are matched by issuer and subject; an OIDC email that matches a local account
is not automatically linked, and account linking is not currently supported.
The schema is managed by one consolidated migration. On databases from the
previous migration set, it refuses to proceed if finance rows still have a
NULL `user_id`; assign those rows to their actual owners before upgrading.
Existing sessions are invalidated during that upgrade.

Account kinds are `checking`, `savings`, `cash`, and `virtual`. Every account
has a three-letter currency code. Checking and savings accounts require
`bank_name` and `account_number`; virtual accounts require `application_name`
and `external_id`; cash accounts use neither set of details.

Create an account with JSON such as:

```json
{
  "name": "Everyday",
  "kind": "checking",
  "currency": "EUR",
  "bank_name": "Example Bank",
  "account_number": "123456"
}
```

Categories can be nested by setting `parent_id` to an existing category. An
optional `icon_base64` value must be a base64-encoded PNG, JPEG, GIF, or WebP
image no larger than 512 KiB. For example:

```json
{
  "name": "Groceries",
  "icon_base64": "iVBORw0KGgo...",
  "parent_id": null
}
```

Create payees with a `name` and optionally a `last_associated_category_id`.
Income and expense transactions use `category_id` and `payee_id`; each
successful transaction updates that payee's last-associated category. Create
income or expense transactions with `type`, `account_id`, a positive
decimal-string `amount`, `category_id`, and `payee_id`. Transfers use
`source_account_id`, `target_account_id`, and positive decimal-string `amount`
and `target_amount`; these amounts can differ for currency conversion. An
optional ISO-8601 `occurred_at` timestamp defaults to the current time. Amounts
are stored as exact PostgreSQL `NUMERIC` values. `GET /transactions` accepts
`account_id`, `limit` (1-100, default 50), and `offset` query parameters.

Upload one multipart file using a field named `file`. PDF, JPEG, PNG, GIF, and
WebP files are accepted up to 10 MiB. The API stores files in `ATTACHMENT_DIR`
and returns their metadata; downloads are served as attachments.
