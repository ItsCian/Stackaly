import { cn } from 'cn';
import { useState } from 'react';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  MIN_PASSWORD_CHARS,
  type PasswordScore,
  passwordScore,
} from '@/lib/validation/password';
import { m } from '@/paraglide/messages.js';

// One entry per score (index = score): how many of the 4 bars are lit,
// their colour, the label and its text colour. Score 0 (empty) shows nothing.
const LEVELS: Record<
  Exclude<PasswordScore, 0>,
  { bars: number; bar: string; text: string; label: () => string }
> = {
  1: {
    bars: 1,
    bar: 'bg-error',
    text: 'text-error-text',
    label: m.register_strength_too_short,
  },
  2: {
    bars: 1,
    bar: 'bg-error',
    text: 'text-error-text',
    label: m.register_strength_weak,
  },
  3: {
    bars: 2,
    bar: 'bg-warning',
    text: 'text-warning-text',
    label: m.register_strength_medium,
  },
  4: {
    bars: 3,
    bar: 'bg-primary',
    text: 'text-link',
    label: m.register_strength_good,
  },
  5: {
    bars: 4,
    bar: 'bg-success',
    text: 'text-success-text',
    label: m.register_strength_strong,
  },
};

type PasswordFieldProps = {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  error?: string;
  // The password field shows the strength meter; the confirmation doesn't
  showStrength?: boolean;
  // Message shown when there's no error (e.g. "Passwords match.")
  help?: string;
  helpTone?: 'muted' | 'success';
  // 'new-password' (sign-up): password managers offer to generate one.
  // 'current-password' (login): they fill in the saved one.
  autoComplete?: 'new-password' | 'current-password';
};

export function PasswordField({
  id,
  label,
  value,
  onChange,
  error,
  showStrength = false,
  help,
  helpTone = 'muted',
  autoComplete = 'new-password',
}: PasswordFieldProps) {
  const [visible, setVisible] = useState(false);
  const score = passwordScore(value);
  const level = score === 0 ? undefined : LEVELS[score];
  const messageId = `${id}-message`;
  const strengthId = `${id}-strength`;
  const message = error ?? help;

  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <div className="relative">
        <Input
          id={id}
          type={visible ? 'text' : 'password'}
          autoComplete={autoComplete}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder={
            showStrength
              ? m.register_password_placeholder({ min: MIN_PASSWORD_CHARS })
              : undefined
          }
          aria-invalid={error ? true : undefined}
          aria-describedby={
            [showStrength && strengthId, message && messageId]
              .filter(Boolean)
              .join(' ') || undefined
          }
          className="h-11 bg-background pr-24 pl-3.5 text-[15px] md:text-[15px]"
        />
        {/* type="button": otherwise it would submit the form */}
        <button
          type="button"
          onClick={() => setVisible((v) => !v)}
          aria-pressed={visible}
          aria-controls={id}
          className="absolute top-1.5 right-1.5 h-8 rounded-md bg-muted px-3 text-[13px] font-semibold text-link hover:bg-accent"
        >
          {visible ? m.register_password_hide() : m.register_password_show()}
        </button>
      </div>

      {showStrength && (
        <div id={strengthId} className="flex items-center gap-3">
          <div aria-hidden="true" className="grid flex-1 grid-cols-4 gap-1">
            {[1, 2, 3, 4].map((bar) => (
              <div
                key={bar}
                className={cn(
                  'h-1 rounded-full',
                  level && bar <= level.bars ? level.bar : 'bg-border',
                )}
              />
            ))}
          </div>
          {/* aria-live: screen readers announce the new level as you type */}
          <span
            aria-live="polite"
            className={cn(
              'min-w-20 text-right text-[13px] font-semibold',
              level?.text,
            )}
          >
            {level?.label()}
          </span>
        </div>
      )}

      {message && (
        <p
          id={messageId}
          className={cn(
            'text-[13px]',
            error
              ? 'text-error-text'
              : helpTone === 'success'
                ? 'text-success-text'
                : 'text-muted-foreground',
          )}
        >
          {message}
        </p>
      )}
    </div>
  );
}
