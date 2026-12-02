import { CurrencyPipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { Account, AccountBalance } from '../core/models';
import { ApiService } from '../core/api.service';
import { getCurrencies } from '../core/currencies';
import { PreferencesService } from '../core/preferences.service';
import { iconSource } from '../core/icons';
import { IconPickerComponent } from '../components/icon-picker';

type AccountKind = Account['kind'];

@Component({
  imports: [CurrencyPipe, IconPickerComponent, ReactiveFormsModule, RouterLink, TranslatePipe],
  selector: 'app-accounts-page',
  templateUrl: './accounts-page.html',
})
export class AccountsPage implements OnInit {
  private readonly api = inject(ApiService);
  protected readonly preferences = inject(PreferencesService);
  protected readonly currencies = signal(getCurrencies());
  protected readonly accounts = signal<Account[]>([]);
  protected readonly balances = signal<Record<string, AccountBalance>>({});
  protected readonly balancesLoading = signal(true);
  protected readonly balanceErrorMessage = signal('');
  protected readonly loading = signal(true);
  protected readonly saving = signal(false);
  protected readonly formVisible = signal(false);
  protected readonly editingId = signal<string | null>(null);
  protected readonly errorMessage = signal('');
  protected readonly formError = signal('');
  protected readonly successMessage = signal('');
  protected readonly accountIcon = signal<string | null>(null);
  protected readonly form = new FormGroup({
    name: new FormControl('', { nonNullable: true, validators: [Validators.required] }),
    kind: new FormControl<AccountKind>('checking', { nonNullable: true }),
    currency: new FormControl('USD', {
      nonNullable: true,
      validators: [Validators.required, Validators.pattern(/^[A-Za-z]{3}$/)],
    }),
    initial_balance: new FormControl('0', {
      nonNullable: true,
      validators: [Validators.required, Validators.pattern(/^-?(?:\d+(?:\.\d*)?|\.\d+)$/)],
    }),
    bank_name: new FormControl('', { nonNullable: true }),
    account_number: new FormControl('', { nonNullable: true }),
    application_name: new FormControl('', { nonNullable: true }),
    external_id: new FormControl('', { nonNullable: true }),
  });
  private balanceRequestId = 0;

  ngOnInit(): void {
    this.loadAccounts();
  }

  protected requiresBankDetails(): boolean {
    return ['checking', 'savings'].includes(this.form.controls.kind.value);
  }

  protected kindLabel(kind: AccountKind): string {
    return kind.charAt(0).toUpperCase() + kind.slice(1);
  }

  protected startCreate(): void {
    this.editingId.set(null);
    this.form.reset({
      name: '',
      kind: 'checking',
      currency: 'USD',
      initial_balance: '0',
      bank_name: '',
      account_number: '',
      application_name: '',
      external_id: '',
    });
    this.accountIcon.set(null);
    this.updateKindValidators();
    this.formVisible.set(true);
    this.formError.set('');
    this.successMessage.set('');
  }

  protected startEdit(account: Account): void {
    if (!this.currencies().some((currency) => currency.code === account.currency)) {
      this.currencies.update((currencies) =>
        [...currencies, { code: account.currency, name: `Currency ${account.currency}` }].sort(
          (left, right) => left.name.localeCompare(right.name),
        ),
      );
    }
    this.editingId.set(account.id);
    this.form.reset({
      name: account.name,
      kind: account.kind,
      currency: account.currency,
      initial_balance: account.initial_balance,
      bank_name: account.bank_name ?? '',
      account_number: account.account_number ?? '',
      application_name: account.application_name ?? '',
      external_id: account.external_id ?? '',
    });
    this.accountIcon.set(account.icon_base64);
    this.updateKindValidators();
    this.formVisible.set(true);
    this.formError.set('');
    this.successMessage.set('');
  }

  protected updateKindValidators(): void {
    const kind = this.form.controls.kind.value;
    const bankRequired = kind === 'checking' || kind === 'savings';
    const virtualRequired = kind === 'virtual';
    this.form.controls.bank_name.setValidators(bankRequired ? [Validators.required] : []);
    this.form.controls.account_number.setValidators(bankRequired ? [Validators.required] : []);
    this.form.controls.application_name.setValidators(virtualRequired ? [Validators.required] : []);
    this.form.controls.external_id.setValidators(virtualRequired ? [Validators.required] : []);
    this.form.controls.bank_name.updateValueAndValidity();
    this.form.controls.account_number.updateValueAndValidity();
    this.form.controls.application_name.updateValueAndValidity();
    this.form.controls.external_id.updateValueAndValidity();
  }

  protected cancelForm(): void {
    this.formVisible.set(false);
    this.editingId.set(null);
    this.formError.set('');
  }

  protected save(): void {
    this.updateKindValidators();
    this.form.markAllAsTouched();
    if (this.form.invalid) return;
    const value = this.form.getRawValue();
    const account = {
      name: value.name.trim(),
      kind: value.kind,
      currency: value.currency.trim().toUpperCase(),
      initial_balance: value.initial_balance.trim(),
      bank_name: value.bank_name.trim() || null,
      account_number: value.account_number.trim() || null,
      application_name: value.application_name.trim() || null,
      external_id: value.external_id.trim() || null,
      icon_base64: this.accountIcon(),
    };
    const wasEditing = !!this.editingId();
    this.saving.set(true);
    this.formError.set('');
    this.api.saveAccount(account, this.editingId() ?? undefined).subscribe({
      next: () => {
        this.saving.set(false);
        this.formVisible.set(false);
        this.successMessage.set(
          this.preferences.translate(wasEditing ? 'Account updated.' : 'Account created.'),
        );
        this.editingId.set(null);
        this.loadAccounts();
      },
      error: (error: unknown) => {
        this.saving.set(false);
        this.formError.set(this.errorFrom(error, 'Could not save this account.'));
      },
    });
  }

  private loadAccounts(): void {
    this.loading.set(true);
    this.errorMessage.set('');
    this.api.accounts().subscribe({
      next: (accounts) => {
        this.accounts.set(accounts);
        this.loading.set(false);
        this.loadBalances(accounts);
      },
      error: (error: unknown) => {
        this.errorMessage.set(this.errorFrom(error, 'Could not load accounts.'));
        this.loading.set(false);
        this.balancesLoading.set(false);
      },
    });
  }

  private loadBalances(accounts: Account[]): void {
    const requestId = ++this.balanceRequestId;
    this.balances.set({});
    this.balanceErrorMessage.set('');
    this.balancesLoading.set(true);
    this.api.accountBalances(accounts).subscribe({
      next: (balances) => {
        if (requestId !== this.balanceRequestId) return;
        this.balances.set(balances);
        this.balancesLoading.set(false);
      },
      error: (error: unknown) => {
        if (requestId !== this.balanceRequestId) return;
        this.balanceErrorMessage.set(this.errorFrom(error, 'Could not load account balances.'));
        this.balancesLoading.set(false);
      },
    });
  }

  private errorFrom(error: unknown, fallback: string): string {
    return error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
      ? error.error.error
      : this.preferences.translate(fallback);
  }

  protected accountIconSource(icon: string | null): string | null {
    return iconSource(icon);
  }
}
