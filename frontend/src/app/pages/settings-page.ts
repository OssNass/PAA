import { DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { forkJoin } from 'rxjs';
import { ApiService } from '../core/api.service';
import { AuthService } from '../core/auth.service';
import { AppLocale, PreferredLanguage, PreferencesService } from '../core/preferences.service';
import { AuthSessionSummary, Category, Payee, UserProfile } from '../core/models';
import { iconSource } from '../core/icons';
import { IconPickerComponent } from '../components/icon-picker';
import { CategoryTreeSelectComponent } from '../components/category-tree-select';

@Component({
  imports: [
    CategoryTreeSelectComponent,
    DatePipe,
    IconPickerComponent,
    ReactiveFormsModule,
    TranslatePipe,
  ],
  selector: 'app-settings-page',
  templateUrl: './settings-page.html',
})
export class SettingsPage implements OnInit {
  private readonly api = inject(ApiService);
  private readonly auth = inject(AuthService);
  protected readonly preferences = inject(PreferencesService);
  protected readonly categories = signal<Category[]>([]);
  protected readonly payees = signal<Payee[]>([]);
  protected readonly profile = signal<UserProfile | null>(null);
  protected readonly sessions = signal<AuthSessionSummary[]>([]);
  protected readonly loading = signal(true);
  protected readonly profileLoading = signal(true);
  protected readonly sessionsLoading = signal(true);
  protected readonly categoryFormVisible = signal(false);
  protected readonly payeeFormVisible = signal(false);
  protected readonly editingCategoryId = signal<string | null>(null);
  protected readonly editingPayeeId = signal<string | null>(null);
  protected readonly savingCategory = signal(false);
  protected readonly savingPayee = signal(false);
  protected readonly savingProfile = signal(false);
  protected readonly savingPassword = signal(false);
  protected readonly revokingSessionId = signal<string | null>(null);
  protected readonly categoryIcon = signal<string | null>(null);
  protected readonly errorMessage = signal('');
  protected readonly categoryError = signal('');
  protected readonly payeeError = signal('');
  protected readonly profileError = signal('');
  protected readonly sessionsError = signal('');
  protected readonly passwordError = signal('');
  protected readonly profileSuccess = signal('');
  protected readonly passwordSuccess = signal('');
  protected readonly successMessage = signal('');
  protected readonly parentOptions = (): Category[] => {
    const excluded = new Set<string>();
    const editingId = this.editingCategoryId();
    const pending = editingId === null ? [] : [editingId];
    while (pending.length > 0) {
      const parentId = pending.pop();
      if (parentId === undefined) continue;
      if (excluded.has(parentId)) continue;
      excluded.add(parentId);
      for (const category of this.categories()) {
        if (category.parent_id === parentId) pending.push(category.id);
      }
    }
    return this.categories().filter((category) => !excluded.has(category.id));
  };
  protected readonly categoryForm = new FormGroup({
    name: new FormControl('', { nonNullable: true, validators: [Validators.required] }),
    parent_id: new FormControl('', { nonNullable: true }),
  });
  protected readonly payeeForm = new FormGroup({
    name: new FormControl('', { nonNullable: true, validators: [Validators.required] }),
    last_associated_category_id: new FormControl('', { nonNullable: true }),
  });
  protected readonly profileForm = new FormGroup({
    full_name: new FormControl('', {
      nonNullable: true,
      validators: [Validators.required, Validators.maxLength(200)],
    }),
    email: new FormControl('', { nonNullable: true, validators: [Validators.email] }),
    preferred_language: new FormControl<PreferredLanguage>('en', { nonNullable: true }),
    locale: new FormControl<AppLocale>('en-US', { nonNullable: true }),
  });
  protected readonly passwordForm = new FormGroup({
    current_password: new FormControl('', { nonNullable: true, validators: [Validators.required] }),
    new_password: new FormControl('', {
      nonNullable: true,
      validators: [Validators.required, Validators.minLength(12), Validators.maxLength(1024)],
    }),
    confirm_password: new FormControl('', {
      nonNullable: true,
      validators: [Validators.required],
    }),
  });

  ngOnInit(): void {
    this.loadConfiguration();
    this.loadProfile();
    this.loadSessions();
  }

  protected saveProfile(): void {
    this.profileForm.markAllAsTouched();
    if (this.profileForm.invalid) return;
    const value = this.profileForm.getRawValue();
    this.savingProfile.set(true);
    this.profileError.set('');
    this.profileSuccess.set('');
    this.api
      .saveProfile({
        full_name: value.full_name.trim(),
        ...(value.email.trim() ? { email: value.email.trim() } : {}),
        preferred_language: value.preferred_language,
        locale: value.locale,
      })
      .subscribe({
        next: (profile) => {
          this.profile.set(profile);
          this.profileForm.reset({
            full_name: profile.full_name ?? '',
            email: profile.email ?? '',
            preferred_language: profile.preferred_language,
            locale: profile.locale,
          });
          this.auth.updateFullName(profile.full_name);
          this.preferences.applyProfilePreferences(
            profile.preferred_language,
            profile.locale,
          );
          this.profileSuccess.set(this.preferences.translate('Profile updated.'));
          this.savingProfile.set(false);
        },
        error: (error: unknown) => {
          this.profileError.set(this.errorFrom(error, 'Could not update your profile.'));
          this.savingProfile.set(false);
        },
      });
  }

  protected changePassword(): void {
    this.passwordForm.markAllAsTouched();
    if (this.passwordForm.invalid) return;
    const value = this.passwordForm.getRawValue();
    if (value.new_password !== value.confirm_password) {
      this.passwordError.set(this.preferences.translate('The new passwords do not match.'));
      return;
    }

    this.savingPassword.set(true);
    this.passwordError.set('');
    this.passwordSuccess.set('');
    this.api.changePassword(value.current_password, value.new_password).subscribe({
      next: () => {
        this.passwordForm.reset({
          current_password: '',
          new_password: '',
          confirm_password: '',
        });
        this.passwordSuccess.set(this.preferences.translate('Password changed.'));
        this.savingPassword.set(false);
      },
      error: (error: unknown) => {
        this.passwordError.set(this.errorFrom(error, 'Could not change your password.'));
        this.savingPassword.set(false);
      },
    });
  }

  protected onPreferredLanguageChange(event: Event): void {
    const language = (event.currentTarget as HTMLSelectElement).value;
    const preferredLanguage: PreferredLanguage = language === 'ar' ? 'ar' : 'en';
    this.profileForm.controls.preferred_language.setValue(preferredLanguage);
    this.preferences.setLanguage(preferredLanguage);
  }

  protected onLocaleChange(event: Event): void {
    const locale: AppLocale = (event.currentTarget as HTMLSelectElement).value;
    this.profileForm.controls.locale.setValue(locale);
    void this.preferences.setLocale(locale).catch((error: unknown) => {
      this.profileForm.controls.locale.setValue(this.preferences.locale());
      console.error('Could not apply the selected locale.', error);
    });
  }

  protected revokeSession(session: AuthSessionSummary): void {
    if (session.current || this.revokingSessionId()) return;
    this.revokingSessionId.set(session.id);
    this.sessionsError.set('');
    this.api.revokeSession(session.id).subscribe({
      next: () => {
        this.sessions.update((sessions) => sessions.filter((item) => item.id !== session.id));
        this.revokingSessionId.set(null);
      },
      error: (error: unknown) => {
        this.sessionsError.set(this.errorFrom(error, 'Could not revoke this session.'));
        this.revokingSessionId.set(null);
      },
    });
  }

  protected parentName(id: string): string {
    return this.categories().find((category) => category.id === id)?.name ?? 'Category';
  }

  protected categoryName(id: string): string {
    return this.categories().find((category) => category.id === id)?.name ?? 'Category';
  }

  protected startCategoryCreate(): void {
    this.editingCategoryId.set(null);
    this.categoryForm.reset({ name: '', parent_id: '' });
    this.categoryIcon.set(null);
    this.categoryFormVisible.set(true);
    this.categoryError.set('');
    this.successMessage.set('');
  }

  protected startCategoryEdit(category: Category): void {
    this.editingCategoryId.set(category.id);
    this.categoryForm.reset({ name: category.name, parent_id: category.parent_id ?? '' });
    this.categoryIcon.set(category.icon_base64);
    this.categoryFormVisible.set(true);
    this.categoryError.set('');
    this.successMessage.set('');
  }

  protected cancelCategory(): void {
    this.categoryFormVisible.set(false);
    this.editingCategoryId.set(null);
    this.categoryIcon.set(null);
    this.categoryError.set('');
  }

  protected onCategoryIconChange(icon: string | null): void {
    this.categoryIcon.set(icon);
    this.categoryError.set('');
  }

  protected categoryIconSource(icon: string | null): string | null {
    return iconSource(icon);
  }

  protected saveCategory(): void {
    this.categoryForm.markAllAsTouched();
    if (this.categoryForm.invalid) return;
    const value = this.categoryForm.getRawValue();
    if (value.parent_id === this.editingCategoryId()) {
      this.categoryError.set(this.preferences.translate('A category cannot be its own parent.'));
      return;
    }
    const wasEditing = !!this.editingCategoryId();
    this.savingCategory.set(true);
    this.categoryError.set('');
    this.api
      .saveCategory(
        {
          name: value.name.trim(),
          parent_id: value.parent_id || null,
          icon_base64: this.categoryIcon(),
        },
        this.editingCategoryId() ?? undefined,
      )
      .subscribe({
        next: () => {
          this.savingCategory.set(false);
          this.categoryFormVisible.set(false);
          this.editingCategoryId.set(null);
          this.successMessage.set(
            this.preferences.translate(wasEditing ? 'Category updated.' : 'Category created.'),
          );
          this.loadConfiguration();
        },
        error: (error: unknown) => {
          this.savingCategory.set(false);
          this.categoryError.set(this.errorFrom(error, 'Could not save this category.'));
        },
      });
  }

  protected startPayeeCreate(): void {
    this.editingPayeeId.set(null);
    this.payeeForm.reset({ name: '', last_associated_category_id: '' });
    this.payeeFormVisible.set(true);
    this.payeeError.set('');
    this.successMessage.set('');
  }

  protected startPayeeEdit(payee: Payee): void {
    this.editingPayeeId.set(payee.id);
    this.payeeForm.reset({
      name: payee.name,
      last_associated_category_id: payee.last_associated_category_id ?? '',
    });
    this.payeeFormVisible.set(true);
    this.payeeError.set('');
    this.successMessage.set('');
  }

  protected cancelPayee(): void {
    this.payeeFormVisible.set(false);
    this.editingPayeeId.set(null);
    this.payeeError.set('');
  }

  protected savePayee(): void {
    this.payeeForm.markAllAsTouched();
    if (this.payeeForm.invalid) return;
    const value = this.payeeForm.getRawValue();
    const wasEditing = !!this.editingPayeeId();
    this.savingPayee.set(true);
    this.payeeError.set('');
    this.api
      .savePayee(
        {
          name: value.name.trim(),
          last_associated_category_id: value.last_associated_category_id || null,
        },
        this.editingPayeeId() ?? undefined,
      )
      .subscribe({
        next: () => {
          this.savingPayee.set(false);
          this.payeeFormVisible.set(false);
          this.editingPayeeId.set(null);
          this.successMessage.set(
            this.preferences.translate(wasEditing ? 'Payee updated.' : 'Payee created.'),
          );
          this.loadConfiguration();
        },
        error: (error: unknown) => {
          this.savingPayee.set(false);
          this.payeeError.set(this.errorFrom(error, 'Could not save this payee.'));
        },
      });
  }

  private loadConfiguration(): void {
    this.loading.set(true);
    this.errorMessage.set('');
    forkJoin({ categories: this.api.categories(), payees: this.api.payees() }).subscribe({
      next: ({ categories, payees }) => {
        this.categories.set(categories);
        this.payees.set(payees);
        this.loading.set(false);
      },
      error: (error: unknown) => {
        this.loading.set(false);
        this.errorMessage.set(this.errorFrom(error, 'Could not load configuration.'));
      },
    });
  }

  private loadProfile(): void {
    this.profileLoading.set(true);
    this.profileError.set('');
    this.api.profile().subscribe({
      next: (profile) => {
        this.profile.set(profile);
        this.profileForm.reset({
          full_name: profile.full_name ?? '',
          email: profile.email ?? '',
          preferred_language: profile.preferred_language,
          locale: profile.locale,
        });
        this.preferences.applyProfilePreferences(profile.preferred_language, profile.locale);
        this.profileLoading.set(false);
      },
      error: (error: unknown) => {
        this.profileError.set(this.errorFrom(error, 'Could not load your profile.'));
        this.profileLoading.set(false);
      },
    });
  }

  private loadSessions(): void {
    this.sessionsLoading.set(true);
    this.sessionsError.set('');
    this.api.sessions().subscribe({
      next: (sessions) => {
        this.sessions.set(sessions);
        this.sessionsLoading.set(false);
      },
      error: (error: unknown) => {
        this.sessionsError.set(this.errorFrom(error, 'Could not load your sessions.'));
        this.sessionsLoading.set(false);
      },
    });
  }

  private errorFrom(error: unknown, fallback: string): string {
    return error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
      ? error.error.error
      : this.preferences.translate(fallback);
  }
}
