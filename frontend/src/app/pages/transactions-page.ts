import { CurrencyPipe, DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { forkJoin } from 'rxjs';
import { ApiService } from '../core/api.service';
import { PreferencesService } from '../core/preferences.service';
import { Account, Category, Payee, Transaction, TransactionInput } from '../core/models';

type TransactionKind = Transaction['kind'];

@Component({
  imports: [ReactiveFormsModule, CurrencyPipe, DatePipe, TranslatePipe],
  selector: 'app-transactions-page',
  templateUrl: './transactions-page.html',
})
export class TransactionsPage implements OnInit {
  private readonly api = inject(ApiService);
  protected readonly preferences = inject(PreferencesService);
  protected readonly transactions = signal<Transaction[]>([]);
  protected readonly accounts = signal<Account[]>([]);
  protected readonly categories = signal<Category[]>([]);
  protected readonly payees = signal<Payee[]>([]);
  protected readonly loading = signal(true);
  protected readonly dependenciesLoading = signal(false);
  protected readonly saving = signal(false);
  protected readonly formVisible = signal(false);
  protected readonly editingId = signal<string | null>(null);
  protected readonly hasMore = signal(true);
  protected readonly errorMessage = signal('');
  protected readonly dependenciesError = signal('');
  protected readonly formError = signal('');
  protected readonly addingPayee = signal(false);
  protected readonly newPayeeName = signal('');
  protected readonly savingPayee = signal(false);
  protected readonly payeeError = signal('');
  protected readonly successMessage = signal('');
  protected readonly form = new FormGroup({
    kind: new FormControl<TransactionKind>('expense', { nonNullable: true }),
    account_id: new FormControl('', { nonNullable: true }),
    source_account_id: new FormControl('', { nonNullable: true }),
    target_account_id: new FormControl('', { nonNullable: true }),
    amount: new FormControl('', { nonNullable: true }),
    target_amount: new FormControl('', { nonNullable: true }),
    category_id: new FormControl('', { nonNullable: true }),
    payee_id: new FormControl('', { nonNullable: true }),
    description: new FormControl('', { nonNullable: true }),
    occurred_at: new FormControl(this.localDateTime(), {
      nonNullable: true,
      validators: [Validators.required],
    }),
  });
  private offset = 0;
  private readonly pageSize = 50;

  ngOnInit(): void {
    this.loadTransactions(true);
  }

  protected startCreate(): void {
    this.editingId.set(null);
    this.form.reset({
      kind: 'expense',
      account_id: '',
      source_account_id: '',
      target_account_id: '',
      amount: '',
      target_amount: '',
      category_id: '',
      payee_id: '',
      description: '',
      occurred_at: this.localDateTime(),
    });
    this.updateKindValidators();
    this.formError.set('');
    this.successMessage.set('');
    this.formVisible.set(true);
    this.loadDependencies();
  }

  protected startEdit(transaction: Transaction): void {
    this.editingId.set(transaction.id);
    this.form.reset({
      kind: transaction.kind,
      account_id: transaction.account_id ?? '',
      source_account_id: transaction.source_account_id ?? '',
      target_account_id: transaction.target_account_id ?? '',
      amount: transaction.amount,
      target_amount: transaction.target_amount ?? '',
      category_id: transaction.category_id ?? '',
      payee_id: transaction.payee_id ?? '',
      description: transaction.description ?? '',
      occurred_at: this.localDateTime(transaction.occurred_at),
    });
    this.updateKindValidators();
    this.formError.set('');
    this.successMessage.set('');
    this.formVisible.set(true);
    this.loadDependencies();
  }

  protected updateKindValidators(): void {
    const transfer = this.form.controls.kind.value === 'transfer';
    const setRequired = (control: FormControl<string>, required: boolean) => {
      control.setValidators(required ? [Validators.required] : []);
      control.updateValueAndValidity();
    };
    setRequired(this.form.controls.account_id, !transfer);
    setRequired(this.form.controls.category_id, !transfer);
    setRequired(this.form.controls.payee_id, !transfer);
    setRequired(this.form.controls.source_account_id, transfer);
    setRequired(this.form.controls.target_account_id, transfer);
    setRequired(this.form.controls.amount, true);
    setRequired(this.form.controls.target_amount, transfer);
  }

  protected cancelForm(): void {
    this.formVisible.set(false);
    this.editingId.set(null);
    this.formError.set('');
  }

  protected onPayeeSelection(event: Event): void {
    if ((event.target as HTMLSelectElement).value === '__new_payee__') {
      this.form.controls.payee_id.setValue('');
      this.addingPayee.set(true);
      this.newPayeeName.set('');
      this.payeeError.set('');
    }
  }

  protected onNewPayeeInput(event: Event): void {
    this.newPayeeName.set((event.target as HTMLInputElement).value);
  }

  protected addPayee(event?: Event): void {
    event?.preventDefault();
    const name = this.newPayeeName().trim();
    if (!name) {
      this.payeeError.set(this.preferences.translate('Enter a payee name.'));
      return;
    }
    this.savingPayee.set(true);
    this.payeeError.set('');
    this.api.savePayee({ name, last_associated_category_id: null }).subscribe({
      next: (payee) => {
        this.payees.update((payees) =>
          [...payees, payee].sort((left, right) => left.name.localeCompare(right.name)),
        );
        this.form.controls.payee_id.setValue(payee.id);
        this.addingPayee.set(false);
        this.newPayeeName.set('');
        this.savingPayee.set(false);
      },
      error: (error: unknown) => {
        this.savingPayee.set(false);
        this.payeeError.set(this.errorFrom(error, 'Could not add this payee.'));
      },
    });
  }

  protected save(): void {
    this.updateKindValidators();
    this.form.markAllAsTouched();
    if (this.form.invalid) return;
    const value = this.form.getRawValue();
    const occurredAt = new Date(value.occurred_at);
    if (Number.isNaN(occurredAt.getTime())) {
      this.formError.set(this.preferences.translate('Enter a valid date and time.'));
      return;
    }
    let input: TransactionInput;
    if (value.kind === 'transfer') {
      if (value.source_account_id === value.target_account_id) {
        this.formError.set(
          this.preferences.translate('Choose two different accounts for a transfer.'),
        );
        return;
      }
      input = {
        type: 'transfer',
        source_account_id: value.source_account_id,
        target_account_id: value.target_account_id,
        amount: value.amount.trim(),
        target_amount: value.target_amount.trim(),
        description: value.description.trim() || null,
        occurred_at: occurredAt.toISOString(),
      };
    } else {
      input = {
        type: value.kind,
        account_id: value.account_id,
        amount: value.amount.trim(),
        category_id: value.category_id,
        payee_id: value.payee_id,
        description: value.description.trim() || null,
        occurred_at: occurredAt.toISOString(),
      };
    }
    const wasEditing = !!this.editingId();
    this.saving.set(true);
    this.formError.set('');
    this.addingPayee.set(false);
    this.api.saveTransaction(input, this.editingId() ?? undefined).subscribe({
      next: () => {
        this.saving.set(false);
        this.formVisible.set(false);
        this.successMessage.set(
          this.preferences.translate(wasEditing ? 'Transaction updated.' : 'Transaction created.'),
        );
        this.editingId.set(null);
        this.loadTransactions(true);
      },
      error: (error: unknown) => {
        this.saving.set(false);
        this.formError.set(this.errorFrom(error, 'Could not save this transaction.'));
      },
    });
  }

  protected loadMore(): void {
    this.loadTransactions(false);
  }

  protected titleFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return `${this.accountName(transaction.source_account_id)} → ${this.accountName(transaction.target_account_id)}`;
    }
    return (
      this.payees().find((payee) => payee.id === transaction.payee_id)?.name ?? transaction.kind
    );
  }

  protected subtitleFor(transaction: Transaction): string {
    if (transaction.kind === 'transfer') {
      return `${this.accountName(transaction.source_account_id)} to ${this.accountName(transaction.target_account_id)}`;
    }
    const category =
      this.categories().find((item) => item.id === transaction.category_id)?.name ?? '';
    return [this.accountName(transaction.account_id), category].filter(Boolean).join(' · ');
  }

  protected currencyFor(transaction: Transaction): string {
    const accountId =
      transaction.kind === 'transfer' ? transaction.source_account_id : transaction.account_id;
    return this.accounts().find((account) => account.id === accountId)?.currency ?? 'USD';
  }

  private loadDependencies(): void {
    if (this.accounts().length && this.categories().length && this.payees().length) return;
    this.dependenciesLoading.set(true);
    this.dependenciesError.set('');
    forkJoin({
      accounts: this.api.accounts(),
      categories: this.api.categories(),
      payees: this.api.payees(),
    }).subscribe({
      next: ({ accounts, categories, payees }) => {
        this.accounts.set(accounts);
        this.categories.set(categories);
        this.payees.set(payees);
        this.dependenciesLoading.set(false);
      },
      error: (error: unknown) => {
        this.dependenciesError.set(this.errorFrom(error, 'Could not load form options.'));
        this.dependenciesLoading.set(false);
      },
    });
  }

  private loadTransactions(reset: boolean): void {
    if (reset) {
      this.offset = 0;
      this.transactions.set([]);
      this.hasMore.set(true);
    }
    this.loading.set(true);
    this.errorMessage.set('');
    this.api.transactions(this.pageSize, this.offset).subscribe({
      next: (transactions) => {
        this.transactions.update((items) => [...items, ...transactions]);
        this.offset += transactions.length;
        this.hasMore.set(transactions.length === this.pageSize);
        this.loading.set(false);
        if (!this.accounts().length || !this.categories().length || !this.payees().length) {
          this.loadDependencies();
        }
      },
      error: (error: unknown) => {
        this.errorMessage.set(this.errorFrom(error, 'Could not load transactions.'));
        this.loading.set(false);
      },
    });
  }

  private accountName(id: string | null): string {
    return this.accounts().find((account) => account.id === id)?.name ?? 'Account';
  }

  private localDateTime(value?: string): string {
    const date = value ? new Date(value) : new Date();
    const localDate = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
    return localDate.toISOString().slice(0, 16);
  }

  private errorFrom(error: unknown, fallback: string): string {
    return error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
      ? error.error.error
      : this.preferences.translate(fallback);
  }
}
