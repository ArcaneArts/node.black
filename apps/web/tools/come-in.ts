// Somebody comes to a real server with an invitation: an authenticator app, and the
// codes they are told to keep.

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
