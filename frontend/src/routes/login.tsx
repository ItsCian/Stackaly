import {
  createFileRoute,
  Link,
  redirect,
  useNavigate,
} from '@tanstack/react-router';
import { cn } from 'cn';
import { type FormEvent, useState } from 'react';
import logo from '@/assets/logo.svg';
import {
  EMPTY_LOGIN,
  type LoginErrors,
  type LoginField,
  type LoginForm,
  loginErrorMessage,
  validateLogin,
} from '@/components/login/form';
import { AuthAside } from '@/components/register/auth-aside';
import { Field } from '@/components/register/field';
import { PasswordField } from '@/components/register/password-field';
import { Button } from '@/components/ui/button';
import { api } from '@/lib/api/client';
import { safeRedirect } from '@/lib/auth/redirect';
import {
  fetchSession,
  LOGIN_REASONS,
  type LoginReason,
} from '@/lib/auth/session';
import { m } from '@/paraglide/messages.js';

type LoginSearch = {
  // The page to go back to after logging in (set by the route guard)
  redirect?: string;
  reason?: LoginReason;
};

export const Route = createFileRoute('/login')({
  // The URL is user input: keep only what we expect, drop the rest.
  // Both are optional, so <Link to="/login" /> needs no search params.
  validateSearch: (search: Record<string, unknown>): LoginSearch => ({
    redirect: typeof search.redirect === 'string' ? search.redirect : undefined,
    reason: LOGIN_REASONS.find((reason) => reason === search.reason),
  }),

  // Already logged in? Skip the form. Not checked when a reason is set:
  // the guard, the expiry handler and logout only send people here when
  // there is no session, so asking the server again would be wasted.
  beforeLoad: async ({ search }) => {
    if (search.reason) return;
    const session = await fetchSession();
    if (session.ok) {
      throw redirect({ href: safeRedirect(search.redirect) });
    }
  },

  component: LoginPage,
});

// The info message for each reason (blue, not red: nothing went wrong)
const REASON_MESSAGES: Record<LoginReason, () => string> = {
  expired: m.login_session_expired,
  required: m.login_required,
  logged_out: m.login_logged_out,
};

// US-02: log in with email + password.
// Same layout as the sign-up page (AuthAside on the left from lg up,
// the form alone on a phone), so the two feel like one flow.
function LoginPage() {
  const navigate = useNavigate();
  const search = Route.useSearch();
  const [form, setForm] = useState<LoginForm>(EMPTY_LOGIN);
  const [errors, setErrors] = useState<LoginErrors>({});
  // An error from the server: always in the banner (see form.ts)
  const [bannerError, setBannerError] = useState<string>();
  const [submitting, setSubmitting] = useState(false);

  // Same pattern as the sign-up page: updates one field and clears its
  // error, so the red message disappears as soon as the user types
  const set = (field: LoginField) => (value: string) => {
    setForm((current) => ({ ...current, [field]: value }));
    setErrors(({ [field]: _removed, ...rest }) => rest);
  };

  async function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();

    const formErrors = validateLogin(form);
    setErrors(formErrors);
    setBannerError(undefined);
    if (Object.keys(formErrors).length > 0) return;

    setSubmitting(true);
    const result = await api.post('/auth/login', {
      email: form.email,
      password: form.password,
    });
    setSubmitting(false);

    if (result.ok) {
      // The session cookie is set. Back to the page the user wanted,
      // or the dashboard. href (not to): the redirect may carry a query
      await navigate({ href: safeRedirect(search.redirect) });
      return;
    }

    setBannerError(loginErrorMessage(result.error));
    // Keep the email (often right), empty the password (often wrong) and
    // put the cursor back in it, ready for the next try
    if (result.error.code === 'invalid_credentials') {
      setForm((current) => ({ ...current, password: '' }));
      document.getElementById('password')?.focus();
    }
  }

  // The red banner wins over the blue one: once the user has tried,
  // "your session expired" is no longer the useful message
  const info =
    bannerError === undefined && search.reason
      ? REASON_MESSAGES[search.reason]()
      : undefined;

  return (
    <div className="flex min-h-svh bg-[#fafafa] dark:bg-background">
      <AuthAside />

      <main className="flex flex-1 flex-col gap-10 px-6 pt-8 pb-6 md:px-12 md:pt-10">
        <header className="flex items-center justify-between">
          <Link to="/" aria-label="Stackaly">
            {/* dark:invert: the logo is #111 ink, flipped to white in dark mode */}
            <img src={logo} alt="" className="h-7 w-auto dark:invert" />
          </Link>
          <Link to="/register" className="text-[15px] hover:underline">
            {m.login_create_account()}
          </Link>
        </header>

        {/* items-center: on a tall screen the short form sits in the middle */}
        <div className="flex flex-1 items-start justify-center md:items-center">
          <form
            noValidate
            onSubmit={onSubmit}
            className="flex w-full max-w-115 flex-col gap-7"
          >
            {(bannerError || info) && (
              <div
                // alert = read out right away; status = read when idle
                role={bannerError ? 'alert' : 'status'}
                className={cn(
                  'rounded-xl px-3.5 py-3 text-sm',
                  bannerError
                    ? 'bg-error-subtle text-error-text'
                    : 'border bg-background text-foreground',
                )}
              >
                {bannerError ?? info}
              </div>
            )}

            <div className="flex flex-col gap-1.5">
              <h1 className="font-heading text-[32px] font-extrabold tracking-tight">
                {m.login_title()}
              </h1>
              <p className="text-base text-muted-foreground">
                {m.login_subtitle()}
              </p>
            </div>

            <div className="flex flex-col gap-4.5">
              <Field
                id="email"
                type="email"
                label={m.login_email()}
                // username: tells password managers which field is the login
                autoComplete="username"
                // Opens the @ keyboard on phones; no autocapitalised "Cian@…"
                inputMode="email"
                autoCapitalize="none"
                spellCheck={false}
                placeholder={m.login_email_placeholder()}
                value={form.email}
                onChange={(e) => set('email')(e.target.value)}
                error={errors.email}
              />
              <PasswordField
                id="password"
                label={m.login_password()}
                autoComplete="current-password"
                value={form.password}
                onChange={set('password')}
                error={errors.password}
              />
            </div>

            <Button
              type="submit"
              className="h-12 rounded-xl text-base font-semibold"
              disabled={submitting}
            >
              {submitting ? m.login_submitting() : m.login_submit()}
            </Button>

            <p className="text-[15px] text-muted-foreground">
              {m.login_no_account()}{' '}
              <Link to="/register" className="text-link hover:underline">
                {m.login_create_account()}
              </Link>
            </p>
          </form>
        </div>
      </main>
    </div>
  );
}
