import { createFileRoute, Link, useNavigate } from '@tanstack/react-router';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import logo from '@/assets/logo.svg';
import { AuthAside } from '@/components/register/auth-aside';
import {
  EMPTY_FORM,
  FIELD_STEP,
  type FieldErrors,
  type FieldName,
  fromApiError,
  type RegisterForm,
  type Step,
  toRequestBody,
  validateStep,
} from '@/components/register/form';
import { Stepper } from '@/components/register/stepper';
import {
  StepAccount,
  StepCompany,
  StepReview,
} from '@/components/register/steps';
import { Button } from '@/components/ui/button';
import { api } from '@/lib/api/client';
import { m } from '@/paraglide/messages.js';

export const Route = createFileRoute('/register')({
  component: RegisterPage,
});

const TITLES: Record<Step, { title: () => string; subtitle: () => string }> = {
  1: { title: m.register_title_account, subtitle: m.register_subtitle_account },
  2: { title: m.register_title_company, subtitle: m.register_subtitle_company },
  3: { title: m.register_title_review, subtitle: m.register_subtitle_review },
};

// US-01: register a company and its owner, in 3 steps.
// The steps only exist in the browser: everything is sent in ONE request
// at the end, because the back end creates company + owner + session in a
// single transaction.
function RegisterPage() {
  const navigate = useNavigate();
  const [form, setForm] = useState<RegisterForm>(EMPTY_FORM);
  const [step, setStep] = useState<Step>(1);
  const [errors, setErrors] = useState<FieldErrors>({});
  // An error the server returned without a field (network, 500…)
  const [bannerError, setBannerError] = useState<string>();
  const [submitting, setSubmitting] = useState(false);

  // Move keyboard and screen-reader focus to the title when the step
  // changes, so they know the page content changed. Skipped on first load.
  const headingRef = useRef<HTMLHeadingElement>(null);
  const firstRender = useRef(true);
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs on step change only
  useEffect(() => {
    if (firstRender.current) {
      firstRender.current = false;
      return;
    }
    headingRef.current?.focus();
  }, [step]);

  // set('email')('a@b.be'): updates one field and clears its error,
  // so the red message disappears as soon as the user fixes it
  const set = (field: FieldName) => (value: string) => {
    setForm((current) => ({ ...current, [field]: value }));
    setErrors(({ [field]: _removed, ...rest }) => rest);
  };

  const goTo = (target: Step) => {
    setBannerError(undefined);
    setStep(target);
  };

  async function submit() {
    // Re-check steps 1 and 2: the user may have edited them from step 3
    for (const s of [1, 2] as const) {
      const stepErrors = validateStep(s, form);
      if (Object.keys(stepErrors).length > 0) {
        setErrors(stepErrors);
        setStep(s);
        return;
      }
    }

    setSubmitting(true);
    setBannerError(undefined);
    const result = await api.post('/auth/register', toRequestBody(form));
    setSubmitting(false);

    if (result.ok) {
      // The session cookie is set: the owner is logged in (US-01, AC 3).
      // Settings is the company setup page until STA-9 gives it its own.
      await navigate({ to: '/dashboard/settings' });
      return;
    }

    const { field, message } = fromApiError(result.error);
    if (field) {
      // e.g. email already used: back to step 1, message under the email
      setErrors({ [field]: message });
      setStep(FIELD_STEP[field]);
    }
    // Always explain at the top that nothing was created
    setBannerError(field ? undefined : message);
  }

  // One <form> for every step: Enter submits it, so Enter means
  // "Continue" on steps 1-2 and "Create my account" on step 3
  function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (step === 3) {
      void submit();
      return;
    }
    const stepErrors = validateStep(step, form);
    setErrors(stepErrors);
    if (Object.keys(stepErrors).length === 0) {
      goTo((step + 1) as Step);
    }
  }

  const errorCount = Object.keys(errors).length;
  const { title, subtitle } = TITLES[step];

  return (
    <div className="flex min-h-svh bg-[#fafafa] dark:bg-background">
      <AuthAside />

      <main className="flex flex-1 flex-col gap-10 px-6 pt-8 pb-6 md:px-12 md:pt-10">
        <header className="flex items-center justify-between">
          <Link to="/" aria-label="Stackaly">
            {/* dark:invert: the logo is #111 ink, flipped to white in dark mode */}
            <img src={logo} alt="" className="h-7 w-auto dark:invert" />
          </Link>
          <Link to="/dashboard" className="text-[15px] hover:underline">
            {m.register_sign_in()}
          </Link>
        </header>

        <div className="flex flex-1 justify-center">
          <form
            noValidate
            onSubmit={onSubmit}
            className="flex w-full max-w-115 flex-col gap-7"
          >
            <Stepper current={step} />

            {(errorCount > 0 || bannerError) && (
              <div
                role="alert"
                className="rounded-xl bg-error-subtle px-3.5 py-3 text-sm text-error-text"
              >
                {bannerError ?? m.register_not_created()}
              </div>
            )}

            <div className="flex flex-col gap-1.5">
              {/* tabIndex -1: focusable by code (the effect above), not by Tab */}
              <h1
                ref={headingRef}
                tabIndex={-1}
                className="font-heading text-[32px] font-extrabold tracking-tight outline-none"
              >
                {title()}
              </h1>
              <p className="text-base text-muted-foreground">{subtitle()}</p>
            </div>

            {step === 1 && (
              <StepAccount form={form} errors={errors} set={set} />
            )}
            {step === 2 && (
              <StepCompany form={form} errors={errors} set={set} />
            )}
            {step === 3 && <StepReview form={form} goTo={goTo} />}

            {step === 1 ? (
              <Button
                type="submit"
                className="h-12 rounded-xl text-base font-semibold"
              >
                {m.register_continue()}
              </Button>
            ) : (
              <div className="grid grid-cols-[1fr_2fr] gap-3">
                <Button
                  type="button"
                  variant="outline"
                  className="h-12 rounded-xl text-base font-semibold"
                  onClick={() => goTo((step - 1) as Step)}
                  disabled={submitting}
                >
                  {m.register_back()}
                </Button>
                <Button
                  type="submit"
                  className="h-12 rounded-xl text-base font-semibold"
                  disabled={submitting}
                >
                  {step === 3
                    ? submitting
                      ? m.register_submitting()
                      : m.register_submit()
                    : m.register_continue()}
                </Button>
              </div>
            )}

            {step === 1 && (
              <p className="text-[15px] text-muted-foreground">
                {m.register_have_account()}{' '}
                <Link to="/dashboard" className="text-link hover:underline">
                  {m.register_sign_in()}
                </Link>
              </p>
            )}
          </form>
        </div>

        <p className="text-center text-[13px] text-muted-foreground">
          {m.register_terms()}
        </p>
      </main>
    </div>
  );
}
