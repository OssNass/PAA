import { CurrencyPipe, DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { forkJoin } from 'rxjs';
import { ApiService } from '../core/api.service';
import { PreferencesService } from '../core/preferences.service';
import { Account, Payee, Transaction } from '../core/models';

interface AccountUsage {
  account: Account;
  count: number;
}

@Component({
  imports: [CurrencyPipe, DatePipe, RouterLink, TranslatePipe],
  selector: 'app-dashboard',
  templateUrl: './dashboard.html',
})
export class Dashboard implements OnInit {
  private readonly api = inject(ApiService);
  protected readonly preferences = inject(PreferencesService);
  protected readonly accounts = signal<Account[]>([]);
  protected readonly payees = signal<Payee[]>([]);
  protected readonly transactions = signal<Transaction[]>([]);
  protected readonly accountUsage = signal<AccountUsage[]>([]);
  protected readonly loading = signal(true);
  protected readonly errorMessage = signal('');

  ngOnInit(): void {
    forkJoin({
      accounts: this.api.accounts(),
      transactions: this.api.transactions(100),
      payees: this.api.payees(),
    }).subscribe({
      next: ({ accounts, transactions, payees }) => {
        this.accounts.set(accounts);
        this.transactions.set(transactions);
        this.payees.set(payees);
        this.accountUsage.set(this.rankAccounts(accounts, transactions));
        this.loading.set(false);
      },
      error: (error: unknown) => {
        this.errorMessage.set(
          error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
            ? error.error.error
            : this.preferences.translate('Could not load your dashboard. Please try again.'),
        );
        this.loading.set(false);
      },
    });
  }

  protected titleFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return `${this.accountName(transaction.source_account_id)} → ${this.accountName(transaction.target_account_id)}`;
    }
    return (
      this.payees().find((payee) => payee.id === transaction.payee_id)?.name ??
      transaction.description ??
      transaction.kind
    );
  }

  protected accountNameFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return `${this.accountName(transaction.source_account_id)} → ${this.accountName(transaction.target_account_id)}`;
    }
    return this.accountName(transaction.account_id);
  }

  protected currencyFor(transaction: Transaction): string {
    const accountId =
      transaction.kind === 'transfer' ? transaction.source_account_id : transaction.account_id;
    return this.accounts().find((account) => account.id === accountId)?.currency ?? 'USD';
  }

  private rankAccounts(accounts: Account[], transactions: Transaction[]): AccountUsage[] {
    const counts = new Map<string, number>();
    for (const transaction of transactions) {
      const ids =
        transaction.kind === 'transfer'
          ? [transaction.source_account_id, transaction.target_account_id]
          : [transaction.account_id];
      for (const id of ids) {
        if (id) {
          counts.set(id, (counts.get(id) ?? 0) + 1);
        }
      }
    }
    return [...counts.entries()]
      .map(([id, count]) => ({ account: accounts.find((account) => account.id === id), count }))
      .filter((usage): usage is AccountUsage & { account: Account } => !!usage.account)
      .sort((left, right) => right.count - left.count)
      .slice(0, 5);
  }

  private accountName(id: string | null): string {
    return this.accounts().find((account) => account.id === id)?.name ?? 'Account';
  }
}
