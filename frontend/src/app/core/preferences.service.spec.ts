import { DatePipe } from '@angular/common';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { PreferencesService } from './preferences.service';

describe('PreferencesService', () => {
  beforeEach(() => {
    localStorage.removeItem('paa.language');
    localStorage.removeItem('paa.locale');
    localStorage.removeItem('paa.theme');
    TestBed.configureTestingModule({
      providers: [provideTranslateService(), provideHttpClient(), provideHttpClientTesting()],
    });
  });

  afterEach(() => {
    localStorage.removeItem('paa.language');
    localStorage.removeItem('paa.locale');
    localStorage.removeItem('paa.theme');
    document.documentElement.classList.remove('dark');
    document.documentElement.lang = 'en';
    document.documentElement.dir = 'ltr';
    document.documentElement.style.colorScheme = '';
    TestBed.inject(HttpTestingController).verify();
  });

  it('keeps preferred language separate from regional locale', async () => {
    const preferences = TestBed.inject(PreferencesService);
    TestBed.inject(HttpTestingController).expectOne('/assets/locales.json').flush(['ar-EG']);

    preferences.setLanguage('ar');
    await preferences.setLocale('ar-EG');

    expect(localStorage.getItem('paa.language')).toBe('ar');
    expect(localStorage.getItem('paa.locale')).toBe('ar-EG');
    expect(document.documentElement.lang).toBe('ar');
    expect(document.documentElement.dir).toBe('rtl');
    expect(preferences.formatLocale()).toBe('ar-EG');
    const date = '2026-03-17T14:35:00Z';
    const localizedDate = new DatePipe(preferences.formatLocale()).transform(date, 'medium');
    const englishDate = new DatePipe('en-US').transform(date, 'medium');
    expect(localizedDate).not.toBe(englishDate);
    expect(localizedDate).toContain(':');
    expect(preferences.locales().map(({ code }) => code)).toContain('ar-EG');
  });

  it('toggles and persists dark mode', () => {
    const preferences = TestBed.inject(PreferencesService);
    TestBed.inject(HttpTestingController).expectOne('/assets/locales.json').flush(['en-US']);

    preferences.toggleTheme();

    expect(localStorage.getItem('paa.theme')).toBe('dark');
    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(document.documentElement.style.colorScheme).toBe('dark');
  });
});
