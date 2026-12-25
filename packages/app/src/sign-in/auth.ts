import type { signIn } from '@node-black/client';

/** Everything about getting in. `signIn()` of the client is the real one. */
export type Auth = ReturnType<typeof signIn>;

/** Why something with a passkey did not work, in words for people, or null if
 * they only changed their mind. The browser gives the same error for
 * "cancelled" and "took too long". */
export function whyNot(e: unknown): string | null {
  if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError')) return null;
  if (e instanceof DOMException && e.name === 'InvalidStateError') return 'This device has a passkey for you already';
  return e instanceof Error ? e.message : String(e);
}
