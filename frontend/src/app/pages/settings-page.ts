import { DatePipe } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import type { IconDefinition } from '@fortawesome/free-solid-svg-icons';
import { forkJoin } from 'rxjs';
import { ApiService } from '../core/api.service';
import { AuthService } from '../core/auth.service';
import { AppLocale, PreferredLanguage, PreferencesService } from '../core/preferences.service';
import { AuthSessionSummary, Category, Payee, UserProfile } from '../core/models';

interface FontAwesomeChoice {
  name: string;
  icon: IconDefinition;
}

@Component({
  imports: [DatePipe, ReactiveFormsModule, TranslatePipe],
  selector: 'app-settings-page',
  templateUrl: './settings-page.html',
})
export class SettingsPage implements OnInit {
  private static readonly maxIconBytes = 512 * 1024;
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
  protected readonly iconSearch = signal('');
  protected readonly fontAwesomeChoices = signal<FontAwesomeChoice[]>([]);
  protected readonly fontAwesomeLoading = signal(false);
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
    const value = (event.currentTarget as HTMLSelectElement).value;
    const locale: AppLocale = value;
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
    this.loadFontAwesomeChoices();
    this.editingCategoryId.set(null);
    this.categoryForm.reset({ name: '', parent_id: '' });
    this.categoryIcon.set(null);
    this.categoryFormVisible.set(true);
    this.categoryError.set('');
    this.successMessage.set('');
  }

  protected startCategoryEdit(category: Category): void {
    this.loadFontAwesomeChoices();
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

  protected async onCategoryIconSelected(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;

    this.categoryError.set('');
    try {
      if (file.size > SettingsPage.maxIconBytes) {
        this.categoryError.set(
          this.preferences.translate('Choose an image no larger than 512 KiB.'),
        );
        return;
      }

      const bytes = new Uint8Array(await file.arrayBuffer());
      if (!this.uploadImageMimeType(bytes)) {
        this.categoryError.set(this.preferences.translate('Choose a PNG, JPEG, or ICO image.'));
        return;
      }

      let binary = '';
      for (let offset = 0; offset < bytes.length; offset += 0x8000) {
        binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
      }
      this.categoryIcon.set(btoa(binary));
    } catch {
      this.categoryError.set(
        this.preferences.translate('Could not read the selected image. Please try again.'),
      );
    } finally {
      input.value = '';
    }
  }

  protected removeCategoryIcon(): void {
    this.categoryIcon.set(null);
    this.categoryError.set('');
  }

  protected onIconSearch(event: Event): void {
    this.iconSearch.set((event.currentTarget as HTMLInputElement).value);
  }

  protected filteredFontAwesomeChoices(): FontAwesomeChoice[] {
    const query = this.iconSearch().trim().toLowerCase();
    const choices = this.fontAwesomeChoices();
    const matches = query
      ? choices.filter((choice) => choice.name.toLowerCase().includes(query))
      : choices;
    return matches.slice(0, 60);
  }

  protected iconViewBox(icon: IconDefinition): string {
    return `0 0 ${icon.icon[0]} ${icon.icon[1]}`;
  }

  protected iconPaths(icon: IconDefinition): string[] {
    const paths = icon.icon[4];
    return Array.isArray(paths) ? paths : [paths];
  }

  protected async selectFontAwesomeIcon(icon: IconDefinition): Promise<void> {
    this.categoryError.set('');
    try {
      const [width, height, , , paths] = icon.icon;
      const pathElements = (Array.isArray(paths) ? paths : [paths])
        .map((path) => `<path fill="#4d7050" d="${path}"/>`)
        .join('');
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 ${width} ${height}">${pathElements}</svg>`;
      const image = new Image();
      const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
      try {
        image.src = url;
        await image.decode();
        const canvas = document.createElement('canvas');
        canvas.width = 128;
        canvas.height = 128;
        const context = canvas.getContext('2d');
        if (!context) throw new Error('Canvas is unavailable.');
        const scale = Math.min(128 / width, 128 / height);
        const renderWidth = width * scale;
        const renderHeight = height * scale;
        context.drawImage(
          image,
          (128 - renderWidth) / 2,
          (128 - renderHeight) / 2,
          renderWidth,
          renderHeight,
        );
        this.categoryIcon.set(canvas.toDataURL('image/png').split(',')[1] ?? null);
      } finally {
        URL.revokeObjectURL(url);
      }
    } catch {
      this.categoryError.set(
        this.preferences.translate('Could not create this icon. Please choose another one.'),
      );
    }
  }

  protected categoryIconSource(icon: string | null): string | null {
    if (!icon) return null;
    const mimeType = icon.startsWith('iVBORw0KGgo')
      ? 'image/png'
      : icon.startsWith('/9j/')
        ? 'image/jpeg'
        : icon.startsWith('R0lGOD')
          ? 'image/gif'
          : icon.startsWith('UklGR')
            ? 'image/webp'
            : icon.startsWith('AAAB')
              ? 'image/x-icon'
              : null;
    return mimeType ? `data:${mimeType};base64,${icon}` : null;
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

  private loadFontAwesomeChoices(): void {
    if (this.fontAwesomeChoices().length || this.fontAwesomeLoading()) return;
    this.fontAwesomeLoading.set(true);
    import('@fortawesome/free-solid-svg-icons')
      .then(({ fas }) => {
        this.fontAwesomeChoices.set(
          Object.entries(fas)
            .map(([name, icon]) => ({ name, icon }))
            .sort((left, right) => left.name.localeCompare(right.name)),
        );
      })
      .catch(() => {
        this.categoryError.set(
          this.preferences.translate('Could not load the Font Awesome icon library.'),
        );
      })
      .finally(() => this.fontAwesomeLoading.set(false));
  }

  private uploadImageMimeType(bytes: Uint8Array): string | null {
    if (
      bytes.length >= 8 &&
      bytes[0] === 0x89 &&
      bytes[1] === 0x50 &&
      bytes[2] === 0x4e &&
      bytes[3] === 0x47 &&
      bytes[4] === 0x0d &&
      bytes[5] === 0x0a &&
      bytes[6] === 0x1a &&
      bytes[7] === 0x0a
    ) {
      return 'image/png';
    }
    if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
      return 'image/jpeg';
    }
    if (bytes.length >= 6 && bytes[0] === 0 && bytes[1] === 0 && bytes[2] === 1 && bytes[3] === 0) {
      return 'image/x-icon';
    }
    return null;
  }
}
