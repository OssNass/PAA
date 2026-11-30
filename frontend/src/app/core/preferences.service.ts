import { DOCUMENT, registerLocaleData } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import { Injectable, computed, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { firstValueFrom } from 'rxjs';

export type PreferredLanguage = 'en' | 'ar';
export type AppLocale = string;
export type AppTheme = 'light' | 'dark';

@Injectable({ providedIn: 'root' })
export class PreferencesService {
  private readonly document = inject(DOCUMENT);
  private readonly translateService = inject(TranslateService);
  private readonly http = inject(HttpClient);
  private readonly localeCodes = signal(['en-US']);
  private readonly localeOptionsLoaded: Promise<string[]>;
  readonly preferredLanguage = signal<PreferredLanguage>(this.readLanguage());
  readonly locale = signal<AppLocale>('en-US');
  readonly theme = signal<AppTheme>(this.readTheme());
  readonly locales = computed(() => {
    const displayNames = new Intl.DisplayNames([this.preferredLanguage()], { type: 'language' });
    const collator = new Intl.Collator(this.preferredLanguage());
    return this.localeCodes()
      .map((code) => ({
        code,
        label: `${displayNames.of(code) ?? code} (${code})`,
      }))
      .sort((left, right) => collator.compare(left.label, right.label));
  });
  private localeLoadRequest = 0;

  constructor() {
    this.translateService.setFallbackLang('en');
    this.applyPreferences();
    this.setLanguage(this.preferredLanguage());
    this.localeOptionsLoaded = firstValueFrom(
      this.http.get<string[]>('/assets/locales.json'),
    ).then((locales) => {
      const codes = [...new Set(['en-US', ...locales])];
      this.localeCodes.set(codes);
      return codes;
    });
    void this.localeOptionsLoaded.catch((error: unknown) =>
      console.error('Could not load available locales.', error),
    );
    void this.setLocale(this.readLocale()).catch((error: unknown) =>
      console.error('Could not restore the saved locale.', error),
    );
  }

  setLanguage(language: PreferredLanguage): void {
    this.preferredLanguage.set(language);
    localStorage.setItem('paa.language', language);
    this.translateService.use(language).subscribe({
      error: (error: unknown) => console.error(`Could not load ${language} translations.`, error),
    });
    this.applyPreferences();
  }

  async setLocale(locale: AppLocale): Promise<void> {
    const availableLocales = await this.localeOptionsLoaded;
    if (!availableLocales.includes(locale)) {
      throw new Error(`Unsupported locale: ${locale}`);
    }
    const request = ++this.localeLoadRequest;
    if (locale !== 'en-US') {
      const { localeLoaders } = await import('./locale-loaders');
      const loadLocaleData = localeLoaders[locale];
      if (!loadLocaleData) throw new Error(`No locale data is available for ${locale}`);
      const localeData = await loadLocaleData();
      if (request !== this.localeLoadRequest) return;
      registerLocaleData(localeData.default, locale);
    }
    if (request !== this.localeLoadRequest) return;
    this.locale.set(locale);
    localStorage.setItem('paa.locale', locale);
  }

  applyProfilePreferences(language: PreferredLanguage, locale: AppLocale): void {
    this.setLanguage(language);
    void this.setLocale(locale).catch((error: unknown) =>
      console.error(`Could not load locale ${locale}.`, error),
    );
  }

  toggleTheme(): void {
    const theme = this.theme() === 'light' ? 'dark' : 'light';
    this.theme.set(theme);
    localStorage.setItem('paa.theme', theme);
    this.applyPreferences();
  }

  translate(value: string): string {
    const translated = this.translateService.instant(value);
    return typeof translated === 'string' ? translated : value;
  }

  formatLocale(): string {
    return this.locale();
  }

  private readLanguage(): PreferredLanguage {
    return localStorage.getItem('paa.language') === 'ar' ? 'ar' : 'en';
  }

  private readLocale(): AppLocale {
    return localStorage.getItem('paa.locale') ?? 'en-US';
  }

  private readTheme(): AppTheme {
    return localStorage.getItem('paa.theme') === 'dark' ? 'dark' : 'light';
  }

  private applyPreferences(): void {
    const html = this.document.documentElement;
    html.lang = this.preferredLanguage();
    html.dir = this.preferredLanguage() === 'ar' ? 'rtl' : 'ltr';
    html.classList.toggle('dark', this.theme() === 'dark');
    html.style.colorScheme = this.theme();
    this.document.querySelector('meta[name="theme-color"]')?.setAttribute(
      'content',
      this.theme() === 'dark' ? '#111827' : '#f3f5f8',
    );
  }
}
