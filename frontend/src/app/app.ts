import { Component, effect, inject } from '@angular/core';
import { Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { ApiService } from './core/api.service';
import { AuthService } from './core/auth.service';
import { PreferencesService } from './core/preferences.service';

@Component({
  imports: [RouterLink, RouterLinkActive, RouterOutlet, TranslatePipe],
  selector: 'app-root',
  templateUrl: './app.html',
})
export class App {
  protected readonly auth = inject(AuthService);
  protected readonly preferences = inject(PreferencesService);
  private readonly api = inject(ApiService);
  private readonly router = inject(Router);
  private readonly profilePreferencesEffect = effect(() => {
    if (!this.auth.isAuthenticated()) return;
    this.api.profile().subscribe({
      next: (profile) =>
        this.preferences.applyProfilePreferences(profile.preferred_language, profile.locale),
      error: (error: unknown) =>
        console.error('Could not load profile preferences.', error),
    });
  });

  protected readonly navigation = [
    { label: 'Overview', path: '/' },
    { label: 'Accounts', path: '/accounts' },
    { label: 'Transactions', path: '/transactions' },
    { label: 'Configuration', path: '/settings' },
  ];

  protected logout(): void {
    this.auth.logout();
    void this.router.navigateByUrl('/login');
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
}
