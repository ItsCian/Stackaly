import { describe, expect, test } from 'bun:test';
import { passwordLength, passwordScore } from './password';

describe('passwordScore', () => {
  test('empty is 0', () => {
    expect(passwordScore('')).toBe(0);
  });

  test('under 10 characters is always "too short", whatever its mix', () => {
    expect(passwordScore('Ab1!')).toBe(1);
    expect(passwordScore('aaaaaaaaa')).toBe(1);
  });

  test('10 plain letters is weak', () => {
    expect(passwordScore('aaaaaaaaaa')).toBe(2);
  });

  test('a long passphrase scores well', () => {
    // 22 chars (+1), letters only (no mix), spaces (+1)
    expect(passwordScore('pizza du vendredi soir')).toBe(4);
  });

  test('long, mixed and with a symbol is strong', () => {
    expect(passwordScore('Pizza du vendredi 2!')).toBe(5);
  });

  test('counts characters, not bytes: 5 accented letters are too short', () => {
    expect(passwordLength('ééééé')).toBe(5);
    expect(passwordScore('ééééé')).toBe(1);
  });
});
