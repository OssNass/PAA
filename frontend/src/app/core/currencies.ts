export interface CurrencyOption {
  code: string;
  name: string;
}

const fallbackCurrencies = [
  'AED',
  'ARS',
  'AUD',
  'BDT',
  'BHD',
  'BRL',
  'CAD',
  'CHF',
  'CLP',
  'CNY',
  'COP',
  'CZK',
  'DKK',
  'EGP',
  'EUR',
  'GBP',
  'HKD',
  'HUF',
  'IDR',
  'ILS',
  'INR',
  'JPY',
  'KES',
  'KRW',
  'KWD',
  'MAD',
  'MXN',
  'MYR',
  'NGN',
  'NOK',
  'NPR',
  'NZD',
  'OMR',
  'PEN',
  'PHP',
  'PKR',
  'PLN',
  'QAR',
  'RON',
  'SAR',
  'SEK',
  'SGD',
  'THB',
  'TRY',
  'TWD',
  'TZS',
  'UAH',
  'USD',
  'VND',
  'ZAR',
];

export function getCurrencies(): CurrencyOption[] {
  const intl = Intl as typeof Intl & {
    supportedValuesOf?: (key: 'currency') => string[];
  };
  const codes = intl.supportedValuesOf?.('currency') ?? fallbackCurrencies;
  const names = new Intl.DisplayNames(['en'], { type: 'currency' });
  return codes
    .map((code) => ({ code, name: names.of(code) ?? code }))
    .sort((left, right) => left.name.localeCompare(right.name));
}
