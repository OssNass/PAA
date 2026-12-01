import { HttpClient } from '@angular/common/http';
import { Injectable, computed, inject, signal } from '@angular/core';
import { Observable, finalize, shareReplay, tap } from 'rxjs';
import { AuthConfig, Session } from './models';

const SESSION_KEY = 'paa_session';

@Injectable({ providedIn: 'root' })
export class AuthService {
  private readonly http = inject(HttpClient);
  private readonly sessionState = signal<Session | null>(this.readSession());
  private refreshRequest?: Observable<Session>;
  readonly passwordLoginEnabled = signal(false);
  readonly registrationEnabled = signal(false);
  readonly oidcEnabled = signal(false);
  readonly oidcButtonCaption = signal('Sign in with OpenID Connect');
  readonly session = this.sessionState.asReadonly();
  readonly isAuthenticated = computed(() => this.sessionState() !== null);

  get accessToken(): string | null {
    return this.sessionState()?.access_token ?? null;
  }

  get refreshToken(): string | null {
    return this.sessionState()?.refresh_token ?? null;
  }

  loadAuthConfig(): void {
    this.http.get<AuthConfig>('/auth/config').subscribe({
      next: (config) => {
        this.passwordLoginEnabled.set(config.password_login_enabled);
        this.registrationEnabled.set(config.registration_enabled);
        this.oidcEnabled.set(config.oidc_enabled);
        this.oidcButtonCaption.set(config.oidc_button_caption);
      },
      error: (error: unknown) => {
        this.passwordLoginEnabled.set(false);
        this.registrationEnabled.set(false);
        this.oidcEnabled.set(false);
        console.error('Could not load authentication configuration.', error);
      },
    });
  }

  login(email: string, password: string): Observable<Session> {
    return this.http
      .post<Session>('/auth/login', { email, password, device_name: 'Web browser' })
      .pipe(tap((session) => this.save(session)));
  }

  register(fullName: string, email: string, password: string): Observable<Session> {
    return this.http
      .post<Session>('/auth/register', {
        full_name: fullName,
        email,
        password,
        device_name: 'Web browser',
      })
      .pipe(tap((session) => this.save(session)));
  }

  completeOidcLogin(session: Session): void {
    this.save(session);
  }

  refresh(): Observable<Session> {
    if (this.refreshRequest) {
      return this.refreshRequest;
    }
    const refreshToken = this.refreshToken;
    if (!refreshToken) {
      throw new Error('No refresh token is available.');
    }
    this.refreshRequest = this.http
      .post<Session>('/auth/refresh', { refresh_token: refreshToken })
      .pipe(
        tap((session) => this.save(session)),
        finalize(() => (this.refreshRequest = undefined)),
        shareReplay({ bufferSize: 1, refCount: false }),
      );
    return this.refreshRequest;
  }

  logout(): void {
    if (this.accessToken) {
      this.http.post('/auth/logout', {}).subscribe({
        error: (error: unknown) => console.error('Could not revoke the server session.', error),
      });
    }
    this.clear();
  }

  clear(): void {
    localStorage.removeItem(SESSION_KEY);
    this.sessionState.set(null);
  }

  updateFullName(fullName: string | null): void {
    const session = this.sessionState();
    if (!session) return;
    this.save({ ...session, full_name: fullName });
  }

  private save(session: Session): void {
    localStorage.setItem(SESSION_KEY, JSON.stringify(session));
    this.sessionState.set(session);
  }

  private readSession(): Session | null {
    try {
      const value = localStorage.getItem(SESSION_KEY);
      return value ? (JSON.parse(value) as Session) : null;
    } catch {
      localStorage.removeItem(SESSION_KEY);
      return null;
    }
  }
}
