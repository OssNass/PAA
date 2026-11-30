import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { AuthService } from '../core/auth.service';
import { PreferencesService } from '../core/preferences.service';

@Component({
  imports: [ReactiveFormsModule, TranslatePipe],
  selector: 'app-login-page',
  templateUrl: './login-page.html',
})
export class LoginPage implements OnInit {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);
  protected readonly preferences = inject(PreferencesService);
  protected readonly registrationEnabled = this.auth.registrationEnabled;
  protected readonly isRegistering = signal(false);
  protected readonly busy = signal(false);
  protected readonly errorMessage = signal('');
  protected readonly form = new FormGroup({
    full_name: new FormControl('', { nonNullable: true }),
    email: new FormControl('', {
      nonNullable: true,
      validators: [Validators.required, Validators.email],
    }),
    password: new FormControl('', {
      nonNullable: true,
      validators: [Validators.required, Validators.minLength(12)],
    }),
  });

  ngOnInit(): void {
    this.auth.loadAuthConfig();
  }

  protected toggleMode(): void {
    if (!this.registrationEnabled() && !this.isRegistering()) return;
    this.isRegistering.update((value) => !value);
    this.form.controls.full_name.setValidators(
      this.isRegistering() ? [Validators.required, Validators.maxLength(200)] : [],
    );
    this.form.controls.full_name.updateValueAndValidity();
    this.errorMessage.set('');
  }

  protected onLanguageChange(event: Event): void {
    const language = (event.currentTarget as HTMLSelectElement).value;
    this.preferences.setLanguage(language === 'ar' ? 'ar' : 'en');
  }

  protected onLocaleChange(event: Event): void {
    const value = (event.currentTarget as HTMLSelectElement).value;
    void this.preferences.setLocale(value).catch((error: unknown) =>
      console.error('Could not apply the selected locale.', error),
    );
  }

  protected submit(): void {
    this.form.markAllAsTouched();
    if (this.form.invalid) return;
    this.busy.set(true);
    this.errorMessage.set('');
    const { full_name, email, password } = this.form.getRawValue();
    const request = this.isRegistering()
      ? this.auth.register(full_name, email, password)
      : this.auth.login(email, password);
    request.subscribe({
      next: () => {
        this.busy.set(false);
        void this.router.navigateByUrl('/');
      },
      error: (error: unknown) => {
        this.busy.set(false);
        this.errorMessage.set(
          error instanceof HttpErrorResponse && typeof error.error?.error === 'string'
            ? error.error.error
            : this.preferences.translate('Could not sign in. Check your connection and try again.'),
        );
      },
    });
  }
}
