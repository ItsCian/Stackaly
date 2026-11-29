// The three step bodies. They hold no state: the route owns the form and
// passes it down, so going back and forth never loses what was typed.

import type * as React from 'react';
import { Button } from '@/components/ui/button';
import { m } from '@/paraglide/messages.js';
import { Field } from './field';
import type { FieldErrors, FieldName, RegisterForm, Step } from './form';
import { PasswordField } from './password-field';

type StepProps = {
  form: RegisterForm;
  errors: FieldErrors;
  // set('email') returns the onChange handler for the email input
  set: (field: FieldName) => (value: string) => void;
};

// Turns an <input> change event into the plain string `set` expects
const input =
  (onValue: (value: string) => void) =>
  (e: React.ChangeEvent<HTMLInputElement>) =>
    onValue(e.target.value);

export function StepAccount({ form, errors, set }: StepProps) {
  const confirmMatches =
    form.passwordConfirm !== '' && form.passwordConfirm === form.password;

  return (
    <div className="flex flex-col gap-4.5">
      <div className="grid grid-cols-2 gap-3.5">
        <Field
          id="firstName"
          label={m.register_first_name()}
          autoComplete="given-name"
          value={form.firstName}
          onChange={input(set('firstName'))}
          error={errors.firstName}
        />
        <Field
          id="lastName"
          label={m.register_last_name()}
          autoComplete="family-name"
          value={form.lastName}
          onChange={input(set('lastName'))}
          error={errors.lastName}
        />
      </div>
      <Field
        id="email"
        type="email"
        label={m.register_email()}
        autoComplete="email"
        placeholder={m.register_email_placeholder()}
        value={form.email}
        onChange={input(set('email'))}
        error={errors.email}
      />
      <PasswordField
        id="password"
        label={m.register_password()}
        value={form.password}
        onChange={set('password')}
        error={errors.password}
        showStrength
        help={m.register_password_tip()}
      />
      <PasswordField
        id="passwordConfirm"
        label={m.register_password_confirm()}
        value={form.passwordConfirm}
        onChange={set('passwordConfirm')}
        error={errors.passwordConfirm}
        help={confirmMatches ? m.register_password_match() : undefined}
        helpTone="success"
      />
    </div>
  );
}

export function StepCompany({ form, errors, set }: StepProps) {
  return (
    <div className="flex flex-col gap-4.5">
      <Field
        id="legalName"
        label={m.register_legal_name()}
        autoComplete="organization"
        value={form.legalName}
        onChange={input(set('legalName'))}
        error={errors.legalName}
      />
      <Field
        id="vatNumber"
        label={m.register_vat_number()}
        placeholder="BE 0123.456.789"
        value={form.vatNumber}
        onChange={input(set('vatNumber'))}
        error={errors.vatNumber}
        help={m.register_vat_help()}
        className="font-mono"
      />
      <Field
        id="street"
        label={m.register_street()}
        autoComplete="address-line1"
        value={form.street}
        onChange={input(set('street'))}
        error={errors.street}
      />
      <div className="grid grid-cols-3 gap-3.5">
        <Field
          id="postalCode"
          label={m.register_postal_code()}
          autoComplete="postal-code"
          inputMode="numeric"
          value={form.postalCode}
          onChange={input(set('postalCode'))}
          error={errors.postalCode}
        />
        <div className="col-span-2">
          <Field
            id="city"
            label={m.register_city()}
            autoComplete="address-level2"
            value={form.city}
            onChange={input(set('city'))}
            error={errors.city}
          />
        </div>
      </div>
      <p className="text-sm text-muted-foreground">
        {m.register_country()} :{' '}
        <strong className="font-semibold text-foreground">
          {m.register_country_belgium()}
        </strong>
      </p>
    </div>
  );
}

export function StepReview({
  form,
  goTo,
}: {
  form: RegisterForm;
  goTo: (step: Step) => void;
}) {
  const sections = [
    {
      title: m.register_step_account(),
      step: 1 as const,
      rows: [
        [m.register_review_name(), `${form.firstName} ${form.lastName}`.trim()],
        [m.register_email(), form.email],
      ],
    },
    {
      title: m.register_step_company(),
      step: 2 as const,
      rows: [
        [m.register_review_legal_name(), form.legalName],
        [m.register_review_vat(), form.vatNumber],
        [
          m.register_review_address(),
          `${form.street}, ${form.postalCode} ${form.city}`,
        ],
      ],
    },
  ];

  return (
    <div className="flex flex-col gap-3">
      {sections.map((section) => (
        <section
          key={section.step}
          className="flex flex-col gap-2.5 rounded-2xl border bg-card px-5 py-4"
        >
          <div className="flex items-center justify-between">
            <h2 className="text-[15px] font-semibold">{section.title}</h2>
            <Button
              type="button"
              variant="link"
              className="h-auto p-0 text-sm font-semibold"
              onClick={() => goTo(section.step)}
            >
              {m.register_edit()}
            </Button>
          </div>
          <dl className="grid grid-cols-[120px_1fr] gap-y-1.5 text-sm">
            {section.rows.map(([term, value]) => (
              <div key={term} className="contents">
                <dt className="text-muted-foreground">{term}</dt>
                <dd className="wrap-break-word">{value}</dd>
              </div>
            ))}
          </dl>
        </section>
      ))}
    </div>
  );
}
