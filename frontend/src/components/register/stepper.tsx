import { cn } from 'cn';
import { m } from '@/paraglide/messages.js';
import type { Step } from './form';

const STEPS = [
  { step: 1, label: m.register_step_account },
  { step: 2, label: m.register_step_company },
  { step: 3, label: m.register_step_review },
] as const;

// "Étape 1 sur 3" + one bar per step: filled up to the current one
export function Stepper({ current }: { current: Step }) {
  return (
    <nav aria-label={m.register_steps_label()} className="flex flex-col gap-3">
      <span className="text-[13px] font-semibold text-muted-foreground">
        {m.register_step_of({ current, total: STEPS.length })}
      </span>
      <ol className="grid grid-cols-3 gap-2">
        {STEPS.map(({ step, label }) => (
          <li
            key={step}
            // Tells screen readers which item is the current step
            aria-current={step === current ? 'step' : undefined}
            className="flex flex-col gap-2"
          >
            <div
              className={cn(
                'h-1 rounded-full',
                step <= current ? 'bg-primary' : 'bg-border',
              )}
            />
            <span
              className={cn(
                'text-[13px] font-semibold',
                step === current && 'text-foreground',
                step < current && 'text-link',
                step > current && 'text-muted-foreground',
              )}
            >
              {label()}
            </span>
          </li>
        ))}
      </ol>
    </nav>
  );
}
