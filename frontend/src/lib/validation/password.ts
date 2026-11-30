// Password rules shown in the sign-up form.

// Same limits as the back end (MIN/MAX_PASSWORD_CHARS in auth/service.rs)
export const MIN_PASSWORD_CHARS = 10;
// No `maxLength` on the <input> for this: the browser would silently CUT a
// pasted password. A password manager would then save the full one, and
// the user could never log in. An error message is shown instead.
export const MAX_PASSWORD_CHARS = 128;

// 0 = empty, 1 = too short, 2 = weak, 3 = medium, 4 = good, 5 = strong
export type PasswordScore = 0 | 1 | 2 | 3 | 4 | 5;

// Counts characters, not UTF-16 units: [...'é'] has 1 element, like Rust's
// chars().count(). (.length would count some emoji as 2.)
export function passwordLength(password: string): number {
  return [...password].length;
}

// A simple, predictable score: length first (it matters most), then a
// bonus for mixing kinds of characters.
//
// Limit: it can't spot common passwords ("Password123!" scores well).
// A dictionary-based library such as @zxcvbn-ts/core does; it can replace
// this function later without touching the form.
export function passwordScore(password: string): PasswordScore {
  const length = passwordLength(password);
  if (length === 0) return 0;
  if (length < MIN_PASSWORD_CHARS) return 1;

  let score = 2;
  if (length >= 14) score++;
  // Letters mixed with capitals or digits
  if (/[a-z]/.test(password) && /[A-Z0-9]/.test(password)) score++;
  // A symbol or a space (passphrases: "pizza du vendredi soir")
  if (/[^A-Za-z0-9]/.test(password)) score++;

  return Math.min(score, 5) as PasswordScore;
}
