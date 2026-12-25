// Somebody comes to a real server with an invitation: an authenticator app, and the
// codes they are told to keep.

import type { ChildProcess } from 'node:child_process';
import { createInterface } from 'node:readline';
import type { Page } from 'playwright';
import { shows } from '../../../packages/client/test/authenticator.ts';

export { shows };

export async function comeIn(page: Page, name: string): Promise<{ secret: string; codes: string[] }> {
  await page.getByRole('heading', { name: `Welcome, ${name}` }).waitFor();
  const other = page.getByRole('button', { name: 'Use an authenticator app instead' });
  const digits = page.getByRole('textbox', { name: 'What the app shows now' });
  await other.or(digits).first().waitFor();
  if (await other.count()) await other.click();
  await digits.waitFor();
  const secret = (await page.locator('.nb-copy code').innerText()).replace(/\s/g, '');
  await digits.fill(shows(secret));
  await page.keyboard.press('Enter');
  await page.getByRole('heading', { name: 'Keep these codes' }).waitFor();
  const codes = await page.locator('.nb-codes code').allInnerTexts();
  await page.getByRole('button', { name: 'I have them' }).click();
  return { secret, codes };
}

/** Where the demo is, and the links it prints, by who they are for. */
export async function readDemo(nbk: ChildProcess): Promise<{ origin: string; links: ReadonlyMap<string, string> }> {
  if (!nbk.stdout) throw new Error('nobody listens to what it says');
  let origin = '';
  const links = new Map<string, string>();
  // It goes on running, so a line that never comes would be waited for without an end.
  const late = setTimeout(() => { nbk.kill(); }, 180_000);
  for await (const line of createInterface(nbk.stdout)) {
    origin ||= /is at (http:\S+)/.exec(line)?.[1] ?? '';
    const [, link, who] = /(http:\S+\/in\/([a-z]+)-\S+)/.exec(line) ?? [];
    if (link && who) links.set(who, link);
    else if (links.size > 0) break;
  }
  clearTimeout(late);
  if (!origin || links.size === 0) throw new Error('the demo did not start');
  return { origin, links };
}

/** Opens the app as one of the people of the demo. */
export async function comeInAs(page: Page, links: ReadonlyMap<string, string>, who: string): Promise<void> {
  const link = links.get(who);
  if (!link) throw new Error(`the demo has no link for ${who}`);
  await page.goto(link);
  await page.locator('.nb-shell').waitFor();
}
