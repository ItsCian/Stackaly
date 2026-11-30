import { m } from '@/paraglide/messages.js';
import type { ApiErrorCode } from './client';

// One translated message per error code.
// Record<ApiErrorCode, …> makes this exhaustive: if a new code is added
// to api.ts, TypeScript reports an error here until it gets a message.
const messages: Record<ApiErrorCode, () => string> = {
  not_found: m.error_not_found,
  unauthorized: m.error_unauthorized,
  invalid_credentials: m.error_invalid_credentials,
  forbidden: m.error_forbidden,
  validation_error: m.error_validation,
  conflict: m.error_conflict,
  invalid_request: m.error_invalid_request,
  internal_error: m.error_internal,
  too_many_requests: m.error_too_many_requests,
  network_error: m.error_network,
  unknown_error: m.error_unknown,
};

// Turns an API error code into a message in the user's language.
// Called at render time, so it follows the active Paraglide locale.
export function errorMessage(code: ApiErrorCode): string {
  return messages[code]();
}
