import { describe, expect, test } from 'bun:test';
import { errorMessage } from '@/lib/api/errors';
import {
  EMPTY_LOGIN,
  loginErrorMessage,
  retryMinutes,
  validateLogin,
} from './form';

describe('validateLogin', () => {
  test('both fields empty: one error each', () => {
    const errors = validateLogin(EMPTY_LOGIN);
    expect(Object.keys(errors).sort()).toEqual(['email', 'password']);
  });

  test('an email made of spaces counts as empty', () => {
    const errors = validateLogin({ email: '   ', password: 'x' });
    expect(Object.keys(errors)).toEqual(['email']);
  });

  test('filled in: no errors, even with a short password', () => {
    // Length rules are the server's business at login (see form.ts)
    expect(validateLogin({ email: 'cian@example.com', password: 'x' })).toEqual(
      {},
    );
  });
});

describe('loginErrorMessage', () => {
  test('wrong credentials: a dedicated message, not the generic one', () => {
    const message = loginErrorMessage({
      code: 'invalid_credentials',
      status: 401,
    });
    expect(message).not.toBe(errorMessage('invalid_credentials'));
    expect(message.length).toBeGreaterThan(0);
  });

  test('blocked account or company: its own message', () => {
    const message = loginErrorMessage({ code: 'forbidden', status: 403 });
    expect(message).not.toBe(errorMessage('forbidden'));
  });

  test('throttled: says how many minutes to wait', () => {
    const message = loginErrorMessage({
      code: 'too_many_requests',
      status: 429,
      retryAfter: 600, // 10 minutes
    });
    expect(message).toContain('10');
  });

  test('throttled without Retry-After: the generic message', () => {
    expect(loginErrorMessage({ code: 'too_many_requests', status: 429 })).toBe(
      errorMessage('too_many_requests'),
    );
  });

  test('anything else: the generic message for the code', () => {
    expect(loginErrorMessage({ code: 'network_error', status: 0 })).toBe(
      errorMessage('network_error'),
    );
  });
});

describe('retryMinutes', () => {
  test('rounds up, never 0', () => {
    expect(retryMinutes(1)).toBe(1);
    expect(retryMinutes(60)).toBe(1);
    expect(retryMinutes(61)).toBe(2);
    expect(retryMinutes(900)).toBe(15);
  });
});
