import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join } from 'node:path';
import { chromium, webkit } from 'playwright';
const dist = join(process.cwd(), 'apps/web/dist-made-up'); const out = '/private/tmp/nbk-pictures-accounts';
const types: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.json': 'application/json' };
const dir = process.argv[2] ?? dist;
const server = createServer(async (ask, answer) => {
  const path = new URL(ask.url ?? '/', 'http://x').pathname;
  const file = extname(path) ? path : '/index.html';
  try { const body = await readFile(join(dir, file)); answer.setHeader('content-type', types[extname(file)] ?? 'application/octet-stream'); answer.end(body); } catch { answer.statusCode = 404; answer.end(); }
});
await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
const port = (server.address() as { port: number }).port;
const browser = process.argv[3] === 'webkit' ? await webkit.launch() : await chromium.launch();
type Shot = [string, string, ((p: import('playwright').Page) => Promise<unknown>)?];
const press = (name: string) => (p: import('playwright').Page) => p.getByRole('button', { name, exact: true }).click();
const shots: Shot[] = [
  ['pick', '/?out'], ['number', '/?out&number'], ['beside', '/?out', press('Use a phone that is signed in')], ['kept', '/?out', press('Use a code I kept')], ['demo', '/?out&made-up'], ['new', '/?new'],
  ['organization', '/invite/welcome?new'], ['welcome', '/invite/welcome'], ['app', '/invite/welcome', press('Use an authenticator app instead')],
  ['codes', '/invite/welcome', press('Make a passkey')], ['old', '/invite/old'],
  ['let-in', '/let-in?code=K7QF-93MD'], ['let-in-far', '/let-in?code=far'], ['proof', '/let-in?code=proof'],
  ['account', '/at/users/sam', async (p) => { await p.getByText('Codes to keep').scrollIntoViewIfNeeded(); }],
  ['prove', '/at/users/sam', async (p) => { await p.getByRole('button', { name: 'Sign out everywhere else' }).click(); await p.getByRole('dialog').waitFor(); await p.waitForTimeout(400); }],
  ['prove-app', '/at/users/sam', async (p) => { await p.getByRole('button', { name: 'Sign out everywhere else' }).click(); await p.getByRole('button', { name: 'Use my authenticator app' }).click(); }],
];
const only = process.argv[4] ? new RegExp(process.argv[4]) : /./;
for (const [size, scheme] of [['desktop', 'light'], ['desktop', 'dark'], ['phone', 'light'], ['phone', 'dark']] as const) {
  const context = await browser.newContext(size === 'phone' ? { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: process.argv[3] !== 'webkit', colorScheme: scheme } : { viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  await Promise.all(shots.filter(([n]) => only.test(n)).map(async ([name, at, does]) => {
    const page = await context.newPage(); page.setDefaultTimeout(8000);
    try { await page.goto(`http://localhost:${port}${at}`); await page.waitForTimeout(700); await does?.(page); await page.waitForTimeout(500); } catch (e) { console.log(name, size, String(e).split('\n')[0]); }
    await page.screenshot({ path: join(out, `${name}-${size}-${scheme}.png`) }); await page.close();
  }));
  await context.close();
}
await browser.close(); server.close(); console.log('done');
