import { describe, expect, test } from 'bun:test';
import {
  EMPTY_FORM,
  FIELD_STEP,
  fromApiError,
  type RegisterForm,
  toRequestBody,
  validateStep,
} from './form';

const filled: RegisterForm = {
  firstName: 'Cian',
  lastName: 'Jones',
  email: 'cian@example.com',
  password: 'pizza du vendredi soir',
  passwordConfirm: 'pizza du vendredi soir',
  legalName: 'My Italian Friends SRL',
  vatNumber: 'BE 0812.345.603',
  street: 'Grand-Place 1',
  postalCode: '1348',
  city: 'Louvain-la-Neuve',
};

describe('validateStep', () => {
  test('a filled form has no errors on steps 1 and 2', () => {
    expect(validateStep(1, filled)).toEqual({});
    expect(validateStep(2, filled)).toEqual({});
  });

  test('step 1 only reports step 1 fields', () => {
    const errors = validateStep(1, EMPTY_FORM);
    for (const field of Object.keys(errors)) {
      expect(FIELD_STEP[field as keyof RegisterForm]).toBe(1);
    }
    expect(Object.keys(errors)).not.toContain('vatNumber');
  });

  test('step 1 rejects a short password and a mismatched confirmation', () => {
    const errors = validateStep(1, {
      ...filled,
      password: 'short',
      passwordConfirm: 'shorts',
    });
    expect(Object.keys(errors).sort()).toEqual(['password', 'passwordConfirm']);
  });

  test('step 1 rejects a password over 128 characters, accepts exactly 128', () => {
    const tooLong = 'a'.repeat(129);
    expect(
      Object.keys(
        validateStep(1, {
          ...filled,
          password: tooLong,
          passwordConfirm: tooLong,
        }),
      ),
    ).toEqual(['password']);

    // Characters, not UTF-16 units or bytes: 128 "é" is exactly the limit
    const limit = 'é'.repeat(128);
    expect(
      validateStep(1, { ...filled, password: limit, passwordConfirm: limit }),
    ).toEqual({});
  });

  test('step 2 rejects an invalid VAT checksum', () => {
    const errors = validateStep(2, { ...filled, vatNumber: 'BE0403219990' });
    expect(Object.keys(errors)).toEqual(['vatNumber']);
  });

  test('step 3 (review) has nothing of its own to validate', () => {
    expect(validateStep(3, EMPTY_FORM)).toEqual({});
  });
});

describe('toRequestBody', () => {
  test('matches the back end RegisterRequest and leaves out the confirmation', () => {
    const body = toRequestBody(filled);
    expect(body).toEqual({
      email: 'cian@example.com',
      password: 'pizza du vendredi soir',
      first_name: 'Cian',
      last_name: 'Jones',
      company: {
        legal_name: 'My Italian Friends SRL',
        vat_number: 'BE 0812.345.603',
        street: 'Grand-Place 1',
        postal_code: '1348',
        city: 'Louvain-la-Neuve',
        country: 'BE',
      },
    });
    expect(JSON.stringify(body)).not.toContain('passwordConfirm');
  });
});

describe('fromApiError', () => {
  test('maps the API field to the form field, and so to its step', () => {
    const email = fromApiError({
      code: 'conflict',
      status: 409,
      field: 'email',
    });
    expect(email.field).toBe('email');
    expect(FIELD_STEP[email.field ?? 'email']).toBe(1);

    const vat = fromApiError({
      code: 'validation_error',
      status: 400,
      field: 'vat_number',
    });
    expect(vat.field).toBe('vatNumber');
    expect(FIELD_STEP[vat.field ?? 'email']).toBe(2);
  });

  test('a server password error is shown under the password field', () => {
    const result = fromApiError({
      code: 'validation_error',
      status: 400,
      field: 'password',
    });
    expect(result.field).toBe('password');
    // Both limits, since the server doesn't say which one failed
    expect(result.message).toContain('10');
    expect(result.message).toContain('128');
  });

  test('an error without a field has no field (shown in the banner)', () => {
    const result = fromApiError({ code: 'network_error', status: 0 });
    expect(result.field).toBeUndefined();
    expect(result.message.length).toBeGreaterThan(0);
  });
});
