// Where to send the user after logging in.
//
// The route guard puts the page the user wanted in ?redirect=… so they
// land back on it after logging in. That value comes from the URL, so
// anyone can craft a link like /login?redirect=https://evil.example and
// send it to a victim: after logging in, they'd be sent to the fake site
// (an "open redirect"). So only paths on our own site are accepted.

// Where to go when there's no (valid) redirect
export const DEFAULT_AFTER_LOGIN = '/dashboard';

export function safeRedirect(value: unknown): string {
  if (typeof value !== 'string') return DEFAULT_AFTER_LOGIN;

  // Must be a path on this site: starts with ONE slash.
  // "//evil.example" is a protocol-relative URL (another site!), and
  // "/\evil.example" is read the same way by some browsers.
  if (
    !value.startsWith('/') ||
    value.startsWith('//') ||
    value.includes('\\')
  ) {
    return DEFAULT_AFTER_LOGIN;
  }

  // Sending a freshly logged-in user back to /login would loop
  if (value === '/login' || value.startsWith('/login?')) {
    return DEFAULT_AFTER_LOGIN;
  }

  return value;
}
