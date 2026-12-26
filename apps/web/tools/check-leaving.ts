// Sam signs in to another avatar, and somebody new comes to the one they left. On a real
// server and a real computer: this one. What Sam left running, kept or connected ends, and
// the new one gets none of it. It needs the program and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:leaving
// NBK, SHOW and PATIENCE are explained in on-computer.ts.

import { chromium, type Page } from 'playwright';
import { comeIn, shows } from './come-in.ts';
import { ask, end, finish, joins, open, origin, step, sure, wrong } from './on-computer.ts';

type Job = { id: string; state: string; why: string | null };
const more = (page: Page, of: string) => page.getByRole('button', { name: `More for ${of}` }).click();
const dialog = (page: Page) => page.getByRole('dialog');
/** Whoever is asked shows that it is still them. */
const proves = async (page: Page, secret: string) => { await dialog(page).getByRole('textbox', { name: 'Code from your authenticator app' }).fill(shows(secret)); await page.keyboard.press('Enter'); };

const chrome = await chromium.launch({ args: ['--disable-3d-apis'] });
try {
  // Dana was here first and runs everything. The first person is called Sam by the server.
  const dana = await open(chrome);
  await ask(dana, 'set_avatar', { name: 'Dana', handle: 'dana' });
  const invited = async (user: string) => (await ask<{ code: string }>(dana, 'invite', { user })).code;
  const comes = async (name: string) => {
    const page = await (await chrome.newContext({ viewport: { width: 1280, height: 820 } })).newPage();
    page.setDefaultTimeout(30_000);
    page.on('pageerror', (e) => wrong.push(`${name}: ${e.message}`));
    await page.goto(`${origin}/invite/${await invited('sam')}`);
    const { secret } = await comeIn(page, name);
    await page.locator('.nb-shell').waitFor();
    return { page, secret };
  };
  await ask(dana, 'add_avatar', { name: 'Sam' });
  const { page: sam, secret } = await comes('Sam');
  const { ref } = await joins(dana, '[jobs]\nto = ["*"]\ncommands = ["sam"]\n[terminal]\nto = ["sam"]\nfull = ["sam"]\nshell = "/bin/sh"\n');
  await ask(dana, 'share', { ref, user: 'sam', level: 'write' });

  let job = '';
  await step('Sam has a job and a terminal on a computer', sam, async () => {
    job = (await ask<Job>(sam, 'start_job', { ref, run: 'sleep 600' })).id;
    await sam.waitForFunction(async (id) => ((await (await fetch('/v1/get_job', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ id }) })).json()) as { state: string }).state === 'running', job);
    await sam.goto(`${origin}/at/workshop?show=terminal`);
    await sam.locator('.tm:not([hidden]) textarea.xterm-helper-textarea').focus();
    await sam.keyboard.type('echo $((40 + 2))');
    await sam.keyboard.press('Enter');
    await sam.locator('.tm:not([hidden]) .xterm-rows').getByText('42', { exact: true }).waitFor();
  });
  await step('and an encrypted vault, and colors of their own', sam, async () => {
    await ask(sam, 'set_choices', { values: { 'colors/accent': { hue: 250, saturation: 80 } } });
    await sam.goto(`${origin}/at/avatars/sam?files`);
    await sam.getByRole('button', { name: 'Add', exact: true }).first().click();
    await sam.getByRole('menuitem', { name: 'Vault', exact: true }).click();
    await dialog(sam).getByRole('textbox', { name: 'Name' }).fill('Crown');
    await dialog(sam).getByText('Encrypted end to end').click();
    await dialog(sam).getByRole('button', { name: 'Make the vault' }).click();
    await dialog(sam).getByRole('button', { name: 'Save the file' }).waitFor();
  });
  await step('an AI of theirs makes a link for anybody', sam, async () => {
    await ask(sam, 'create', { in: '/avatars/sam', name: 'plan.md', text: 'By the harbor' });
    const { key } = await ask<{ key: string }>(sam, 'connect', { name: 'Claude', kind: 'mcp' });
    const got = await fetch(`${origin}/v1/make_link`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${key}` }, body: JSON.stringify({ ref: '/avatars/sam/plan.md' }) });
    sure(got.ok, await got.clone().text());
    const stranger = await (await chrome.newContext()).newPage();
    await stranger.goto(`${origin}/open/${((await got.json()) as { key: string }).key}`);
    await stranger.getByText('By the harbor').waitFor();
    await sam.goto(`${origin}/at/avatars/sam`);
    await sam.locator('.nb-main').getByRole('button', { name: 'Cut off', exact: true }).first().click();
    await sam.getByText('is cut off, and can reach nothing').waitFor();
    await stranger.reload();
    await stranger.getByText('This link does not work any more').waitFor();
  });

  await step('before they go, the app says what does not come along', sam, async () => {
    await ask(sam, 'add_avatar', { name: 'Harbor' });
    await more(sam, 'A person');
    await sam.getByRole('menuitem', { name: 'Move to another avatar' }).click();
    await dialog(sam).getByText('Encrypted vaults do not come along.').waitFor();
    await dialog(sam).getByText('What you left running stops.').waitFor();
    await sam.getByRole('button', { name: 'Which avatar gets it' }).click();
    await sam.getByRole('option', { name: /Harbor/ }).click();
    await sam.getByRole('button', { name: 'Move it' }).click();
    await sam.getByText('You sign in to Harbor now.').or(dialog(sam).getByText('Is it still you?')).first().waitFor();
    if (await dialog(sam).getByText('Is it still you?').count()) await proves(sam, secret);
    await sam.getByText('You sign in to Harbor now.').waitFor();
    // And they do, in the browser that was signed out.
    await sam.getByRole('button', { name: /authenticator app|passkey/ }).first().waitFor();
    sure(await sam.getByRole('button', { name: 'Undo' }).count() === 0, 'what Sam did can still be taken back here');
  });
  await step('the job and the terminal are over', dana, async () => {
    const since = Date.now();
    for (;;) {
      const now = await ask<Job>(dana, 'get_job', { id: job });
      const [there] = await ask<{ uses: { what: string }[] }[]>(dana, 'programs', { ref });
      if (now.state === 'stopped' && there?.uses.length === 0) { sure(now.why?.startsWith('whoever started it') === true, `it says ${now.why}`); return; }
      sure(Date.now() - since < 30_000, `still ${now.state}, and ${JSON.stringify(there?.uses)}`);
      await dana.waitForTimeout(200);
    }
  });

  const { page: next } = await comes('Sam');
  await step('the computer does not take the new one for Sam', next, async () => {
    await next.goto(`${origin}/at/workshop?show=terminal`);
    await next.getByText(/was somebody else here before/).first().waitFor();
  });
  await step('the vault is closed to them', next, async () => {
    await next.goto(`${origin}/at/avatars/sam/Crown`);
    // They showed a moment ago who they are, so it asks nothing before it says that.
    await next.getByText('Somebody has to let you in').waitFor();
    sure(await next.getByText('Sam asked to be let in').count() > 0, 'nobody hears that they wait');
  });
  await step('and nothing of the one before is their taste', next, async () => {
    const { values } = await ask<{ values: Record<string, unknown> }>(next, 'get_choices', {});
    sure(!('colors/accent' in values), JSON.stringify(values));
  });
} finally {
  await end([chrome]);
}
finish();
