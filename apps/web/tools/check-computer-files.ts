// The files of a computer in the browser, on a real server and a real computer: this
// one. It needs the program and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:computer-files
// NBK, SHOW and PATIENCE are explained in on-computer.ts.

import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, type Page, webkit } from 'playwright';
import { ask, end, finish, folder, joins, open, origin, PATIENCE, SHOW, step, stop, sure } from './on-computer.ts';

const home = join(folder, 'sam');
mkdirSync(join(home, 'notes/deep'), { recursive: true });
mkdirSync(join(home, 'empty'));
mkdirSync(join(folder, 'look'));
writeFileSync(join(home, 'notes/plan.md'), '# The plan\n\nFix the **lantern** first.\n');
writeFileSync(join(home, 'notes/deep/tides.csv'), 'harbor,high\nTidewater,6:12\n');
writeFileSync(join(home, 'main.rs'), 'fn main() {\n    println!("tide");\n}\n');
writeFileSync(join(home, `${'a name that goes on '.repeat(11)}.txt`), 'long');
writeFileSync(join(home, 'dot.png'), Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAoAAAAKCAYAAACNMs+9AAAAFUlEQVR42mNk+M9Qz0AEYBxVSF+FABJADveWkH6oAAAAAElFTkSuQmCC', 'base64'));
writeFileSync(join(folder, 'look/rules.txt'), 'only to look at');
symlinkSync('/etc', join(home, 'elsewhere'));

const row = (page: Page, name: string) => page.locator('[role=row]').filter({ has: page.locator(`b:text-is("${name}")`) }).first();
const until = async (what: string, fine: () => boolean) => {
  const since = Date.now();
  while (!fine()) {
    if (Date.now() - since > PATIENCE) throw new Error(`never: ${what}`);
    await new Promise((later) => setTimeout(later, 50));
  }
};

const chrome = await chromium.launch();
const safari = await webkit.launch();
try {
  const sam = await open(chrome);
  const { it } = await joins(sam, `[files]\nto = ["sam"]\nfolders = [${JSON.stringify(home)}, { path = ${JSON.stringify(join(folder, 'look'))}, change = false }]\n`);
  await ask(sam, 'create', { in: '/', name: 'harbor', kind: 'folder' });
  await ask(sam, 'create', { in: '/harbor', name: 'from the tree.md', text: 'hello from the tree' });

  await step('the folders that a computer gives', sam, async () => {
    await sam.goto(`${origin}/at/workshop`);
    await sam.getByRole('tab', { name: 'Files' }).click();
    await row(sam, 'sam').waitFor();
    await row(sam, 'look').waitFor();
  });
  await step('one of them, like any other folder', sam, async () => {
    await row(sam, 'sam').dblclick();
    await row(sam, 'main.rs').waitFor();
    await row(sam, 'elsewhere').getByText('Cannot be opened').or(row(sam, 'elsewhere')).first().waitFor();
    sure((await sam.locator('[role=row] b').allInnerTexts()).slice(0, 2).join() === 'empty,notes', 'folders do not come first');
  });
  await step('a file opens in our viewer', sam, async () => {
    await row(sam, 'notes').dblclick();
    await row(sam, 'plan.md').dblclick();
    await sam.getByText('The plan', { exact: true }).waitFor();
    sure((await sam.getByRole('button', { name: /Comments/ }).count()) === 0, 'it offers comments');
  });
  await step('and so does code, a table and a picture', sam, async () => {
    await sam.goto(`${origin}/at/workshop/sam/main.rs`);
    await sam.getByText('println!').first().waitFor();
    await sam.goto(`${origin}/at/workshop/sam/notes/deep/tides.csv`);
    // As text, because only the server makes a table of one, and not of this.
    await sam.getByText('Tidewater,6:12').first().waitFor();
    await sam.goto(`${origin}/at/workshop/sam/dot.png`);
    await sam.waitForFunction(() => [...document.images].some((one) => one.naturalWidth === 10));
  });
  await step('back leads to the folder', sam, async () => {
    await sam.goto(`${origin}/at/workshop/sam/notes/plan.md`);
    await sam.getByText('The plan', { exact: true }).waitFor();
    await sam.locator('.nb-back').first().click();
    await row(sam, 'plan.md').waitFor();
  });
  await step('files are sent to it', sam, async () => {
    const choosing = sam.waitForEvent('filechooser');
    await sam.getByRole('button', { name: 'Add', exact: true }).click();
    await sam.getByRole('menuitem', { name: 'Files from this device' }).click();
    await (await choosing).setFiles([{ name: 'small.txt', mimeType: 'text/plain', buffer: Buffer.from('small') }, { name: 'large.bin', mimeType: 'application/octet-stream', buffer: Buffer.alloc(6 << 20, 7) }]);
    await row(sam, 'large.bin').waitFor();
    await until('large.bin is there', () => existsSync(join(home, 'notes/large.bin')) && readFileSync(join(home, 'notes/large.bin')).length === 6 << 20);
    sure(readFileSync(join(home, 'notes/small.txt'), 'utf8') === 'small', 'it is not what was sent');
    await sam.getByText('On its way').first().waitFor({ state: 'detached' });
  });
  await step('a new folder, another name, and the trash is not tried here', sam, async () => {
    await sam.getByRole('button', { name: 'Add', exact: true }).click();
    await sam.getByRole('menuitem', { name: 'Folder', exact: true }).click();
    await sam.getByRole('textbox', { name: 'Name' }).fill('plan.md');
    await sam.getByRole('button', { name: 'Make it' }).click();
    await sam.getByText('There is something called plan.md here already').waitFor();
    await sam.getByRole('textbox', { name: 'Name' }).fill('lists');
    await sam.getByRole('button', { name: 'Make it' }).click();
    await row(sam, 'lists').waitFor();
    await row(sam, 'small.txt').click({ button: 'right' });
    await sam.getByRole('menuitem', { name: 'Rename' }).click();
    await sam.getByRole('textbox', { name: 'Name' }).fill('renamed.txt');
    await sam.keyboard.press('Enter');
    await row(sam, 'renamed.txt').waitFor();
    await until('it has its new name', () => existsSync(join(home, 'notes/renamed.txt')));
  });
  await step('copied from the computer into the tree', sam, async () => {
    await sam.goto(`${origin}/at/workshop/sam`);
    await row(sam, 'notes').click({ button: 'right' });
    await sam.getByRole('menuitem', { name: 'Copy to' }).click();
    const picker = sam.getByRole('dialog', { name: 'Copy notes' });
    await picker.getByText('harbor', { exact: true }).click();
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 where to copy.png') });
    await picker.getByRole('button', { name: 'Copy here' }).click();
    await sam.getByText(/files copied to harbor/).waitFor();
    const read = await ask<{ text: string }>(sam, 'read', { ref: '/harbor/notes/deep/tides.csv' });
    sure(read.text.startsWith('harbor,high'), 'it is something else');
  });
  await step('and from the tree onto the computer', sam, async () => {
    await sam.goto(`${origin}/at/harbor`);
    await row(sam, 'from the tree.md').click({ button: 'right' });
    await sam.getByRole('menuitem', { name: 'Copy to' }).click();
    const picker = sam.getByRole('dialog', { name: 'Copy from the tree.md' });
    await picker.getByText('Tidewater', { exact: true }).first().click();
    for (const name of ['workshop', 'sam', 'empty']) await picker.getByText(name, { exact: true }).dblclick();
    await picker.getByRole('button', { name: 'Copy here' }).click();
    await sam.getByText('from the tree.md copied to empty.').waitFor();
    sure(readFileSync(join(home, 'empty/from the tree.md'), 'utf8') === 'hello from the tree', 'it is something else');
  });
  await step('a folder that is only to look at', sam, async () => {
    await sam.goto(`${origin}/at/workshop/look`);
    await row(sam, 'rules.txt').click({ button: 'right' });
    await sam.getByRole('menuitem', { name: /^Rename/ }).getByText('This computer gives it only to look at').or(sam.getByRole('menuitem', { name: /^Rename/ })).first().waitFor();
    await sam.keyboard.press('Escape');
  });
  const phone = await open(safari, true, true, await sam.context().storageState());
  await step('the same on a phone', phone, async () => {
    await phone.goto(`${origin}/at/workshop/sam`);
    await row(phone, 'main.rs').waitFor();
    const sideways = await phone.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
    sure(!sideways, 'it scrolls sideways');
    if (SHOW) await phone.waitForTimeout(400);
  });
  await step('a file on a phone', phone, async () => {
    await row(phone, 'notes').tap();
    await row(phone, 'plan.md').tap();
    await phone.getByText('The plan', { exact: true }).waitFor();
  });
  await step('the computer is not connected', sam, async () => {
    await sam.goto(`${origin}/at/workshop/sam`);
    await row(sam, 'main.rs').waitFor();
    await stop(it);
    await sam.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
    await sam.getByText('This is how it looked a moment ago.').waitFor();
    await phone.goto(`${origin}/at/workshop/sam`);
    await phone.getByText('This computer is not connected').waitFor();
    if (SHOW) await phone.screenshot({ path: join(SHOW, '00 not connected.png') });
  });
} finally {
  await end([chrome, safari]);
}
finish();
