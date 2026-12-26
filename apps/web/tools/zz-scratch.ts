import { desktop, start } from '@node-black/ui/testing';
const site = await start((to) => to.slice(1), { mode: 'made-up' });
const one = async () => {
  const page = await site.open('/at/projects?me=dana', desktop, []);
  await page.locator('[role=row]').first().waitFor();
  await page.waitForTimeout(700);
  await page.evaluate(() => {
    (window as any).wire.slow(15);
    const log: string[] = []; const t0 = performance.now();
    const a = Element.prototype.animate;
    Element.prototype.animate = function (f: any, h: any) { log.push(`${Math.round(performance.now() - t0)} d${Math.round(h.delay ?? -1)} ${this.closest('.nb-panel') ? 'PANEL ' : ''}${this.tagName}.${this.className} ${(this.textContent ?? '').slice(0, 18)}`); return a.call(this, f, h); };
    (window as any).log = log;
  });
  await page.locator('.nb-side a').filter({ hasText: 'Dana' }).first().click();
  await page.waitForTimeout(1200);
  console.log((await page.evaluate(() => (window as any).log)).join('\n'));
};
const two = async () => {
  const page = await site.open('/at/photos', desktop, []);
  await page.waitForTimeout(1200);
  await page.evaluate(() => { history.pushState({ step: 1 }, '', '/at/photos/archive?as=rows'); dispatchEvent(new PopStateEvent('popstate', { state: { step: 1 } })); });
  await page.locator('[role=rowgroup] [role=row]').nth(12).waitFor();
  await page.waitForTimeout(800);
  await page.mouse.move(600, 500);
  for (let i = 0; i < 10; i++) { await page.mouse.wheel(0, 900); await page.waitForTimeout(30); }
  await page.waitForTimeout(500);
  await page.locator('.nb-main .nb-scroll').evaluate((el) => { el.scrollTop = 0; });
  const b = page.getByRole('columnheader', { name: 'Changed' }).getByRole('button');
  for (let i = 0; i < 5; i++) { console.log('two', JSON.stringify(await b.boundingBox()), await page.locator('.nb-main .nb-scroll').evaluate((el) => el.scrollTop), await page.evaluate(() => document.getAnimations().map((x: any) => `${x.playState} ${x.animationName ?? x.transitionProperty ?? 'waapi'} ${(x.effect.target as Element)?.className}`).slice(0, 5))); await page.waitForTimeout(200); }
  const t = Date.now(); await b.click({ timeout: 5000 }).then(() => console.log('two clicked', Date.now() - t), (e) => console.log('two', String(e).split('\n').slice(0, 12).join('\n')));
};
await Promise.all([one(), two()]);
await site.close();
