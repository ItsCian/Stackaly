import { afterEach, describe, expect, mock, test } from 'bun:test';
import { api, setUnauthorizedHandler } from './client';

// Replace the real fetch with a fake for each test, so the tests don't
// need the Rust server running
const originalFetch = globalThis.fetch;

function mockFetch(implementation: () => Promise<Response>) {
  const fake = mock(implementation);
  globalThis.fetch = fake as unknown as typeof fetch;
  return fake;
}

// Builds a JSON response, the way Axum would send it
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

afterEach(() => {
  globalThis.fetch = originalFetch;
  setUnauthorizedHandler(undefined);
});

describe('api', () => {
  test('returns the data on success', async () => {
    mockFetch(async () => json({ status: 'ok' }));

    const result = await api.get<{ status: string }>('/health');

    expect(result).toEqual({ ok: true, data: { status: 'ok' } });
  });

  test('prefixes the path with /api and sends JSON', async () => {
    const fake = mockFetch(async () => json({ id: '1' }, 201));

    await api.post('/companies', { city: 'Namur' });

    const [url, init] = fake.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe('/api/companies');
    expect(init.method).toBe('POST');
    expect(init.body).toBe('{"city":"Namur"}');
  });

  test('handles 204 No Content', async () => {
    mockFetch(async () => new Response(null, { status: 204 }));

    const result = await api.delete('/companies/1');

    expect(result.ok).toBe(true);
  });

  test('handles a 201 Created with an empty body', async () => {
    // POST /auth/register answers 201 + Set-Cookie, with no body
    mockFetch(async () => new Response(null, { status: 201 }));

    const result = await api.post('/auth/register', {});

    expect(result).toEqual({ ok: true, data: undefined });
  });

  test('returns the error code sent by the back end', async () => {
    mockFetch(async () =>
      json({ code: 'conflict', message: 'VAT already used' }, 409),
    );

    const result = await api.post('/companies', {});

    expect(result).toEqual({
      ok: false,
      error: { code: 'conflict', status: 409, message: 'VAT already used' },
    });
  });

  test('reads Retry-After on a 429, in seconds', async () => {
    mockFetch(
      async () =>
        new Response(
          JSON.stringify({ code: 'too_many_requests', message: 'Too many' }),
          {
            status: 429,
            headers: {
              'Content-Type': 'application/json',
              'Retry-After': '120',
            },
          },
        ),
    );

    const result = await api.post('/auth/login', {});

    expect(result).toEqual({
      ok: false,
      error: {
        code: 'too_many_requests',
        status: 429,
        message: 'Too many',
        retryAfter: 120,
      },
    });
  });

  test('ignores a Retry-After that is not a number of seconds', async () => {
    mockFetch(
      async () =>
        new Response(JSON.stringify({ code: 'too_many_requests' }), {
          status: 429,
          // The HTTP-date form: valid HTTP, but our back end never sends it
          headers: { 'Retry-After': 'Wed, 21 Oct 2026 07:28:00 GMT' },
        }),
    );

    const result = await api.post('/auth/login', {});

    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error.retryAfter).toBeUndefined();
  });

  test('returns the field at fault when the back end sends one', async () => {
    mockFetch(async () =>
      json(
        {
          code: 'conflict',
          message: 'This email address is already in use',
          field: 'email',
        },
        409,
      ),
    );

    const result = await api.post('/auth/register', {});

    expect(result).toEqual({
      ok: false,
      error: {
        code: 'conflict',
        status: 409,
        message: 'This email address is already in use',
        field: 'email',
      },
    });
  });

  test('returns network_error when fetch throws', async () => {
    mockFetch(async () => {
      throw new TypeError('Failed to fetch');
    });

    const result = await api.get('/health');

    expect(result).toEqual({
      ok: false,
      error: { code: 'network_error', status: 0 },
    });
  });

  test('returns unknown_error for a non-JSON error body', async () => {
    mockFetch(
      async () => new Response('<h1>Bad Gateway</h1>', { status: 502 }),
    );

    const result = await api.get('/health');

    expect(result).toEqual({
      ok: false,
      error: { code: 'unknown_error', status: 502 },
    });
  });

  test('returns unknown_error for a code the front end does not know', async () => {
    mockFetch(async () => json({ code: 'teapot' }, 418));

    const result = await api.get('/health');

    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error.code).toBe('unknown_error');
  });
});

describe('session expiry', () => {
  const unauthorized = () =>
    json({ code: 'unauthorized', message: 'Authentication required' }, 401);

  test('calls the handler when the session is gone', async () => {
    const handler = mock(() => {});
    setUnauthorizedHandler(handler);
    mockFetch(async () => unauthorized());

    const result = await api.get('/companies');

    expect(handler).toHaveBeenCalledTimes(1);
    // The caller still gets the error, so it can stop what it was doing
    expect(result.ok).toBe(false);
  });

  test('does not call it for a wrong password', async () => {
    const handler = mock(() => {});
    setUnauthorizedHandler(handler);
    mockFetch(async () =>
      json({ code: 'invalid_credentials', message: 'Invalid' }, 401),
    );

    await api.post('/auth/login', { email: 'a@b.be', password: 'x' });

    expect(handler).not.toHaveBeenCalled();
  });

  test('does not call it when the caller opts out', async () => {
    const handler = mock(() => {});
    setUnauthorizedHandler(handler);
    mockFetch(async () => unauthorized());

    await api.get('/auth/me', { ignoreUnauthorized: true });

    expect(handler).not.toHaveBeenCalled();
  });
});
