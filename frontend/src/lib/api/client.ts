// Thin wrapper around fetch for the Stackaly API.
//
// Every call returns an ApiResult: either { ok: true, data } or
// { ok: false, error }. It never throws, so callers can't forget a
// try/catch: TypeScript forces them to check `ok` before using `data`.

// ── Error codes ─────────────────────────────────────────────────────

// Codes sent by the Rust back end (backend/api/src/errors.rs).
// Keep this list in sync when a variant is added to AppError.
const SERVER_ERROR_CODES = [
  'not_found',
  'unauthorized',
  'invalid_credentials',
  'forbidden',
  'validation_error',
  'conflict',
  'invalid_request',
  'internal_error',
  'too_many_requests',
] as const;

// Codes the front end produces itself, when there's no usable response
export type ClientErrorCode =
  | 'network_error' // the request never got an answer (offline, API down)
  | 'unknown_error'; // an answer we can't read (not JSON, unexpected code)

export type ServerErrorCode = (typeof SERVER_ERROR_CODES)[number];
export type ApiErrorCode = ServerErrorCode | ClientErrorCode;

export type ApiError = {
  code: ApiErrorCode;
  // HTTP status, or 0 when there was no response at all
  status: number;
  // The back end's English message: for logs and debugging only.
  // The UI shows a translated message built from `code` (see errors.ts).
  message?: string;
  // The input field at fault, when the back end says which one
  // (e.g. "email", "vat_number"), so a form can show the error under it.
  field?: string;
  // Seconds to wait before retrying, from the Retry-After header
  // (sent with 429 too_many_requests), when the server gives one
  retryAfter?: number;
};

export type ApiResult<T> =
  | { ok: true; data: T }
  | { ok: false; error: ApiError };

// ── Helpers ─────────────────────────────────────────────────────────

// Type guard: after `isServerErrorCode(x)` is true, TypeScript knows
// x is a ServerErrorCode, not just any value
function isServerErrorCode(value: unknown): value is ServerErrorCode {
  return (
    typeof value === 'string' &&
    (SERVER_ERROR_CODES as readonly string[]).includes(value)
  );
}

// Retry-After can be a number of seconds ("120") or an HTTP date. Our
// back end always sends seconds; anything else is ignored.
function readRetryAfter(response: Response): number | undefined {
  const value = response.headers.get('Retry-After');
  if (value === null || !/^\d+$/.test(value)) return undefined;
  return Number(value);
}

// Reads an error response body. The back end always sends
// { code, message }, but a proxy or crash page might send HTML instead,
// so nothing here is trusted blindly.
async function readError(response: Response): Promise<ApiError> {
  const retryAfter = readRetryAfter(response);
  try {
    const body: unknown = await response.json();
    if (typeof body === 'object' && body !== null && 'code' in body) {
      const { code, message, field } = body as {
        code: unknown;
        message?: unknown;
        field?: unknown;
      };
      if (isServerErrorCode(code)) {
        return {
          code,
          status: response.status,
          message: typeof message === 'string' ? message : undefined,
          // Spread only when present: no `field: undefined` key, so
          // existing toEqual() checks in the tests stay exact
          ...(typeof field === 'string' ? { field } : {}),
          ...(retryAfter !== undefined ? { retryAfter } : {}),
        };
      }
    }
  } catch {
    // Body wasn't JSON: fall through to unknown_error
  }
  return { code: 'unknown_error', status: response.status };
}

// ── Session expiry ──────────────────────────────────────────────────
//
// When the session dies while the user is in the app (30 min idle, logged
// out in another tab…), the next API call gets 401 `unauthorized`.
// Rather than every page checking for that, the client calls ONE handler,
// registered in main.tsx, which sends the user to the login screen.
//
// Why a setter instead of importing the router here: the router imports
// the pages, the pages import this client, so importing the router here
// would create a circular import. main.tsx knows both, so it wires them.

let unauthorizedHandler: (() => void) | undefined;

export function setUnauthorizedHandler(handler: (() => void) | undefined) {
  unauthorizedHandler = handler;
}

export type RequestOptions = {
  // true: a 401 is returned to the caller like any other error, without
  // calling the handler. For callers that handle "not logged in"
  // themselves: the route guard (it redirects on its own) and logout
  // (an expired session is already logged out).
  ignoreUnauthorized?: boolean;
};

// ── Core request ────────────────────────────────────────────────────

type Method = 'GET' | 'POST' | 'PATCH' | 'DELETE';

async function request<T>(
  method: Method,
  path: string,
  body?: unknown,
  options: RequestOptions = {},
): Promise<ApiResult<T>> {
  let response: Response;

  try {
    // Relative URL: the API is on the same origin (Vite proxy in dev,
    // Axum serving both in production), so no host or port here
    response = await fetch(`/api${path}`, {
      method,
      headers:
        body === undefined ? undefined : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      // Send the session cookie. 'same-origin' is fetch's default,
      // written out so the intent is visible
      credentials: 'same-origin',
    });
  } catch {
    // fetch only throws when there's no HTTP response at all
    return { ok: false, error: { code: 'network_error', status: 0 } };
  }

  if (!response.ok) {
    const error = await readError(response);
    // Only `unauthorized` (no valid session). Not `invalid_credentials`:
    // that's a wrong password on the login form, which shows its own error
    if (error.code === 'unauthorized' && !options.ignoreUnauthorized) {
      unauthorizedHandler?.();
    }
    return { ok: false, error };
  }

  // No body to parse: 204 No Content (e.g. DELETE), but also any 2xx sent
  // without a body, like 201 Created from POST /auth/register.
  // Reading the text first: response.json() on an empty body would throw.
  let text: string;
  try {
    text = await response.text();
  } catch {
    return {
      ok: false,
      error: { code: 'network_error', status: response.status },
    };
  }
  if (response.status === 204 || text === '') {
    return { ok: true, data: undefined as T };
  }

  try {
    return { ok: true, data: JSON.parse(text) as T };
  } catch {
    // A 2xx response that isn't valid JSON: a back-end bug
    return {
      ok: false,
      error: { code: 'unknown_error', status: response.status },
    };
  }
}

// ── Public API ──────────────────────────────────────────────────────
//
// Usage:
//   const result = await api.get<Company[]>('/companies');
//   if (!result.ok) {
//     toast.error(errorMessage(result.error.code));
//     return;
//   }
//   result.data // typed as Company[]

export const api = {
  get: <T>(path: string, options?: RequestOptions) =>
    request<T>('GET', path, undefined, options),
  post: <T>(path: string, body: unknown, options?: RequestOptions) =>
    request<T>('POST', path, body, options),
  patch: <T>(path: string, body: unknown, options?: RequestOptions) =>
    request<T>('PATCH', path, body, options),
  delete: <T = void>(path: string, options?: RequestOptions) =>
    request<T>('DELETE', path, undefined, options),
};
