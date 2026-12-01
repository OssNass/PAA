import { HttpErrorResponse } from '@angular/common/http';
import { Component, OnDestroy, OnInit, inject, signal } from '@angular/core';
import { FormControl, FormGroup, ReactiveFormsModule, Validators } from '@angular/forms';
import { Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { AuthService } from '../core/auth.service';
import type { Session } from '../core/models';
import { PreferencesService } from '../core/preferences.service';

@Component({
  imports: [ReactiveFormsModule, TranslatePipe],
  selector: 'app-login-page',
  templateUrl: './login-page.html',
})
export class LoginPage implements OnDestroy, OnInit {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);
  protected readonly preferences = inject(PreferencesService);
  protected readonly passwordLoginEnabled = this.auth.passwordLoginEnabled;
  protected readonly registrationEnabled = this.auth.registrationEnabled;
  protected readonly oidcEnabled = this.auth.oidcEnabled;
  protected readonly oidcButtonCaption = this.auth.oidcButtonCaption;
  protected readonly isRegistering = signal(false);
  protected readonly busy = signal(false);
  protected readonly errorMessage = signal('');
  private oidcPopup: Window | null = null;
  private oidcPopupPoll: number | null = null;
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
    window.addEventListener('message', this.handleOidcMessage);
  }

  ngOnDestroy(): void {
    window.removeEventListener('message', this.handleOidcMessage);
    this.stopOidcPopupPoll();
    this.oidcPopup?.close();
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

  protected startOidcLogin(): void {
    this.errorMessage.set('');
    const popup = window.open(
      '/auth/oidc/start',
      'paa-oidc-login',
      'popup,width=500,height=700',
    );
    if (!popup) {
      this.errorMessage.set(
        this.preferences.translate('Allow pop-ups to sign in with OpenID Connect.'),
      );
      return;
    }

    this.oidcPopup = popup;
    this.busy.set(true);
    this.oidcPopupPoll = window.setInterval(() => {
      if (this.oidcPopup?.closed) {
        this.stopOidcPopupPoll();
        this.oidcPopup = null;
        this.busy.set(false);
      }
    }, 500);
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

  private readonly handleOidcMessage = (event: MessageEvent<unknown>): void => {
    if (
      event.origin !== window.location.origin ||
      event.source !== this.oidcPopup ||
      !isOidcSuccessMessage(event.data)
    ) {
      return;
    }

    this.auth.completeOidcLogin(event.data.session);
    this.oidcPopup?.close();
    this.oidcPopup = null;
    this.stopOidcPopupPoll();
    this.busy.set(false);
    void this.router.navigateByUrl('/');
  };

  private stopOidcPopupPoll(): void {
    if (this.oidcPopupPoll !== null) {
      window.clearInterval(this.oidcPopupPoll);
      this.oidcPopupPoll = null;
    }
  }
}

function isOidcSuccessMessage(
  value: unknown,
): value is { type: 'paa-oidc-success'; session: Session } {
  if (typeof value !== 'object' || value === null) return false;
  const message = value as Record<string, unknown>;
  if (message['type'] !== 'paa-oidc-success') return false;
  const session = message['session'];
  if (typeof session !== 'object' || session === null) return false;
  const data = session as Record<string, unknown>;
  return (
    typeof data['access_token'] === 'string' &&
    data['token_type'] === 'Bearer' &&
    typeof data['access_expires_at'] === 'string' &&
    typeof data['refresh_token'] === 'string' &&
    typeof data['refresh_expires_at'] === 'string' &&
    (typeof data['full_name'] === 'string' || data['full_name'] === null) &&
    typeof data['session_id'] === 'string'
  );
}
