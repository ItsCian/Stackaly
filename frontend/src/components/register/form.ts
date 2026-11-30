// Sign-up form: data shape, per-step validation, and the mapping between
// the API's field names and the form's. No React here, so it's testable
// on its own (see form.test.ts).

import type { ApiError } from '@/lib/api/client';
import { errorMessage } from '@/lib/api/errors';
import {
  MAX_PASSWORD_CHARS,
  MIN_PASSWORD_CHARS,
  passwordLength,
} from '@/lib/validation/password';
import { isValidBelgianVat } from '@/lib/validation/vat';
import { m } from '@/paraglide/messages.js';

export type RegisterForm = {
  firstName: string;
  lastName: string;
  email: string;
  password: string;
  passwordConfirm: string; // checked in the browser only, never sent
  legalName: string;
  vatNumber: string;
  street: string;
  postalCode: string;
  city: string;
};

export type FieldName = keyof RegisterForm;
export type FieldErrors = Partial<Record<FieldName, string>>;
export type Step = 1 | 2 | 3;

export const EMPTY_FORM: RegisterForm = {
  firstName: '',
  lastName: '',
  email: '',
  password: '',
  passwordConfirm: '',
  legalName: '',
  vatNumber: '',
  street: '',
  postalCode: '',
  city: '',
};

// Which step shows each field: an error on a field sends the user there
export const FIELD_STEP: Record<FieldName, Step> = {
  firstName: 1,
  lastName: 1,
  email: 1,
  password: 1,
  passwordConfirm: 1,
  legalName: 2,
  vatNumber: 2,
  street: 2,
  postalCode: 2,
  city: 2,
};

// The back end's `field` values (snake_case) -> the form's names
const API_FIELDS: Record<string, FieldName> = {
  email: 'email',
  password: 'password',
  first_name: 'firstName',
  last_name: 'lastName',
  vat_number: 'vatNumber',
  legal_name: 'legalName',
  street: 'street',
  postal_code: 'postalCode',
  city: 'city',
};

// The JSON body of POST /auth/register (backend: RegisterRequest)
export function toRequestBody(form: RegisterForm) {
  return {
    email: form.email,
    password: form.password,
    first_name: form.firstName,
    last_name: form.lastName,
    company: {
      legal_name: form.legalName,
      vat_number: form.vatNumber,
      street: form.street,
      postal_code: form.postalCode,
      city: form.city,
      country: 'BE', // Belgium only for the MVP
    },
  };
}

// Same rule as the back end: between MIN and MAX characters (not bytes)
function passwordError(password: string): string | undefined {
  const length = passwordLength(password);
  if (length < MIN_PASSWORD_CHARS) {
    return m.register_error_password_too_short({ min: MIN_PASSWORD_CHARS });
  }
  if (length > MAX_PASSWORD_CHARS) {
    return m.register_error_password_too_long({ max: MAX_PASSWORD_CHARS });
  }
  return undefined;
}

const required = (value: string) =>
  value.trim() === '' ? m.register_error_required() : undefined;

// Returns the errors of ONE step. An empty object = the step is valid.
// Called on "Continue", so the user only sees errors for what they just
// filled in, not for the next steps.
export function validateStep(step: Step, form: RegisterForm): FieldErrors {
  const errors: FieldErrors = {};

  if (step === 1) {
    errors.firstName = required(form.firstName);
    errors.lastName = required(form.lastName);
    errors.email =
      required(form.email) ??
      (form.email.includes('@') ? undefined : m.register_error_email_invalid());
    errors.password = passwordError(form.password);
    errors.passwordConfirm =
      form.passwordConfirm !== form.password
        ? m.register_error_password_mismatch()
        : undefined;
  }

  if (step === 2) {
    errors.legalName = required(form.legalName);
    errors.vatNumber =
      required(form.vatNumber) ??
      (isValidBelgianVat(form.vatNumber)
        ? undefined
        : m.register_error_vat_invalid());
    errors.street = required(form.street);
    errors.postalCode = required(form.postalCode);
    errors.city = required(form.city);
  }

  // Drop the undefined entries, so `Object.keys(errors).length` means
  // "number of errors"
  return Object.fromEntries(
    Object.entries(errors).filter(([, message]) => message !== undefined),
  );
}

// An API error, turned into what the form should show:
// - field: the form field at fault (or undefined for a general error)
// - message: translated, from the error code AND the field
export function fromApiError(error: ApiError): {
  field?: FieldName;
  message: string;
} {
  const field = error.field ? API_FIELDS[error.field] : undefined;

  if (error.code === 'conflict' && field === 'email') {
    return { field, message: m.register_error_email_taken() };
  }
  if (error.code === 'conflict' && field === 'vatNumber') {
    return { field, message: m.register_error_vat_taken() };
  }
  if (error.code === 'validation_error' && field === 'email') {
    return { field, message: m.register_error_email_invalid() };
  }
  if (error.code === 'validation_error' && field === 'vatNumber') {
    return { field, message: m.register_error_vat_invalid() };
  }
  if (error.code === 'validation_error' && field === 'password') {
    // The server doesn't say which rule failed (too short or too long):
    // show both limits. Rare anyway, since validateStep checks them first.
    return {
      field,
      message: m.register_error_password_length({
        min: MIN_PASSWORD_CHARS,
        max: MAX_PASSWORD_CHARS,
      }),
    };
  }

  // Anything else: the generic message for the code, under the field if
  // the server named one, otherwise in the banner
  return { field, message: errorMessage(error.code) };
}
