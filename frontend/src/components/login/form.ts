// Login form: data shape, validation and error messages.
// No React here, so it's testable on its own (see form.test.ts).

import type { ApiError } from '@/lib/api/client';
import { errorMessage } from '@/lib/api/errors';
import { m } from '@/paraglide/messages.js';

export type LoginForm = {
  email: string;
  password: string;
};

export type LoginField = keyof LoginForm;
export type LoginErrors = Partial<Record<LoginField, string>>;

export const EMPTY_LOGIN: LoginForm = { email: '', password: '' };

// Only checks that both fields are filled in. No "is this a valid email"
// or "is the password long enough" here: the server answers the same
// thing for every wrong pair, and an old account might predate a rule.
export function validateLogin(form: LoginForm): LoginErrors {
  const errors: LoginErrors = {};
  if (form.email.trim() === '') errors.email = m.login_error_email_required();
  if (form.password === '') errors.password = m.login_error_password_required();
  return errors;
}

// An API error, turned into the message shown in the banner.
//
// Always a banner, never under a field: "wrong password" under the
// password field would tell an attacker the email exists (US-02).
// The back end helps: unknown email, wrong password and locked account
// all come back as the same `invalid_credentials`.
export function loginErrorMessage(error: ApiError): string {
  switch (error.code) {
    case 'invalid_credentials':
      // Mentions the lockout, since a locked account gets this same code
      return m.login_error_invalid_credentials();
    case 'too_many_requests':
      // Too many failed logins from this network (per-IP limit). Says how
      // long to wait when the server tells us; generic message otherwise
      return error.retryAfter === undefined
        ? errorMessage(error.code)
        : m.login_error_too_many_requests({
            minutes: retryMinutes(error.retryAfter),
          });
    case 'forbidden':
      // Only sent after a CORRECT password (disabled account, suspended
      // or closed company), so it reveals nothing to an attacker
      return m.login_error_forbidden();
    default:
      // network_error, internal_error…: the generic message for the code
      return errorMessage(error.code);
  }
}

// Seconds -> whole minutes, rounded UP: "retry in 0 min" would be wrong,
// and retrying a few seconds late is better than a few seconds early.
export function retryMinutes(seconds: number): number {
  return Math.max(1, Math.ceil(seconds / 60));
}
