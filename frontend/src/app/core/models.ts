export interface Session {
  access_token: string;
  token_type: 'Bearer';
  access_expires_at: string;
  refresh_token: string;
  refresh_expires_at: string;
  full_name: string | null;
  session_id: string;
}

export interface AuthConfig {
  password_login_enabled: boolean;
  registration_enabled: boolean;
  oidc_enabled: boolean;
  oidc_button_caption: string;
}

export interface UserProfile {
  full_name: string | null;
  email: string | null;
  preferred_language: 'en' | 'ar';
  locale: string;
  oidc_provided: boolean;
  password_change_allowed: boolean;
}

export interface AuthSessionSummary {
  id: string;
  device_name: string | null;
  created_at: string;
  last_used_at: string;
  expires_at: string;
  current: boolean;
}

export interface Account {
  id: string;
  name: string;
  kind: 'checking' | 'savings' | 'cash' | 'virtual';
  currency: string;
  initial_balance: string;
  bank_name: string | null;
  account_number: string | null;
  application_name: string | null;
  external_id: string | null;
  icon_base64: string | null;
}

export interface AccountBalance {
  account_id: string;
  currency: string;
  balance: string;
}

export interface Category {
  id: string;
  name: string;
  parent_id: string | null;
  icon_base64: string | null;
}

export interface Payee {
  id: string;
  name: string;
  last_associated_category_id: string | null;
}

export interface CategoryInput {
  name: string;
  parent_id: string | null;
  icon_base64: string | null;
}

export interface PayeeInput {
  name: string;
  last_associated_category_id: string | null;
}

export interface Transaction {
  id: string;
  kind: 'income' | 'expense' | 'transfer';
  account_id: string | null;
  source_account_id: string | null;
  target_account_id: string | null;
  amount: string;
  target_amount: string | null;
  category_id: string | null;
  payee_id: string | null;
  description: string | null;
  occurred_at: string;
}

export type TransactionInput =
  | {
      type: 'income' | 'expense';
      account_id: string;
      amount: string;
      category_id: string;
      payee_id: string;
      description: string | null;
      occurred_at: string;
    }
  | {
      type: 'transfer';
      source_account_id: string;
      target_account_id: string;
      amount: string;
      target_amount: string;
      description: string | null;
      occurred_at: string;
    };
