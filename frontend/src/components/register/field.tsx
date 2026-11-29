import { cn } from 'cn';
import type * as React from 'react';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

type FieldProps = React.ComponentProps<'input'> & {
  id: string;
  label: string;
  error?: string;
  // Shown under the input when there is no error
  help?: string;
};

// Label + input + message, wired for screen readers:
// - htmlFor/id: clicking the label focuses the input
// - aria-invalid: the shadcn Input turns red on its own
// - aria-describedby: the message is read out with the field
export function Field({
  id,
  label,
  error,
  help,
  className,
  ...input
}: FieldProps) {
  const messageId = `${id}-message`;
  const message = error ?? help;

  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <Input
        id={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={message ? messageId : undefined}
        className={cn(
          'h-11 bg-background px-3.5 text-[15px] md:text-[15px]',
          className,
        )}
        {...input}
      />
      {message && (
        <p
          id={messageId}
          className={cn(
            'text-[13px]',
            error ? 'text-error-text' : 'text-muted-foreground',
          )}
        >
          {message}
        </p>
      )}
    </div>
  );
}
