// Session calls shared by the route guard, the login page and logout.
//
// The session token lives in an HttpOnly cookie: JavaScript can't read it,
// on purpose (an XSS can't steal it). So the only way to know "am I logged
// in?" is to ask the server, with GET /auth/me.

import { api } from '@/lib/api/client';

// Body of GET /auth/me (backend: MeResponse). snake_case, as sent.
export type Session = {
  user_id: string;
  company_id: string | null;
  role: string | null;
};

// Why the login screen was opened. Shown as a message above the form.
// 'expired': the session died while the user was in the app
// 'required': they opened a protected page without being logged in
// 'logged_out': they just clicked "Log out"
export const LOGIN_REASONS = ['expired', 'required', 'logged_out'] as const;
export type LoginReason = (typeof LOGIN_REASONS)[number];

// ignoreUnauthorized: a 401 here just means "not logged in". The callers
// decide what to do with it, the global "session expired" handler mustn't
export function fetchSession() {
  return api.get<Session>('/auth/me', { ignoreUnauthorized: true });
}

// The server deletes the session and clears the cookie.
// A 401 means the session was already gone: that's a success too.
export async function logout(): Promise<boolean> {
  const result = await api.post('/auth/logout', undefined, {
    ignoreUnauthorized: true,
  });
  return result.ok || result.error.code === 'unauthorized';
}
