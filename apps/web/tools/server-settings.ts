// A part of `check-server.ts`: a file with settings on a real server, with one
// person in its code, one in its values, and a script.

import type { Page } from 'playwright';

const NOTE = '# written by Lee';
const NOTED = ' while Sam changes the values below, and nothing gets lost';
const file = (note: string, port: string, name: string, tags: string, on: string) => `${note}\r\nserver:\r\n  port: ${port}   # as in the plan\r\n  name: ${name}\r\n  tags: [${tags}]\r\n  open: ${on}\r\n  key: hunter2`;
const START = file(NOTE, '8080', "'harbor'", 'a, b', 'yes');

type Step = (name: string, page: Page, does: () => Promise<unknown>) => Promise<void>;

const send = (page: Page, op: string, body: unknown) => page.evaluate(async ([to, sent]) => {
  const got = await fetch(`/v1/${String(to)}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(sent) });
  return { status: got.status, text: await got.text() };
}, [op, body] as const);
const read = (page: Page, path: string) => page.evaluate(async (at) => (await fetch(`/v1/read?ref=${encodeURIComponent(at)}`)).text(), path);
const same = (is: unknown, wanted: unknown, what: string) => { if (JSON.stringify(is) !== JSON.stringify(wanted)) throw new Error(`${what}: ${JSON.stringify(is)}, and not ${JSON.stringify(wanted)}`); };
const made = async (page: Page, input: unknown) => {
  const got = await send(page, 'create', input);
  if (got.status !== 200) throw new Error(`create: ${got.status} ${got.text}`);
};
const until = async (page: Page, path: string, wanted: string) => {
  for (let i = 0; i < 100 && (await read(page, path)) !== wanted; i++) await page.waitForTimeout(200);
  same(await read(page, path), wanted, path);
};

/** `/projects` is a folder both can write in. */
export async function settingsTogether({ sam, lee, origin, step }: { sam: Page; lee: Page; origin: string; step: Step }): Promise<void> {
  const path = '/projects/harbor.yaml';
  await step('one changes values, one types in the code, and a script does both, at once', sam, async () => {
    await made(sam, { in: '/projects', name: 'harbor.yaml', text: START });
    for (const page of [sam, lee]) {
      await page.goto(`${origin}/at${path}`);
      await page.getByRole('textbox', { name: 'server › port' }).waitFor();
    }
    await lee.getByRole('button', { name: 'Show the code', exact: true }).click();
    await lee.locator('.ed-source .cm-line', { hasText: NOTE }).click();
    await lee.keyboard.press('End');
    const values = async () => {
      await sam.getByRole('textbox', { name: 'server › port' }).fill('0x1F90');
      await sam.keyboard.press('Enter');
      await sam.getByRole('textbox', { name: 'server › name' }).fill('no');
      await sam.keyboard.press('Enter');
      await sam.getByRole('switch', { name: 'server › open' }).click();
      const add = sam.getByRole('textbox', { name: 'Add to server › tags' });
      await add.fill('22:22');
      await add.press('Enter');
    };
    const script = async () => {
      const got = await send(lee, 'call', { ref: path, action: 'set_value', input: { at: '/server/tags/0', value: 'on' } });
      if (got.status !== 200) throw new Error(`the script: ${got.status} ${got.text}`);
      if (got.text.includes('hunter2')) throw new Error(`the script heard a value: ${got.text}`);
    };
    await Promise.all([lee.keyboard.type(NOTED, { delay: 30 }), values(), script()]);
    const wanted = file(`${NOTE}${NOTED}`, '0x1F90', "'no'", "'on', b, '22:22'", 'no');
    await until(sam, path, wanted);
    await sam.getByRole('textbox', { name: 'server › tags › 1' }).waitFor();
    same(await sam.getByRole('textbox', { name: 'server › tags › 1' }).inputValue(), 'on', 'what the script did, for Sam');
    await lee.locator('.ed-source .cm-line', { hasText: 'port: 0x1F90' }).waitFor();
  });
  await step('undo takes back what one did, and nothing of the others', sam, async () => {
    for (let i = 0; i < 4; i++) await sam.getByRole('button', { name: 'Undo', exact: true }).click();
    await until(sam, path, file(`${NOTE}${NOTED}`, '8080', "'harbor'", "'on', b", 'yes'));
  });
  await step('the history says where something changed, and never the value', sam, async () => {
    const history = await read(sam, path) && await sam.evaluate(async (ref) => (await fetch(`/v1/history?ref=${encodeURIComponent(ref)}`)).text(), path);
    if (!history.includes('/server/tags/0')) throw new Error(`it does not say where: ${history.slice(0, 600)}`);
    if (/hunter2|22:22/.test(history)) throw new Error('a value is in the history');
  });
  await step('whoever only reads has no controls and changes nothing, and others hear nothing', sam, async () => {
    await made(sam, { in: '/', name: 'signs', kind: 'folder' });
    await made(sam, { in: '/signs', name: 'signs.toml', text: 'color = "#ff8800"\nkey = "hunter2"\n' });
    const change = { ref: '/signs/signs.toml', action: 'set_value', input: { at: '/color', value: 'x' } };
    const [closed, none] = [await send(lee, 'call', change), await send(lee, 'call', { ...change, ref: '/signs/nothing.toml' })];
    same(closed, none, 'for whoever cannot open it, it is as if there was nothing');
    if (/color|hunter2/.test(closed.text)) throw new Error(`they hear ${closed.text}`);
    const lees = (JSON.parse(await lee.evaluate(async () => (await fetch('/v1/me')).text())) as { user: { id: string } }).user.id;
    const shared = await send(sam, 'share', { ref: '/signs', user: lees, level: 'read' });
    if (shared.status !== 200) throw new Error(`share: ${shared.text}`);
    await lee.goto(`${origin}/at/signs/signs.toml`);
    await lee.locator('.nb-value-said', { hasText: '#ff8800' }).waitFor();
    same(await lee.locator('.nb-values').locator('input:not([type=search]), textarea, [role=switch], .nb-pick').count(), 0, 'controls');
    const refused = await send(lee, 'call', change);
    if (refused.status !== 403) throw new Error(`they could change it: ${refused.status} ${refused.text}`);
    await until(sam, '/signs/signs.toml', 'color = "#ff8800"\nkey = "hunter2"\n');
  });
}
