import { describe, expect, test } from 'bun:test';
import { isValidBelgianVat, normalizeVat } from './vat';

// Same cases as the Rust unit tests in vat.rs, so both sides agree
describe('isValidBelgianVat', () => {
  test('accepts a clean number', () => {
    expect(isValidBelgianVat('BE0403219991')).toBe(true);
  });

  test('accepts spaces, dots and a lowercase prefix', () => {
    expect(isValidBelgianVat('be 0403.219.991')).toBe(true);
  });

  test('accepts a checksum of 97', () => {
    expect(isValidBelgianVat('BE0000000097')).toBe(true);
  });

  test('rejects a wrong checksum', () => {
    expect(isValidBelgianVat('BE0403219992')).toBe(false);
  });

  test('rejects another country, a missing prefix and a bad first digit', () => {
    expect(isValidBelgianVat('FR0403219991')).toBe(false);
    expect(isValidBelgianVat('0403219991')).toBe(false);
    expect(isValidBelgianVat('BE2403219991')).toBe(false);
  });

  test('rejects too short, too long and empty', () => {
    expect(isValidBelgianVat('BE040321999')).toBe(false);
    expect(isValidBelgianVat('BE04032199910')).toBe(false);
    expect(isValidBelgianVat('')).toBe(false);
  });
});

describe('normalizeVat', () => {
  test('keeps only letters and digits, uppercased', () => {
    expect(normalizeVat(' be 0403.219-991 ')).toBe('BE0403219991');
  });
});
