import { describe, expect, test } from 'bun:test';
import { DEFAULT_AFTER_LOGIN, safeRedirect } from './redirect';

describe('safeRedirect', () => {
  test('keeps a path on our own site, with its query string', () => {
    expect(safeRedirect('/dashboard/history')).toBe('/dashboard/history');
    expect(safeRedirect('/dashboard/history?day=2026-11-29')).toBe(
      '/dashboard/history?day=2026-11-29',
    );
  });

  test('falls back to the dashboard when there is no redirect', () => {
    expect(safeRedirect(undefined)).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect('')).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect(42)).toBe(DEFAULT_AFTER_LOGIN);
  });

  test('refuses links to another site (open redirect)', () => {
    expect(safeRedirect('https://evil.example')).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect('//evil.example')).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect('/\\evil.example')).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect('javascript:alert(1)')).toBe(DEFAULT_AFTER_LOGIN);
  });

  test('never sends the user back to the login page', () => {
    expect(safeRedirect('/login')).toBe(DEFAULT_AFTER_LOGIN);
    expect(safeRedirect('/login?redirect=/dashboard')).toBe(
      DEFAULT_AFTER_LOGIN,
    );
  });
});
