import { CurrencyPipe, DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import {
  Component,
  EventEmitter,
  Input,
  OnChanges,
  OnInit,
  Output,
  SimpleChanges,
  inject,
  signal,
} from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { forkJoin } from 'rxjs';
import { CategoryTreeSelectComponent } from './category-tree-select';
import { Account, Category, Payee, Transaction } from '../core/models';
import { ApiService, TransactionFilters } from '../core/api.service';
import { PreferencesService } from '../core/preferences.service';
import { iconSource } from '../core/icons';

@Component({
  imports: [
    CategoryTreeSelectComponent,
    CurrencyPipe,
    DatePipe,
    ReactiveFormsModule,
    TranslatePipe,
  ],
  selector: 'app-transaction-list',
  templateUrl: './transaction-list.html',
})
export class TransactionListComponent implements OnInit, OnChanges {
  @Input() accountId: string | null = null;
  @Input() filters: TransactionFilters = {};
  @Input() showFilters = true;
  @Input() showAccountFilter = true;
  @Input() pageSize = 50;
  @Input() refreshToken = 0;
  @Output() readonly edit = new EventEmitter<Transaction>();

  private readonly api = inject(ApiService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  protected readonly preferences = inject(PreferencesService);
  protected readonly transactions = signal<Transaction[]>([]);
  protected readonly accounts = signal<Account[]>([]);
  protected readonly categories = signal<Category[]>([]);
  protected readonly payees = signal<Payee[]>([]);
  protected readonly loading = signal(true);
  protected readonly dependenciesError = signal('');
  protected readonly errorMessage = signal('');
  protected readonly hasMore = signal(true);
  protected readonly filterForm = new FormGroup({
    account_id: new FormControl('', { nonNullable: true }),
    kind: new FormControl('', { nonNullable: true }),
    category_id: new FormControl('', { nonNullable: true }),
    payee_id: new FormControl('', { nonNullable: true }),
    from: new FormControl('', { nonNullable: true }),
    to: new FormControl('', { nonNullable: true }),
  });
  private offset = 0;
  private requestId = 0;
  private initialized = false;

  ngOnInit(): void {
    this.filterForm.reset(this.configuredFilters(), { emitEvent: false });
    this.filterForm.valueChanges.subscribe(() => this.applyFilters());
    this.filterForm.controls.account_id.valueChanges.subscribe((accountId) => {
      void this.router.navigate([], {
        relativeTo: this.route,
        queryParams: { account_id: accountId || null },
        queryParamsHandling: 'merge',
        replaceUrl: true,
      });
    });
    this.initialized = true;
    this.loadDependencies();
    this.loadTransactions(true);
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (!this.initialized) return;
    if (changes['accountId'] || changes['filters']) {
      const current = this.filterForm.getRawValue();
      const configured = this.configuredFilters();
      if (Object.keys(configured).some((key) => current[key as keyof typeof current] !== configured[key as keyof typeof configured])) {
        this.filterForm.reset(configured, { emitEvent: false });
        this.loadTransactions(true);
      }
    }
    if (changes['refreshToken'] && !changes['refreshToken'].firstChange) {
      this.loadTransactions(true);
    }
  }

  protected clearFilters(): void {
    this.filterForm.reset({
      account_id: this.showAccountFilter ? '' : this.accountId ?? this.filters.account_id ?? '',
      kind: '',
      category_id: '',
      payee_id: '',
      from: '',
      to: '',
    });
  }

  protected categoryName(id: string | null): string {
    return this.categories().find((category) => category.id === id)?.name ?? '';
  }

  protected categoryIconSource(id: string | null): string | null {
    const category = this.categories().find((item) => item.id === id);
    return iconSource(category?.icon_base64 ?? null);
  }

  protected accountNameForFilter(): string | null {
    const accountId = this.filterForm.controls.account_id.value;
    return this.accounts().find((account) => account.id === accountId)?.name ?? null;
  }

  protected accountNameFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return `${this.accountName(transaction.source_account_id)} → ${this.accountName(transaction.target_account_id)}`;
    }
    return this.accountName(transaction.account_id);
  }

  protected titleFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return this.accountNameFor(transaction);
    }
    return (
      this.payees().find((payee) => payee.id === transaction.payee_id)?.name ?? transaction.kind
    );
  }

  protected categoryNameFor(transaction: Transaction): string {
    return transaction.category_id ? this.categoryName(transaction.category_id) : '';
  }

  protected currencyFor(transaction: Transaction): string {
    const accountId =
      transaction.kind === 'transfer' ? transaction.source_account_id : transaction.account_id;
    return this.accounts().find((account) => account.id === accountId)?.currency ?? 'USD';
  }

  protected hasActiveFilters(): boolean {
    return Object.values(this.filterForm.getRawValue()).some(Boolean);
  }

  protected loadMore(): void {
    this.loadTransactions(false);
  }

  private configuredFilters(): {
    account_id: string;
    kind: string;
    category_id: string;
    payee_id: string;
    from: string;
    to: string;
  } {
    return {
      account_id: this.accountId ?? this.filters.account_id ?? '',
      kind: this.filters.kind ?? '',
      category_id: this.filters.category_id ?? '',
      payee_id: this.filters.payee_id ?? '',
      from: this.filters.from ?? '',
      to: this.filters.to ?? '',
    };
  }

  private applyFilters(): void {
    this.loadTransactions(true);
  }

  private loadDependencies(): void {
    forkJoin({
      accounts: this.api.accounts(),
      categories: this.api.categories(),
      payees: this.api.payees(),
    }).subscribe({
      next: ({ accounts, categories, payees }) => {
        this.accounts.set(accounts);
        this.categories.set(categories);
        this.payees.set(payees);
      },
      error: (error: unknown) => {
        this.dependenciesError.set(this.errorFrom(error, 'Could not load form options.'));
      },
    });
  }

  private loadTransactions(reset: boolean): void {
    const requestId = ++this.requestId;
    if (reset) {
      this.offset = 0;
      this.transactions.set([]);
      this.hasMore.set(true);
    }
    this.loading.set(true);
    this.errorMessage.set('');
    const filters = this.filterForm.getRawValue();
    this.api
      .transactions(this.pageSize, this.offset, {
        account_id: filters.account_id || undefined,
        kind: filters.kind || undefined,
        category_id: filters.category_id || undefined,
        payee_id: filters.payee_id || undefined,
        from: filters.from || undefined,
        to: filters.to || undefined,
      })
      .subscribe({
        next: (transactions) => {
          if (requestId !== this.requestId) return;
          this.transactions.update((items) => [...items, ...transactions]);
          this.offset += transactions.length;
          this.hasMore.set(transactions.length === this.pageSize);
          this.loading.set(false);
        },
        error: (error: unknown) => {
          if (requestId !== this.requestId) return;
          this.errorMessage.set(this.errorFrom(error, 'Could not load transactions.'));
          this.loading.set(false);
        },
      });
  }

  private accountName(id: string | null): string {
    return this.accounts().find((account) => account.id === id)?.name ?? 'Account';
  }

  private errorFrom(error: unknown, fallback: string): string {
    return error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
      ? error.error.error
      : this.preferences.translate(fallback);
  }
}
