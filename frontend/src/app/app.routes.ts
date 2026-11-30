import { Routes } from '@angular/router';
import { authGuard, guestGuard } from './core/auth.guard';
import { AccountsPage } from './pages/accounts-page';
import { Dashboard } from './pages/dashboard';
import { LoginPage } from './pages/login-page';
import { SettingsPage } from './pages/settings-page';
import { TransactionsPage } from './pages/transactions-page';

export const routes: Routes = [
  {
    path: 'login',
    component: LoginPage,
    canActivate: [guestGuard],
    title: 'Sign in | PAA',
  },
  {
    path: '',
    component: Dashboard,
    canActivate: [authGuard],
    title: 'Overview | PAA',
  },
  {
    path: 'accounts',
    component: AccountsPage,
    canActivate: [authGuard],
    title: 'Accounts | PAA',
  },
  {
    path: 'transactions',
    component: TransactionsPage,
    canActivate: [authGuard],
    title: 'Transactions | PAA',
  },
  {
    path: 'settings',
    component: SettingsPage,
    canActivate: [authGuard],
    title: 'Configuration | PAA',
  },
  {
    path: 'categories',
    redirectTo: 'settings',
  },
  {
    path: 'payees',
    redirectTo: 'settings',
  },
  { path: '**', redirectTo: '' },
];
