// When a part of the app does not come: the server was updated while a page was open,
// or it cannot be reached.

import { type Check, desktop, must, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const place = (page: Page, name: string) => page.locator('nav.nb-side').getByRole('link', { name, exact: true });
/** From now on the parts of the app are gone, until `back`. */
async function gone(page: Page): Promise<{ back: () => void; asked: () => number }> {
  let [is, asked] = [true, 0];
  await page.route('**/assets/**', (route) => {
    if (!is) return route.continue();
    asked += 1;
    return route.fulfill({ status: 404, body: '' });
  });
  return { back: () => { is = false; }, asked: () => asked };
}

const breaks = /Failed to load resource|dynamically imported module|Importing a module script|Unable to preload CSS|net::ERR_FAILED|due to access control checks|Load cannot follow/;

export const BROKEN: Check[] = [
  {
    name: 'broken: an open page gets the new version by itself after the server was updated', at: '/at/projects?cold', on: desktop, breaks,
    async run(page) {
      const parts = await gone(page);
      let loaded = 0;
      page.on('request', (one) => {
        if (!one.isNavigationRequest()) return;
        loaded += 1;
        parts.back();
      });
      await place(page, 'Tables').click();
      await page.getByRole('heading', { name: 'Tables', level: 1 }).waitFor();
      same([loaded, new URL(page.url()).pathname], [1, '/apps/tables'], 'loaded once, and still there');
      must(parts.asked() > 0, 'nothing was gone');
    },
  },
  {
    name: 'broken: what stays gone says so, and the rest goes on', at: '/at/projects?cold', on: desktop, breaks,
    async run(page) {
      // It was loaded again a moment ago, and that did not help.
      await page.evaluate(() => sessionStorage.setItem('nb-loaded-again', String(Date.now())));
      const parts = await gone(page);
      await place(page, 'Tables').click();
      await page.getByText('There is a newer version').waitFor();
      await place(page, 'Trash').click();
      await page.getByRole('heading', { name: 'Trash', level: 1 }).waitFor();
      same(await page.getByText('There is a newer version').count(), 0, 'somewhere else');
      parts.back();
      await place(page, 'Tables').click();
      await page.getByRole('button', { name: 'Load the page again' }).click();
      await page.getByRole('heading', { name: 'Tables', level: 1 }).waitFor();
    },
  },
  {
    name: 'broken: without a server it says that', at: '/at/projects?cold', on: desktop, breaks,
    async run(page) {
      await page.route('**/*', (route) => route.abort());
      await place(page, 'Tables').click();
      await page.getByText('This page is not here yet').waitFor();
      same(await place(page, 'Trash').count(), 1, 'the places beside it');
    },
  },
];
