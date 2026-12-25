// From an app for one job into another one: what a search everywhere finds opens in
// the app for it, if that is on this phone.

import { go } from './route.ts';

/** Opens an address in another app of ours: the one that is only `app`, or else the
 * one with everything. Says whether one of them was there. */
export type Leads = (app: string | undefined, address: string) => Promise<boolean>;

/** The address of something for another app. It is only ever in a link of ours, and
 * `href` takes it apart again, so nobody copies one. */
export const toOther = (app: string | undefined, address: string): string => `/in/${app ?? ''}${address}`;
export function readOther(to: string): { app: string | undefined; address: string } | null {
  const [, app, address] = /^\/in\/([\w-]*)(\/.*)$/.exec(to) ?? [];
  return address === undefined ? null : { app: app || undefined, address };
}

/** Goes to an address, in whichever app it is for. Where no other app is, it opens
 * here. */
export function goWith(leads: Leads | undefined): (to: string) => void {
  return (to) => {
    const other = readOther(to);
    if (!other) return go(to);
    if (!leads) return go(other.address);
    // What went wrong on the way is in the log of the app, and the page opens here.
    void leads(other.app, other.address).then((went) => { if (!went) go(other.address); }, (e: unknown) => { go(other.address); throw e; });
  };
}
