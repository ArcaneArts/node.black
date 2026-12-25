import { type Browser, type BrowserContext, type BrowserContextOptions, type BrowserType, chromium, type Page, webkit } from 'playwright';
import { preview } from 'vite';

export const BROWSERS: Record<string, BrowserType> = { chromium, webkit };
// Without motion: what is checked is what the editor does, and a moving, blurred
// menu takes seconds to draw on a machine without a graphics card.
export const DESKTOP: BrowserContextOptions = { reducedMotion: 'reduce', viewport: { width: 1200, height: 900 }, deviceScaleFactor: 1 };
export const PHONE: BrowserContextOptions = { reducedMotion: 'reduce', viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true };

const held = new WeakMap<Page, () => void>();
/** Lets the late files of a check arrive. */
export const arrive = (page: Page) => held.get(page)?.();

export interface Site {
  /** Opens a case of the workbench. Whatever goes wrong on it is written down.
   * A context in place of options opens one more page in it. */
  open: (browser: string, id: string, options: BrowserContextOptions | BrowserContext, wrong: string[], slow?: RegExp, before?: (page: Page) => Promise<void>) => Promise<Page>;
  close: () => Promise<void>;
}

/** Serves the built workbench to browsers nobody sees. Blur is only for who looks
 * at it: without a graphics card it takes seconds for every frame of a menu. */
export async function start(names: readonly string[], { blur = false } = {}): Promise<Site> {
  const server = await preview({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, root: new URL('../bench', import.meta.url).pathname, logLevel: 'warn', preview: { port: 0, host: '127.0.0.1' } });
  const base = server.resolvedUrls?.local[0];
  if (!base) throw new Error('the workbench did not start');
  const browsers = new Map<string, Browser>();
  await Promise.all(names.map(async (name) => {
    const type = BROWSERS[name];
    if (!type) throw new Error(`no browser called ${name}`);
    browsers.set(name, await type.launch());
  }));
  return {
    async open(name, id, options, wrong, slow, before) {
      const browser = browsers.get(name);
      if (!browser) throw new Error(`${name} was not started`);
      const context = 'newPage' in options ? options : await browser.newContext(options);
      const page = await context.newPage();
      page.on('console', (m) => ['error', 'warning'].includes(m.type()) && wrong.push(`console: ${m.text()}`));
      page.on('pageerror', (e) => wrong.push(e.message));
      page.on('request', (r) => {
        if (!r.url().startsWith(base) && !/^(?:data|blob):/.test(r.url())) wrong.push(`asked for ${r.url()}`);
      });
      // Long, for a machine that does many other things. Nothing waits this long.
      page.setDefaultTimeout(60_000);
      if (!blur) await page.addInitScript(() => {
        const plain = new CSSStyleSheet();
        plain.replaceSync('*, ::before, ::after { backdrop-filter: none !important; -webkit-backdrop-filter: none !important; }');
        document.adoptedStyleSheets = [plain];
      });
      await before?.(page);
      if (slow) {
        const come = new Promise<void>((done) => held.set(page, done));
        await page.route(slow, async (route) => {
          await come;
          await route.continue();
        });
      }
      await page.goto(`${base}#/${id}`);
      await page.locator(slow ? 'textarea' : '.cm-content').first().waitFor();
      return page;
    },
    async close() {
      await Promise.all([...browsers.values()].map((browser) => browser.close()));
      await server.close();
    },
  };
}

/** Runs jobs a few at a time. */
export async function few<T>(jobs: readonly T[], at: number, run: (job: T) => Promise<void>): Promise<void> {
  const queue = [...jobs];
  await Promise.all(Array.from({ length: at }, async () => {
    for (let job = queue.shift(); job !== undefined; job = queue.shift()) await run(job);
  }));
}
