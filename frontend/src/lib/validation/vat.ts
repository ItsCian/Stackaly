// Belgian VAT number check, the SAME rules as the back end
// (backend/api/src/platform/companies/vat.rs).
//
// Why check twice? The server is the one that decides: it always
// validates, whatever the browser says. This copy only exists so the form
// can show the error at step 2, instead of after the final submit at step 3.
// If the two ever disagree, the server wins and its error is shown.

// "be 0403.219.991" -> "BE0403219991"
export function normalizeVat(input: string): string {
  return input.replace(/[^a-z0-9]/gi, '').toUpperCase();
}

// "BE" + 10 digits, first digit 0 or 1, last 2 digits = 97 - (first 8 % 97)
export function isValidBelgianVat(input: string): boolean {
  const vat = normalizeVat(input);
  const match = /^BE([01]\d{9})$/.exec(vat);
  if (!match) return false;

  const digits = match[1];
  // Number() is safe here: at most 8 digits, far below 2^53
  const base = Number(digits.slice(0, 8));
  const check = Number(digits.slice(8));
  return 97 - (base % 97) === check;
}
