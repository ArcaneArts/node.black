// Colors: what somebody chose, what an Admin chose for everybody, and that no page
// appears in other colors first.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (user: string, op: string, input: unknown) => Promise<never> };
const run = <T>(page: Page, op: string, input: unknown = {}) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(String(what), sent), [op, input] as const) as Promise<T>;
const other = (page: Page, user: string, op: string, input: unknown) => page.evaluate(([who, what, sent]) => (window as unknown as { wire: Wire }).wire.other(String(who), String(what), sent), [user, op, input] as const);
const ground = (page: Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const until = async (page: Page, wanted: (now: string) => boolean, why: string) => {
  for (let i = 0; i < 40; i++) {
    if (wanted(await ground(page))) return;
    await page.waitForTimeout(50);
  }
  must(false, `${why}: ${await ground(page)}`);
};
const PLAIN = 'rgb(251, 251, 250)';
const [BLUE, RED] = [{ hue: 250, saturation: 100 }, { hue: 25, saturation: 100 }];
const kept = (page: Page) => page.evaluate(() => (JSON.parse(localStorage.getItem('colors') ?? 'null') as { who: string } | null)?.who ?? null);

/** Keeps every color that the pages after this have, from the first frame on. */
const watch = (page: Page) => page.addInitScript(() => {
  const seen = new Set<string>();
  const look = () => {
    const [behind, body] = [document.documentElement, document.body].map((one) => one && getComputedStyle(one).backgroundColor);
    if (behind) seen.add(!body || body === 'rgba(0, 0, 0, 0)' ? behind : body);
    requestAnimationFrame(look);
  };
  look();
  Object.assign(window, { seen });
});
const seen = (page: Page) => page.evaluate(() => [...(window as unknown as { seen: Set<string> }).seen]);

export const COLORS: Check[] = [
  {
    name: 'colors: high contrast is one switch, and one line in the command bar', at: '/at/avatars/dana?me=dana', on: desktop,
    async run(page) {
      same(await ground(page), PLAIN, 'at first');
      await page.getByRole('switch', { name: 'High contrast' }).click();
      await until(page, (now) => now === 'rgb(255, 255, 255)', 'not pure white');
      await page.emulateMedia({ colorScheme: 'dark' });
      await until(page, (now) => now === 'rgb(0, 0, 0)', 'not pure black');
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await page.keyboard.type('high contrast');
      await page.getByRole('option', { name: 'Turn high contrast off' }).waitFor();
      await page.keyboard.press('Enter');
      await until(page, (now) => now === 'rgb(14, 14, 15)', 'still on');
      await page.getByRole('button', { name: 'Undo' }).click();
      await until(page, (now) => now === 'rgb(0, 0, 0)', 'undo did nothing');
    },
  },
  {
    name: 'colors: light and dark can be chosen, whatever the device does', at: '/at/avatars/dana?me=dana', on: { ...phone, colorScheme: 'light' },
    async run(page) {
      await page.getByRole('button', { name: 'Avatar', exact: true }).tap();
      await page.getByRole('radio', { name: 'Dark' }).tap();
      await until(page, (now) => now === 'rgb(14, 14, 15)', 'still light');
      same(await page.evaluate(() => [...document.querySelectorAll<HTMLMetaElement>('meta[name=theme-color]')].map((one) => one.content)), ['#0e0e0f', '#0e0e0f'], 'the bar of the browser');
      await page.getByRole('radio', { name: 'System' }).tap();
      await until(page, (now) => now === PLAIN, 'still dark');
    },
  },
  {
    name: 'colors: a hue shows while it is moved, and is kept when somebody rests', at: '/at/avatars/dana?me=dana', on: desktop,
    async run(page) {
      const hue = page.getByRole('slider', { name: 'Background, hue' });
      await hue.focus();
      await page.keyboard.press('ArrowRight');
      await until(page, (now) => now !== PLAIN, 'nothing to see');
      const values = async () => (await run<{ values: Record<string, unknown> }>(page, 'get_choices')).values;
      for (let i = 0; i < 40 && Object.keys(await values()).length === 0; i++) await page.waitForTimeout(50);
      same(await values(), { 'colors/surface': { hue: 251, saturation: 60 } }, 'what is kept');
      await page.getByRole('group', { name: 'Background' }).getByRole('button', { name: 'No color' }).click();
      await until(page, (now) => now === PLAIN, 'the color stayed');
      same(await values(), {}, 'what is left');
      // Dragged with the mouse, and let go somewhere else.
      const box = await hue.boundingBox();
      must(box !== null, 'no line for the hue');
      await page.mouse.move(box.x + box.width * 0.7, box.y + box.height / 2);
      await page.mouse.down();
      await page.mouse.move(box.x + box.width * 0.1, box.y - 60, { steps: 5 });
      await page.mouse.up();
      for (let i = 0; i < 40 && Object.keys(await values()).length === 0; i++) await page.waitForTimeout(50);
      const { hue: at } = (await values())['colors/surface'] as { hue: number };
      must(at > 20 && at < 60, `the hue is ${at}`);
    },
  },
  {
    name: 'colors: an Admin chooses for everybody, and whoever chose their own keeps it', at: '/at/projects', on: desktop,
    async run(page) {
      await other(page, 'dana', 'set_defaults', { values: { 'colors/surface': BLUE } });
      await until(page, (now) => now !== PLAIN, 'the default did not arrive');
      const blue = await ground(page);
      await run(page, 'set_choices', { values: { 'colors/surface': RED } });
      await until(page, (now) => now !== blue, 'their own did not win');
      const red = await ground(page);
      await other(page, 'dana', 'set_defaults', { values: { 'colors/surface': { hue: 145, saturation: 100 } } });
      await page.waitForTimeout(300);
      same(await ground(page), red, 'after another default');
      // Back to the default, which is the new one by now.
      await page.goto(new URL('/at/projects', page.url()).href);
      await page.locator('[role=row]').first().waitFor();
      await other(page, 'dana', 'set_defaults', { values: { 'colors/surface': BLUE } });
      await run(page, 'set_choices', { values: { 'colors/surface': RED } });
      await until(page, (now) => now === red, 'their own');
      await run(page, 'set_choices', { values: { 'colors/surface': null } });
      await until(page, (now) => now === blue, 'back to the default');
    },
  },
  {
    name: 'colors: the default is set in the settings, and undone there', at: '/settings?me=dana', on: desktop,
    async run(page) {
      const group = page.getByRole('group', { name: 'Accent' });
      await group.getByRole('slider', { name: 'Accent, saturation' }).focus();
      await page.keyboard.press('End');
      await page.getByText('Tidewater has a new color').waitFor();
      const loud = () => page.locator('.nb-count[data-loud]').first().evaluate((el) => getComputedStyle(el).backgroundColor);
      must((await loud()) !== 'rgb(25, 25, 26)', 'the accent did not change');
      same(await page.getByRole('switch', { name: 'High contrast' }).count(), 0, 'switches for contrast');
      await page.getByRole('button', { name: 'Undo' }).click();
      await group.getByRole('button', { name: 'No color' }).waitFor({ state: 'detached' });
      same(await loud(), 'rgb(25, 25, 26)', 'after Undo');
    },
  },
  ...(['light', 'dark'] as const).map((colorScheme): Check => ({
    name: `colors: a page that opens is never in other colors first, ${colorScheme}`, at: '/at/projects', on: { ...desktop, colorScheme },
    async run(page) {
      await run(page, 'set_choices', { values: { 'colors/surface': RED } });
      await until(page, (now) => now !== PLAIN && now !== 'rgb(14, 14, 15)', 'no color');
      const red = await ground(page);
      same(await kept(page), 'sam', 'whose colors are kept');
      // Every frame from the first one on, until the app is there. The server of
      // this check forgets what was chosen, so what comes after that is plain.
      await page.addInitScript(() => {
        const seen: string[] = [];
        const look = () => {
          // What is behind the page counts, until the page has a color.
          const behind = document.documentElement && getComputedStyle(document.documentElement).backgroundColor;
          const page = document.body && getComputedStyle(document.body).backgroundColor;
          if (behind) seen.push(`${!page || page === 'rgba(0, 0, 0, 0)' ? behind : page} ${document.querySelector('.nb-side') ? 'app' : 'before'}`);
          requestAnimationFrame(look);
        };
        look();
        Object.assign(window, { seen });
      });
      await page.reload();
      await page.locator('.nb-side').waitFor();
      const seen = await page.evaluate(() => (window as unknown as { seen: string[] }).seen);
      const before = [...new Set(seen.filter((one) => one.endsWith('before')))];
      same(before, [`${red} before`], 'before the app was there');
      return `${seen.length} frames`;
    },
  })),
  {
    name: 'colors: nobody sees the colors of whoever was here before', at: '/at/avatars/sam?number', on: desktop,
    async run(page) {
      await run(page, 'set_choices', { values: { 'colors/surface': RED, 'colors/contrast': true, 'colors/brightness': 'dark' } });
      await until(page, (now) => now === 'rgb(0, 0, 0)', 'not dark');
      await page.getByRole('button', { name: 'Sign out' }).last().click();
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      same(await ground(page), PLAIN, 'signed out');
      same(await kept(page), null, 'what this device keeps');
      await page.evaluate(() => {
        const seen = new Set<string>();
        const look = () => { seen.add(getComputedStyle(document.body).backgroundColor); requestAnimationFrame(look); };
        look();
        Object.assign(window, { seen });
      });
      await page.getByRole('textbox', { name: 'Name' }).fill('lee');
      await page.getByRole('textbox', { name: 'Code', exact: true }).fill('123456');
      await page.keyboard.press('Enter');
      await page.locator('.nb-side').getByRole('link', { name: 'Lee' }).waitFor();
      same(await page.evaluate(() => [...(window as unknown as { seen: Set<string> }).seen]), [PLAIN], 'what Lee saw');
    },
  },
  {
    name: 'colors: whoever comes with an invitation or a code gets plain ones, whoever was here before', at: '/at/projects', on: desktop,
    async run(page) {
      await run(page, 'set_choices', { values: { 'colors/surface': RED } });
      await until(page, (now) => now !== PLAIN, 'no color');
      await watch(page);
      for (const [to, title] of [['/invite/welcome', 'Welcome, Lee'], ['/in/sam-k7qf93?out', 'Sign in with this code?']] as const) {
        must((await kept(page)) !== null || to !== '/invite/welcome', 'nothing was kept, so this shows nothing');
        await page.goto(new URL(to, page.url()).href);
        await page.getByRole('heading', { name: title }).waitFor();
        await page.waitForTimeout(200);
        same(await seen(page), [PLAIN], to);
      }
    },
  },
];
