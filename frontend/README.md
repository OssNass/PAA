# PAA frontend

Angular single-page application styled with Tailwind CSS for the PAA personal finance API. Includes
registration/sign-in, a recent-activity dashboard, and account and transaction
create/edit screens. Layouts adapt from phones to desktop, with a compact,
scrollable mobile navigation and forms that stack on narrow screens.
The Configuration page manages your profile, active sessions, categories, and
payees. Password changes require the current password and are available only
for accounts not provided by OIDC. When adding an income or expense, select
“Add a new payee…” in the payee dropdown to create and select one without
leaving the transaction form. Account currencies are selected from the
browser's supported currency list. Accounts and categories can have optional
icons up to 512 KiB. The icon picker searches the Font Awesome free solid catalog; selected
icons are rasterized and stored as PNG base64. Device uploads accept PNG, JPEG,
and ICO files. Font Awesome Free icons are attributed in the picker and are
licensed under CC BY 4.0.

## Development

From this directory, install dependencies and start the dev server:

```sh
npm install
npm start
```

Open <http://localhost:4200>. Register or sign in to access the workspace. The
Angular dev server proxies API, health, and Swagger UI requests to
`http://127.0.0.1:3000`; start the Rust API separately and keep its default
`LISTEN_ADDR` unless you update `proxy.conf.json`.

The dashboard's account ranking is based on the latest 100 transactions.
Manage categories and payees from Configuration before recording income or
expenses; accounts are managed from the Accounts page.

Build the production bundle with `npm run build`.
