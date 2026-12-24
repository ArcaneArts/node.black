import { type Browser, type BrowserContextOptions, chromium, type Page } from 'playwright';
import { preview } from 'vite';

export const DESKTOP = { width: 1440, height: 900 };
export const PHONE = { width: 390, height: 844 };

export interface Site {
  browser: Browser;
  /** Opens a page that writes down everything that goes wrong. */
  open: (to: string, options: BrowserContextOptions, wrong: string[]) => Promise<Page>;
  close: () => Promise<void>;
}

/** Serves the built drafts and starts a browser nobody sees. */
export async function start(): Promise<Site> {
  const server = await preview({ logLevel: 'warn', preview: { port: 0, host: '127.0.0.1' } });
  const base = server.resolvedUrls?.local[0];
  if (!base) throw new Error('the drafts did not start');
  const browser = await chromium.launch();
  return {
    browser,
    async open(to, options, wrong) {
      const context = await browser.newContext(options);
      const page = await context.newPage();
      page.on('console', (m) => ['error', 'warning'].includes(m.type()) && wrong.push(`${to}: console: ${m.text()}`));
      page.on('pageerror', (e) => wrong.push(`${to}: ${e.message}`));
      page.on('request', (r) => {
        if (!r.url().startsWith(base) && !r.url().startsWith('data:')) wrong.push(`${to}: asked for ${r.url()}`);
      });
      await page.goto(`${base}#${to}`);
      await page.locator('#root > *').first().waitFor();
      return page;
    },
    async close() {
      await browser.close();
      await server.close();
    },
  };
}

export const phone: BrowserContextOptions = { viewport: PHONE, deviceScaleFactor: 2, hasTouch: true, isMobile: true };
export const desktop: BrowserContextOptions = { viewport: DESKTOP, deviceScaleFactor: 2 };

/** Runs jobs a few at a time. */
export async function few<T>(jobs: T[], at: number, run: (job: T) => Promise<void>) {
  const queue = [...jobs];
  await Promise.all(Array.from({ length: at }, async () => {
    for (let job = queue.shift(); job !== undefined; job = queue.shift()) await run(job);
  }));
}
