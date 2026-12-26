import { type Browser, type BrowserContextOptions, chromium, type Page, webkit } from 'playwright';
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

/** Serves what was built in this folder, and starts a browser nobody sees.
 * `address` turns the name of a place into the end of an address, and `mode` is
 * the one it was built with. `BROWSER=webkit` takes the one of Safari. */
export async function start(address: (to: string) => string = (to) => `#${to}`, { mode }: { mode?: string } = {}): Promise<Site> {
  const server = await preview({ ...(mode && { mode }), logLevel: 'warn', preview: { port: 0, host: '127.0.0.1' } });
  const base = server.resolvedUrls?.local[0];
  if (!base) throw new Error('it did not start. Was it built?');
  const browser = await (process.env.BROWSER === 'webkit' ? webkit : chromium).launch();
  return {
    browser,
    base,
    async open(to, options, wrong) {
      const page = await (await browser.newContext(options)).newPage();
      const at = () => decodeURI(page.url().replace(base, '/'));
      // WebKit warns of every part of the app that was loaded ahead of its use, and
      // of our own looks into a letter that may run no scripts. It also calls it an
      // error if a page is left while a part of it is still on its way.
      const fine = (text: string) => ['was preloaded using link preload', "Blocked script execution in 'about:srcdoc'", 'Importing a module script failed', 'Unable to preload CSS', 'ResizeObserver loop completed'].some((one) => text.includes(one));
      const isWebkit = browser.browserType().name() === 'webkit';
      page.on('console', (m) => ['error', 'warning'].includes(m.type()) && !(isWebkit && fine(m.text())) && wrong.push(`${at()}: console: ${m.text()}`));
      page.on('pageerror', (e) => !(isWebkit && fine(e.message)) && wrong.push(`${at()}: ${e.message}`));
      page.on('request', (r) => {
        if (!r.url().startsWith(base) && !/^(data|blob):/.test(r.url())) wrong.push(`${at()}: asked for ${r.url()}`);
      });
      await page.goto(`${base}${address(to)}`);
      await page.locator('#root > *').first().waitFor();
      return page;
    },
    async close() {
      await browser.close();
      await server.close();
    },
  };
}
