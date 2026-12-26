// Goes through the conflicts and releases of docs/qa/code.md in the app, on the
// demo and a real server. Each step here has the number it has there. After that
// come conflicts that the demo does not have. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:code
// NBK is another path to it, SHOW keeps a picture of every step there, light and
// dark, BROWSER=webkit takes the one of Safari, and SIZE=phone is a phone. ONLY
// does some of them, such as ONLY=CODE-40,CODE-41.

import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, type Page, webkit } from 'playwright';
import { comeInAs, readDemo } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = process.env.WEB ?? fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW, ONLY } = process.env;
const isPhone = process.env.SIZE === 'phone';
const kept = mkdtempSync(join(tmpdir(), 'nbk-code-'));
const nbk = spawn(NBK, ['demo', '--listen', process.env.LISTEN ?? '127.0.0.1:0', '--dns', '127.0.0.1:0', '--folder', join(kept, 'demo'), '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
process.on('exit', () => nbk.kill());
const { origin, links } = await readDemo(nbk);
if (SHOW) mkdirSync(SHOW, { recursive: true });

const browser = await (process.env.BROWSER === 'webkit' ? webkit : chromium).launch();
const wrong: string[] = [];
const failed: string[] = [];
const CODE = '/at/booking/boathouse';
const BRANCH = 'word-of-jo';

async function as(who: string): Promise<Page> {
  const size = isPhone ? { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true } : { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 };
  const page = await (await browser.newContext({ ...size, reducedMotion: 'reduce' })).newPage();
  page.setDefaultTimeout(15_000);
  await comeInAs(page, links, who);
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_|Failed to load resource/.test(m.text()) && wrong.push(`${who}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${who}: ${e.message}`));
  return page;
}
async function step(id: string, page: Page, does: () => Promise<unknown>): Promise<void> {
  if (ONLY && !ONLY.split(',').includes(id)) return;
  const start = Date.now();
  try {
    await does();
    console.log(` ok  ${id} (${Date.now() - start} ms)`);
  } catch (e) {
    failed.push(id);
    console.log(`FAIL ${id}: ${(e instanceof Error ? e.message : String(e)).split('\n').slice(0, 8).join('\n     ')}`);
    console.log(`     ${(await page.locator('main').innerText().catch(() => '')).replaceAll('\n', ' | ').slice(0, 900)}`);
  }
  if (!SHOW) return;
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    await page.screenshot({ path: join(SHOW, `${id} ${isPhone ? 'phone' : 'desktop'} ${colorScheme}.png`) }).catch(() => {});
  }
  await page.emulateMedia({ colorScheme: 'light' });
}
const says = (page: Page, text: string | RegExp, wait = 15_000) => page.getByText(text).first().waitFor({ timeout: wait });
const run = async (page: Page, op: string, input: unknown) => {
  const { ok, text } = await page.evaluate(async ([what, sent]) => {
    const got = await fetch(`/v1/${what}`, { method: 'POST', headers: { 'content-type': 'application/json', 'nbk-request': crypto.randomUUID() }, body: JSON.stringify(sent) });
    return { ok: got.ok, text: await got.text() };
  }, [op, input] as const);
  if (!ok) throw new Error(`${op}: ${text}`);
  return JSON.parse(text) as Record<string, unknown>;
};
const call = async (page: Page, ref: string, action: string, input: unknown, on?: string) => (await run(page, 'call', { ref, action, input, ...(on && { on }) })).reply as Record<string, unknown>;
const read = async (page: Page, ref: string) => (await run(page, 'read', { ref })).text;
const must = (is: boolean, why: string) => { if (!is) throw new Error(why); };
const same = (a: unknown, b: unknown, what: string) => must(JSON.stringify(a) === JSON.stringify(b), `${what}: ${JSON.stringify(a)}, and not ${JSON.stringify(b)}`);
const stays = (page: Page, file: string) => page.getByRole('radiogroup', { name: new RegExp(`^What stays(:| of) ${file.replace('.', '\\.')}$`) });
const pick = (page: Page, file: string, what: string) => stays(page, file).getByRole('radio', { name: what, exact: true }).click();
const own = (page: Page, file: string) => page.getByRole('group', { name: `Your own words: ${file}` }).getByRole('textbox');
const saveOn = (page: Page, branch: string) => page.getByRole('button', { name: `Save on ${branch}` });
const isOff = async (page: Page, branch: string) => await saveOn(page, branch).getAttribute('aria-disabled') === 'true' || await saveOn(page, branch).isDisabled();
const tab = (page: Page, name: RegExp) => page.getByRole('tab', { name });
const file = (page: Page, path: string) => page.locator('.nb-section', { has: page.getByRole('heading', { name: path, exact: true, level: 2 }) }).first();

try {
  const sam = await as('sam');
  const lee = await as('lee');
  await step('CODE-31', sam, async () => {
    await sam.goto(`${origin}${CODE}?show=pulls`);
    await sam.locator('[role=row]', { hasText: 'Say it the way Jo says it' }).first()[isPhone ? 'tap' : 'dblclick']();
    await says(sam, '3 files conflict with main.');
  });
  await step('CODE-32', sam, async () => {
    await sam.getByRole('button', { name: 'Choose what stays' }).click();
    await stays(sam, 'README.md').waitFor();
    await says(sam, 'Questions go to the chat of the booking folder.');
    await says(sam, 'Ask Jo about the boats, and Lee about the letters.');
    await says(sam, `main removed it, and ${BRANCH} changed it.`);
    must(await isOff(sam, BRANCH), 'it can be saved with nothing chosen');
  });
  await step('CODE-33', sam, async () => {
    await pick(sam, 'README.md', 'Both');
    await file(sam, 'README.md').getByRole('button', { name: 'See the whole file' }).click();
    const whole = sam.getByRole('group', { name: 'README.md, as it will be' });
    await whole.getByRole('textbox').waitFor();
    // Only what is near is drawn, and the end is what this is about.
    await whole.locator('.cm-scroller').evaluate((el) => { el.scrollTop = el.scrollHeight; });
    await whole.getByText('Questions go to the chat of the booking folder.').waitFor();
    await whole.getByText('Ask Jo about the boats, and Lee about the letters.').waitFor();
    same(await whole.getByRole('textbox').getAttribute('contenteditable'), 'false', 'it can be typed in');
  });
  await step('CODE-34', sam, async () => {
    await sam.getByRole('button', { name: 'Back to choosing' }).click();
    await pick(sam, 'src/letters.rs', 'My own');
    await own(sam, 'src/letters.rs').click();
    await sam.keyboard.press('ControlOrMeta+A');
    await sam.keyboard.type('         see you tomorrow at {when}. Jo decides at seven.\\n\\n\\');
    await says(sam, '2 of 3 files done.');
    await tab(sam, /Changes/).click();
    await sam.locator('.rp-difference').first().waitFor();
    await tab(sam, /Conflicts/).click();
    await own(sam, 'src/letters.rs').getByText('Jo decides at seven.').waitFor();
  });
  await step('CODE-35', sam, async () => {
    const before = String(await read(lee, `/booking/boathouse/${BRANCH}/README.md`));
    await call(lee, `/booking/boathouse/${BRANCH}/README.md`, 'write_file', { text: before.replace('Ask Jo about the boats', 'Ask Jo about boats and wind') });
    await says(sam, 'Ask Jo about boats and wind');
    await says(sam, '1 of 3 files done.');
    same(await stays(sam, 'README.md').locator('[aria-checked=true]').count(), 0, 'chosen where Lee changed it');
    await own(sam, 'src/letters.rs').getByText('Jo decides at seven.').waitFor();
  });
  await step('CODE-36', sam, async () => {
    await pick(sam, 'README.md', BRANCH);
    await pick(sam, 'docs/door.md', 'Keep the file');
    await says(sam, 'Everything is chosen.');
    await saveOn(sam, BRANCH).click();
    await says(sam, `${BRANCH} has everything from main`);
    await sam.locator('.rp-difference').first().waitFor();
    await tab(sam, /Conflicts/).waitFor({ state: 'detached' });
    const letters = String(await read(sam, `/booking/boathouse/${BRANCH}/src/letters.rs`));
    must(letters.includes('see you tomorrow at {when}. Jo decides at seven.\\n\\n\\\n         Tidewater'), `the letter is ${letters.slice(-300)}`);
    must(String(await read(sam, `/booking/boathouse/${BRANCH}/README.md`)).endsWith('every minute.\n\nAsk Jo about boats and wind, and Lee about the letters.\n'), 'the README is another one');
    must(String(await read(sam, `/booking/boathouse/${BRANCH}/docs/door.md`)).includes('Jo says: no booking'), 'the paper is gone');
  });
  await step('CODE-37', sam, async () => {
    await sam.getByRole('button', { name: 'Undo' }).click();
    await says(sam, '3 files conflict with main.');
  });
  await step('CODE-38', sam, async () => {
    await sam.getByRole('button', { name: 'Choose what stays' }).click();
    await sam.getByRole('radiogroup', { name: 'Wherever you chose nothing' }).getByRole('radio', { name: 'main', exact: true }).click();
    await saveOn(sam, BRANCH).click();
    await says(sam, `${BRANCH} has everything from main`);
    const gone = await run(sam, 'get', { ref: `/booking/boathouse/${BRANCH}/docs/door.md` }).then(() => false, () => true);
    must(gone, 'the paper is still there');
  });
  await step('CODE-40', sam, async () => {
    await sam.goto(`${origin}${CODE}?show=branches`);
    await sam.getByRole('button', { name: 'New release' }).click();
    const dialog = sam.getByRole('dialog');
    await dialog.getByRole('textbox', { name: 'Tag' }).fill('v1');
    await dialog.getByRole('textbox', { name: 'Title' }).fill('The first season');
    await dialog.getByRole('textbox', { name: 'Text' }).fill('Two boats, letters, and the wind.');
    await dialog.getByRole('button', { name: 'New release' }).click();
    await sam.getByRole('list', { name: 'Releases' }).getByRole('button', { name: /^The first season/ }).click();
    await says(sam, 'Two boats, letters, and the wind.');
  });
  await step('CODE-41', sam, async () => {
    await sam.getByRole('button', { name: 'More for The first season' }).click();
    await sam.getByRole('menuitem', { name: 'Add a file' }).click();
    const dialog = sam.getByRole('dialog');
    await dialog.getByRole('textbox', { name: 'Name' }).fill('boathouse.txt');
    await dialog.locator('input[type=file]').setInputFiles({ name: 'boathouse.txt', mimeType: 'text/plain', buffer: Buffer.from('two boats') });
    await dialog.getByRole('button', { name: 'Add a file' }).click();
    await dialog.waitFor({ state: 'detached' });
    const [load] = await Promise.all([sam.waitForEvent('download'), sam.getByRole('list', { name: 'Releases' }).getByRole('button', { name: 'boathouse.txt' }).click()]);
    same(load.suggestedFilename(), 'boathouse.txt', 'what comes down');
  });
  await step('CODE-42', sam, async () => {
    const rules = sam.getByRole('list', { name: 'Protected' });
    await rules.getByText('Changes only through a pull request, needs one approval, tests has to pass, commits cannot be taken out, cannot be removed').waitFor();
    await rules.scrollIntoViewIfNeeded();
  });

  // What Git calls by names of its own, pushed with the real one.
  const { key } = await run(sam, 'connect', { kind: 'key', name: 'laptop', level: 'write' }) as { key: string };
  const remote = `${origin.replace('://', `://sam:${encodeURIComponent(key)}@`)}/git`;
  const git = (folder: string, ...args: string[]) => execFileSync('git', ['-c', 'user.name=Sam', '-c', 'user.email=sam@example.org', '-c', 'commit.gpgsign=false', '-c', 'credential.helper=', ...args], { cwd: folder, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', GIT_TERMINAL_PROMPT: '0' } });
  const fresh = (name: string) => {
    const folder = join(kept, name);
    mkdirSync(folder, { recursive: true });
    git(folder, 'init', '-q', '-b', 'main');
    return { folder, write: (path: string, contents: string | Buffer) => writeFileSync(join(folder, path), contents), commit: (words: string) => { git(folder, 'add', '-A'); git(folder, 'commit', '-q', '-m', words); } };
  };
  const nine = (four: string, last: string) => `line 1\nline 2\nline 3\n${four}\nline 5\nline 6\nline 7\nline 8\n${last}\n`;
  const picture = (color: string) => Buffer.from(({ red: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==', blue: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPj/HwADBwIAMCbHYQAAAABJRU5ErkJggg==', black: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYGD4DwABBAEAfbLI3wAAAABJRU5ErkJggg==' })[color] ?? '', 'base64');
  const LONG = 'a branch whose name says everything that anybody could ever want to know about it'.replaceAll(' ', '-');

  await step('odd conflicts', sam, async () => {
    const { folder, write, commit } = fresh('odd');
    write('moved.txt', nine('line 4', 'line 9'));
    write('boat.png', picture('black'));
    write('thing', 'x\n');
    write('endless', 'a\nb\nc');
    commit('Begin');
    git(folder, 'checkout', '-q', '-b', LONG);
    git(folder, 'mv', 'moved.txt', 'moved there.txt');
    write('moved there.txt', nine('line 4 from the branch', 'line 9 from the branch'));
    write('boat.png', picture('blue'));
    git(folder, 'rm', '-q', 'thing');
    mkdirSync(join(folder, 'thing'));
    write('thing/inner', 'in\n');
    write('endless', 'a\nb\nthe branch');
    symlinkSync('there', join(folder, 'way'));
    commit('The branch');
    git(folder, 'checkout', '-q', 'main');
    git(folder, 'mv', 'moved.txt', 'moved here.txt');
    write('moved here.txt', nine('line 4 from main', 'line 9'));
    write('boat.png', picture('red'));
    write('thing', 'x changed\n');
    write('endless', 'a\nb\nmain');
    symlinkSync('here', join(folder, 'way'));
    commit('Main');
    await run(sam, 'create', { in: '/avatars/sam', name: 'odd', kind: 'repository', input: {} });
    git(folder, 'push', '-q', `${remote}/avatars/sam/odd.git`, 'main', LONG);
    const { id } = await call(sam, '/avatars/sam/odd', 'open_pull', { title: 'Odd', from: LONG }) as { id: string };
    await sam.goto(`${origin}/at/avatars/sam/odd?on=pull/${id}&show=conflicts`);
    await says(sam, 'It is a link, and leads somewhere else on each branch.');
    await sam.waitForFunction(() => [...document.querySelectorAll<HTMLImageElement>('.rp-sides img')].filter((one) => one.naturalWidth > 0).length === 2);
    await says(sam, /there is a folder with this name/);
  });
  await step('odd conflicts, chosen', sam, async () => {
    await pick(sam, 'boat.png', LONG);
    await pick(sam, 'endless', 'Both');
    await pick(sam, 'way', LONG);
    await pick(sam, 'thing', 'Remove it');
    await sam.getByRole('radiogroup', { name: /^The name of moved/ }).getByRole('radio', { name: 'moved here.txt' }).click();
    await pick(sam, 'moved there.txt', LONG);
    await says(sam, 'Everything is chosen.');
    await saveOn(sam, LONG).click();
    await says(sam, `${LONG} has everything from main`);
    const to = join(kept, 'odd again');
    git(kept, 'clone', '-q', '-b', LONG, `${remote}/avatars/sam/odd.git`, to);
    same(git(to, 'ls-files').trim().split('\n'), ['boat.png', 'endless', 'moved here.txt', 'thing/inner', 'way'], 'files');
    same(git(to, 'show', 'HEAD:endless'), 'a\nb\nmain\nthe branch', 'a last line without an end');
    same(git(to, 'show', 'HEAD:way'), 'there', 'a link');
    must(git(to, 'ls-tree', 'HEAD', 'way').startsWith('120000'), 'the link is a file now');
    same(git(to, 'show', 'HEAD:moved here.txt'), nine('line 4 from the branch', 'line 9 from the branch'), 'a file with two names');
    must(execFileSync('git', ['show', 'HEAD:boat.png'], { cwd: to }).equals(picture('blue')), 'another picture');
    git(to, 'fsck', '--strict');
  });
  await step('very many conflicts', sam, async () => {
    const { folder, write, commit } = fresh('many');
    const all = (words: string) => { for (let n = 0; n < 1200; n++) write(`file ${String(n).padStart(4, '0')}.txt`, `top\n${words}\nend\n`); commit(words); };
    all('begin');
    git(folder, 'checkout', '-q', '-b', 'side');
    all('from side');
    git(folder, 'checkout', '-q', 'main');
    all('from main');
    await run(sam, 'create', { in: '/avatars/sam', name: 'many', kind: 'repository', input: {} });
    git(folder, 'push', '-q', `${remote}/avatars/sam/many.git`, 'main', 'side');
    const { id } = await call(sam, '/avatars/sam/many', 'open_pull', { title: 'Many', from: 'side' }) as { id: string };
    const start = Date.now();
    await sam.goto(`${origin}/at/avatars/sam/many?on=pull/${id}&show=conflicts`);
    await stays(sam, 'file 0009.txt').waitFor({ timeout: 40_000 });
    console.log(`     1,200 conflicts are there after ${Date.now() - start} ms`);
    await sam.getByRole('button', { name: 'Show 10 more files' }).click();
    await pick(sam, 'file 0015.txt', 'Both');
    await says(sam, '1 of 1,200 files done.');
    await sam.getByRole('radiogroup', { name: 'Wherever you chose nothing' }).getByRole('radio', { name: 'side', exact: true }).click();
    const saving = Date.now();
    await saveOn(sam, 'side').click();
    await says(sam, 'side has everything from main', 60_000);
    console.log(`     and saved after ${Date.now() - saving} ms`);
    same(await read(sam, '/avatars/sam/many/side/file 0015.txt'), 'top\nfrom main\nfrom side\nend\n', 'the one that was chosen');
    same(await read(sam, '/avatars/sam/many/side/file 1199.txt'), 'top\nfrom side\nend\n', 'the last one');
  });
  await step('CODE-43', sam, async () => {
    const work = join(kept, 'checkout');
    git(kept, 'clone', '-q', `${remote}/booking/boathouse.git`, work);
    writeFileSync(join(work, 'src/slots.rs'), '// not finished\n');
    git(work, 'commit', '-q', '-a', '-m', 'What is not finished');
    // By a path it would be a repository with that name.
    const { ref } = await run(sam, 'get', { ref: '/booking/boathouse' }) as { ref: string };
    git(work, 'push', '-q', `${remote}/${ref}.git/unfinished`, 'HEAD:refs/heads/laptop/main');
    await sam.goto(origin + CODE);
    await sam.getByRole('list', { name: 'Not finished' }).getByText('One file: src/slots.rs').or(sam.getByText('1 file: src/slots.rs')).first().waitFor();
    await sam.getByRole('list', { name: 'Not finished' }).scrollIntoViewIfNeeded();
    await lee.goto(origin + CODE);
    await lee.locator('[role=row]', { hasText: 'Cargo.toml' }).first().waitFor();
    same(await lee.getByText('src/slots.rs').count(), 0, 'what Sam has not finished');
  });
} finally {
  await browser.close();
  const gone = once(nbk, 'exit');
  nbk.kill();
  await gone;
  rmSync(kept, { recursive: true, force: true });
}
if (wrong.length > 0) console.log([...new Set(wrong)].join('\n'));
if (failed.length > 0 || wrong.length > 0) process.exitCode = 1;
