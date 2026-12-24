import { type Browser, type BrowserContextOptions, chromium, type Page } from 'playwright';
import { preview } from 'vite';

export const DESKTOP = { width: 1440, height: 900 };
export const PHONE = { width: 390, height: 844 };
export const desktop: BrowserContextOptions = { viewport: DESKTOP, deviceScaleFactor: 2 };
export const phone: BrowserContextOptions = { viewport: PHONE, deviceScaleFactor: 2, hasTouch: true, isMobile: true };

export interface Site {
  browser: Browser;
  base: string;
  /** Opens a page that writes down everything that goes wrong. */
  open: (to: string, options: BrowserContextOptions, wrong: string[]) => Promise<Page>;
  close: () => Promise<void>;
}

/** Serves the built workbench and starts a browser nobody sees. */
export async function start(): Promise<Site> {
  const server = await preview({ logLevel: 'warn', preview: { port: 0, host: '127.0.0.1' } });
  const base = server.resolvedUrls?.local[0];
  if (!base) throw new Error('the workbench did not start');
  const browser = await chromium.launch();
  return {
    browser,
    base,
    async open(to, options, wrong) {
      const page = await (await browser.newContext(options)).newPage();
      const at = () => page.url().split('#')[1] ?? to;
      page.on('console', (m) => ['error', 'warning'].includes(m.type()) && wrong.push(`${at()}: console: ${m.text()}`));
      page.on('pageerror', (e) => wrong.push(`${at()}: ${e.message}`));
      page.on('request', (r) => {
        if (!r.url().startsWith(base) && !r.url().startsWith('data:')) wrong.push(`${at()}: asked for ${r.url()}`);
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
