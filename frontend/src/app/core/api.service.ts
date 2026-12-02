import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable, forkJoin, map, of } from 'rxjs';
import {
  Account,
  AccountBalance,
  AuthSessionSummary,
  Category,
  CategoryInput,
  Payee,
  PayeeInput,
  Transaction,
  TransactionInput,
  UserProfile,
} from './models';

export interface TransactionFilters {
  account_id?: string;
  kind?: string;
  category_id?: string;
  payee_id?: string;
  from?: string;
  to?: string;
}

@Injectable({ providedIn: 'root' })
export class ApiService {
  private readonly http = inject(HttpClient);

  health(): Observable<string> {
    return this.http.get('/healthz', { responseType: 'text' });
  }

  profile(): Observable<UserProfile> {
    return this.get<UserProfile>('/auth/profile');
  }

  saveProfile(profile: {
    full_name: string;
    email?: string;
    preferred_language: 'en' | 'ar';
    locale: string;
  }): Observable<UserProfile> {
    return this.put('/auth/profile', profile);
  }

  sessions(): Observable<AuthSessionSummary[]> {
    return this.get<AuthSessionSummary[]>('/auth/sessions');
  }

  revokeSession(id: string): Observable<void> {
    return this.http.delete<void>(`/auth/sessions/${encodeURIComponent(id)}`);
  }

  changePassword(current_password: string, new_password: string): Observable<void> {
    return this.http.put<void>('/auth/password', { current_password, new_password });
  }

  get<T>(path: string): Observable<T> {
    return this.http.get<T>(path);
  }

  post<TRequest, TResponse>(path: string, body: TRequest): Observable<TResponse> {
    return this.http.post<TResponse>(path, body);
  }

  put<TRequest, TResponse>(path: string, body: TRequest): Observable<TResponse> {
    return this.http.put<TResponse>(path, body);
  }

  accounts(): Observable<Account[]> {
    return this.get<Account[]>('/accounts');
  }

  accountBalance(id: string): Observable<AccountBalance> {
    return this.get<AccountBalance>(`/accounts/${encodeURIComponent(id)}/balance`);
  }

  accountBalances(accounts: Account[]): Observable<Record<string, AccountBalance>> {
    if (accounts.length === 0) return of({});
    return forkJoin(accounts.map((account) => this.accountBalance(account.id))).pipe(
      map((balances) =>
        Object.fromEntries(balances.map((balance) => [balance.account_id, balance])),
      ),
    );
  }

  saveAccount(account: Omit<Account, 'id'>, id?: string): Observable<Account> {
    return id
      ? this.put(`/accounts/${encodeURIComponent(id)}`, account)
      : this.post('/accounts', account);
  }

  transactions(
    limit = 100,
    offset = 0,
    filters: TransactionFilters = {},
  ): Observable<Transaction[]> {
    const params = new URLSearchParams({ limit: String(limit), offset: String(offset) });
    for (const [key, value] of Object.entries(filters)) {
      if (value) params.set(key, value);
    }
    return this.get<Transaction[]>(`/transactions?${params.toString()}`);
  }

  saveTransaction(input: TransactionInput, id?: string): Observable<Transaction> {
    return id
      ? this.put(`/transactions/${encodeURIComponent(id)}`, input)
      : this.post('/transactions', input);
  }

  categories(): Observable<Category[]> {
    return this.get<Category[]>('/categories');
  }

  saveCategory(category: CategoryInput, id?: string): Observable<Category> {
    return id
      ? this.put(`/categories/${encodeURIComponent(id)}`, category)
      : this.post('/categories', category);
  }

  payees(): Observable<Payee[]> {
    return this.get<Payee[]>('/payees');
  }

  savePayee(payee: PayeeInput, id?: string): Observable<Payee> {
    return id ? this.put(`/payees/${encodeURIComponent(id)}`, payee) : this.post('/payees', payee);
  }
}
