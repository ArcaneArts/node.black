import { LONG, LONG_FOLDER } from '@node-black/client/stand-in';

/** One address worth looking at. `then` is what a person does there first. */
export interface Case {
  id: string;
  to: string;
  then?: (page: import('playwright').Page, phone: boolean) => Promise<void>;
}

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const encode = (path: string) => `/at${path.split('/').map(encodeURIComponent).join('/')}`;
/** Chooses something, where a look at it stands beside the list. */
const choose = (name: string): Case['then'] => async (page, phone) => {
  if (!phone) await page.locator(row(name)).click();
};
/** Folders that are open in place, as in the draft. */
const open = (...names: string[]): Case['then'] => async (page, phone) => {
  if (!phone) for (const name of names) await page.locator(row(name)).getByRole('button', { name: 'Look inside' }).click();
};

/** The command bar, with something typed in it. */
const openBar = (text: string): Case['then'] => async (page) => {
  await page.locator('[role=row] b, .nb-nothing').first().waitFor();
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
  await page.getByRole('combobox', { name: 'Search, or do something' }).pressSequentially(text);
  await page.waitForTimeout(400);
};

const AUTOMATION = '/at/projects/boathouse/letters%20to%20tasks';
const written: NonNullable<Case['then']> = async (page) => { await page.getByText('Write down a task').first().waitFor(); };
const TABLE = '/at/projects/boathouse/launch%20tasks';
const FORM = '/at/projects/boathouse/harbor%20day';
const ready: Case['then'] & {} = async (page) => { await page.locator('.tb-row').first().waitFor(); };
/** Begins to change a cell, by typing or with Enter. */
const typeIn = (column: number, what: string): Case['then'] => async (page, phone) => {
  await ready(page, phone);
  const cell = page.locator('.tb-row').nth(1).locator(`[aria-colindex="${column}"]`);
  if (phone) { await page.locator('.tb-scroll').evaluate((el, to) => { el.scrollLeft = to; }, column > 2 ? 260 : 0); await cell.tap(); await cell.tap(); } else await cell.click();
  if (what === 'Enter') { if (!phone) await page.keyboard.press('Enter'); } else await page.keyboard.type(what);
};

const TEAM = '/at/projects/Team';
/** Opens a vault the way somebody does who has to show who they are. */
const unlock: Case['then'] & {} = async (page) => {
  await page.getByRole('button', { name: 'Open it' }).click();
  await page.getByRole('button', { name: 'Use a passkey' }).click();
  await page.getByRole('searchbox', { name: 'Find an entry' }).waitFor();
};
const inVault = (name: string, then?: Case['then']): Case['then'] => async (page, phone) => {
  await unlock(page, phone);
  await page.locator('[role=row]', { hasText: name }).first().click();
  await page.getByRole('list').first().waitFor();
  await then?.(page, phone);
};

const CREW = '/at/projects/crew';
const HERO = '/at/projects/api/harbor%20at%20dusk.png';
const BRIEF = '/at/projects/api/launch%20brief.md';

/** Somebody chose colors, or an Admin did for everybody. */
function choosing(values: Record<string, unknown>, op = 'set_choices'): Case['then'] & {} {
  return async (page) => {
    await page.evaluate(([what, sent]) => (window as unknown as { wire: { run: (op: unknown, input: unknown) => Promise<unknown> } }).wire.run(what, { values: sent }), [op, values] as const);
    await page.waitForTimeout(250);
  };
}

/** The same cases, with the same names, as the drafts had, so each picture can
 * be put beside the one it came from. */
export const CASES: readonly Case[] = [
  { id: 'tree', to: '/at', then: open('projects', 'api', 'avatars') },
  { id: 'tree-folder', to: '/at/projects/api', then: choose('harbor at dusk.png') },
  { id: 'tree-menu', to: '/at/projects/api', then: async (page, phone) => {
    if (phone) await page.locator(row('contracts')).getByRole('button', { name: 'More' }).tap();
    else await page.locator(row('contracts')).click({ button: 'right', position: { x: 90, y: 20 } });
    await page.locator('[role=menu]').waitFor();
  } },
  { id: 'tree-pictures', to: '/at/photos/summer%202026' },
  { id: 'tree-empty', to: '/at/projects/api/interviews' },
  { id: 'tree-loading', to: '/at/projects/api?slow' },
  { id: 'tree-offline', to: '/at', then: async (page) => {
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').waitFor();
  } },
  { id: 'tree-no-access', to: '/at/legal' },
  { id: 'tree-long-name', to: '/at/projects/boathouse', then: choose(LONG) },
  { id: 'tree-long-path', to: encode(`/projects/boathouse/${LONG_FOLDER}`) },
  { id: 'tree-many', to: '/at/photos/archive?as=rows' },
  { id: 'tree-many-grid', to: '/at/photos/archive' },
  { id: 'tree-as-claude', to: '/shared?me=claude' },
  { id: 'file-env', to: '/at/projects/api', then: async (page, phone) => {
    const text = '# Where the boats are\nexport HOST="harbor.example.org" # north\nPORT=4747\nDATABASE_URL=postgres://harbor:tide@db.example.org/boats\nPORT=5000\nEMPTY=\nA_VERY_LONG_NAME_THAT_SOMEBODY_GAVE_TO_A_VARIABLE_FOR_NO_GOOD_REASON=1\n';
    await page.evaluate((said) => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<unknown> } }).wire.run('create', { in: 'node:api', name: '.env', text: said }), text);
    if (phone) await page.locator(row('.env')).tap(); else await page.locator(row('.env')).dblclick();
    await page.getByRole('button', { name: 'Show HOST' }).click();
  } },
  { id: 'vault-locked', to: TEAM },
  { id: 'vault-asks', to: TEAM, then: async (page) => { await page.getByRole('button', { name: 'Open it' }).click(); await page.getByRole('dialog').getByRole('button', { name: 'Use a passkey' }).waitFor(); } },
  { id: 'vault-list', to: TEAM, then: unlock },
  { id: 'vault-entry', to: TEAM, then: inVault('Harbor office', async (page) => { await page.getByRole('button', { name: 'Show Code' }).click(); await page.getByRole('timer').waitFor(); await page.getByRole('button', { name: 'Show Password' }).click(); await page.getByText('correct-horse').waitFor(); }) },
  { id: 'vault-long', to: TEAM, then: inVault('A site with a name') },
  { id: 'vault-passkey', to: TEAM, then: inVault('Boat register') },
  { id: 'vault-section', to: TEAM, then: inVault('Booking service') },
  { id: 'vault-change', to: TEAM, then: inVault('Harbor office', async (page) => { await page.getByRole('button', { name: 'Change', exact: true }).click(); await page.getByRole('dialog').getByRole('textbox', { name: 'Title' }).waitFor(); }) },
  { id: 'vault-earlier', to: TEAM, then: inVault('Harbor office', async (page) => { await page.getByRole('button', { name: '1 earlier version' }).click(); await page.getByRole('button', { name: 'Bring back' }).waitFor(); }) },
  { id: 'vault-variables', to: '/at/projects/Booking%20server', then: async (page) => { await page.getByRole('checkbox', { name: 'Pick PORT' }).check(); } },
  { id: 'vault-empty', to: '/at/projects/New%20vault', then: async (page) => { await page.getByRole('button', { name: 'Open it' }).click(); await page.getByRole('button', { name: 'Use a passkey' }).click(); await page.getByText('Nothing in it yet').waitFor(); } },
  { id: 'vault-new', to: '/at/projects', then: async (page) => { await page.getByRole('button', { name: 'Add', exact: true }).first().click(); await page.getByRole('menuitem', { name: 'Vault', exact: true }).click(); await page.getByRole('dialog').getByRole('textbox', { name: 'Name' }).waitFor(); } },
  { id: 'code-files', to: '/at/projects/api/code' },
  { id: 'code-folder', to: '/at/projects/api/code/tide/real-water/src' },
  { id: 'code-file', to: '/at/projects/api/code/main/src/harbor/mod.rs?line=8-15' },
  { id: 'code-page', to: '/at/projects/api/code/main/README.md' },
  { id: 'code-history', to: '/at/projects/api/code?show=history' },
  { id: 'code-branches', to: '/at/projects/api/code?show=branches' },
  { id: 'code-commit', to: '/at/projects/api/code?show=history', then: async (page) => {
    await page.locator(row('Put three boats in the harbor')).dblclick();
    await page.getByRole('button', { name: /^mod\.rs/ }).click();
    await page.locator('.cm-deletedChunk').first().waitFor();
  } },
  { id: 'code-app', to: '/apps/code' },
  { id: 'code-pulls', to: '/at/projects/api/code?show=pulls' },
  { id: 'code-runs', to: '/at/projects/api/code?show=runs' },
  { id: 'code-runs-set-up', to: '/at/projects/api/code?show=runs&part=setup' },
  { id: 'code-pull', to: '/at/projects/api/code?on=pull/water' },
  { id: 'code-pull-changes', to: '/at/projects/api/code?on=pull/water&show=changes', then: async (page) => { await page.locator('.ed-compare .ed-face').first().waitFor(); } },
  { id: 'code-pull-draft', to: '/at/projects/api/code?on=pull/paper' },
  { id: 'code-pull-over', to: '/at/projects/api/code?on=pull/port' },
  { id: 'code-releases', to: '/at/projects/api/code?show=branches', then: async (page) => { await page.getByRole('list', { name: 'Releases' }).getByRole('button', { name: /^Boats, tides/ }).click(); } },
  { id: 'code-pull-conflicts', to: '/at/projects/api/code?on=pull/signs&show=conflicts', then: async (page) => { await page.locator('.rp-sides').first().waitFor(); } },
  { id: 'calendar-week', to: '/apps/calendar/week/2026-12-21' },
  { id: 'calendar-event', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.getByRole('button', { name: /^Launch call/ }).first().click(); } },
  { id: 'calendar-day', to: '/apps/calendar/day/2026-12-24' },
  { id: 'calendar-month', to: '/apps/calendar/month/2026-12-01' },
  { id: 'calendar-agenda', to: '/apps/calendar/agenda/2026-12-24' },
  { id: 'calendar-year', to: '/apps/calendar/year/2026-12-24' },
  { id: 'calendar-three', to: '/apps/calendar/three/2026-12-23' },
  { id: 'calendar-long-name', to: '/apps/calendar/week/2027-01-04', then: async (page) => { await page.locator('.cal-event[data-uid="node:boats#long"]').first().click(); } },
  { id: 'calendar-new', to: '/apps/calendar/week/2026-12-21', then: async (page, phone) => { if (phone) return; await page.getByRole('button', { name: 'New event' }).click(); await page.getByRole('textbox', { name: 'Title' }).waitFor(); } },
  { id: 'calendar-edit', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.getByRole('button', { name: /^Launch call/ }).first().click(); await page.getByRole('button', { name: 'Edit' }).click(); await page.getByRole('textbox', { name: 'Title' }).waitFor(); } },
  { id: 'calendar-invited', to: '/apps/calendar/week/2026-12-28', then: async (page) => { await page.getByRole('button', { name: /^Try it on the water/ }).first().click(); await page.getByText('Mika Holm').waitFor(); } },
  { id: 'calendar-invite', to: '/apps/calendar/week/2026-12-28', then: async (page) => { await page.getByRole('button', { name: /^Try it on the water/ }).first().click(); await page.getByRole('button', { name: 'Invite' }).click(); await page.getByRole('dialog').getByText('Others, by mail').waitFor(); } },
  { id: 'calendar-notice', to: '/notices?invited', then: async (page) => { await page.getByText('invited you to Harbor party').click(); await page.getByRole('dialog').getByRole('button', { name: 'Yes' }).waitFor(); } },
  { id: 'calendar-quick', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.locator('.nb-bar').getByRole('button', { name: /^More for/ }).click(); await page.getByRole('menuitem', { name: 'Add from a sentence' }).click(); await page.getByRole('textbox', { name: 'What, when and where' }).fill('Lunch with Lee friday 12:30 at the pier'); await page.waitForTimeout(400); } },
  { id: 'calendar-find', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.locator('.nb-bar').getByRole('button', { name: /^More for/ }).click(); await page.getByRole('menuitem', { name: 'Find a time' }).click(); await page.getByText('Everybody can').first().waitFor(); } },
  { id: 'calendar-zones', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.evaluate(() => localStorage.setItem('calendar:beside', 'Asia/Tokyo')); await page.reload(); await page.getByText('Tokyo').first().waitFor(); } },
  { id: 'calendar-loading', to: '/apps/calendar/week/2026-12-21?slow' },
  { id: 'calendar-offline', to: '/apps/calendar/week/2026-12-21', then: async (page) => { await page.locator('.cal-event').first().waitFor(); await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false)); await page.getByText('No connection.').waitFor(); } },
  { id: 'calendar-empty', to: '/apps/calendar?events=none' },
  { id: 'bar', to: '/at/projects/api', then: openBar('') },
  { id: 'bar-typed', to: '/at/projects/api', then: openBar('harbor') },
  { id: 'bar-nothing', to: '/at/projects/api', then: openBar('qwertz') },
  { id: 'search-start', to: '/search' },
  { id: 'search', to: '/search?q=harbor' },
  { id: 'search-narrowed', to: '/search?q=boats+kind%3Afile+from%3Adana+after%3A2026' },
  { id: 'search-folder', to: '/search?q=boats&in=node:api' },
  { id: 'search-comments', to: '/search?q=is%3Acomment' },
  { id: 'search-menu', to: '/search?q=harbor', then: async (page) => { await page.getByRole('button', { name: 'Filter' }).click(); await page.getByRole('menuitem', { name: 'When' }).click(); await page.getByRole('menuitem', { name: 'The last 7 days' }).waitFor(); } },
  { id: 'search-nothing', to: '/search?q=lighthouse&in=node:api' },
  { id: 'search-reading', to: '/search', then: async (page) => { await page.evaluate(() => (window as unknown as { wire: { behind: (on: boolean) => void } }).wire.behind(true)); await page.getByRole('searchbox').fill('lighthouse'); await page.getByText('Nothing found so far').waitFor(); } },
  { id: 'search-opened', to: '/at/handbook.md?find=spare+key&near=900' },
  { id: 'search-opened-comment', to: '/node/brief%23_talk/count' },
  { id: 'search-long', to: '/search?q=minutes' },
  { id: 'search-loading', to: '/search?q=harbor&slow' },
  { id: 'search-offline', to: '/search', then: async (page) => { await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false)); await page.getByText('No connection.').waitFor(); await page.getByRole('searchbox').fill('harbor'); await page.getByText('Searching needs a connection').waitFor(); } },
  { id: 'share-folder', to: '/at/projects/api?share=node:api' },
  { id: 'share-change', to: '/at/projects/api?share=node:api', then: async (page) => { await page.getByRole('dialog').getByRole('button', { name: /Claude/ }).click(); } },
  { id: 'share-add', to: '/at/projects/boathouse?share=node:boathouse', then: async (page) => { await page.getByRole('searchbox', { name: 'Add or find someone' }).fill('cl'); } },
  { id: 'share-avatar', to: '/at/projects/boathouse?share=node:boathouse', then: async (page) => { await page.getByRole('searchbox', { name: 'Add or find someone' }).fill('cl'); await page.getByRole('dialog').getByRole('button', { name: /Claude/ }).click(); } },
  { id: 'share-own-list', to: '/at/projects/api?share=node:contracts' },
  { id: 'share-read', to: '/at/projects/boathouse?share=node:boathouse&me=lee' },
  { id: 'share-no-access', to: '/at?share=node:legal' },
  { id: 'share-alone', to: '/at/avatars/sam?share=node:sam' },
  { id: 'file-picture', to: HERO },
  { id: 'file-words', to: BRIEF },
  { id: 'file-past', to: `${HERO}?rev=1` },
  { id: 'file-past-words', to: `${BRIEF}?rev=6` },
  { id: 'file-comment', to: `${HERO}?comment=boats` },
  { id: 'file-comment-words', to: `${BRIEF}?comment=count` },
  { id: 'file-zoom', to: HERO, then: async (page) => { await page.getByRole('img', { name: 'harbor at dusk.png' }).waitFor(); for (let i = 0; i < 3; i++) await page.keyboard.press('+'); await page.waitForTimeout(350); } },
  { id: 'file-point', to: HERO, then: async (page, phone) => {
    if (phone) await page.getByRole('button', { name: /^Comments/ }).tap();
    await page.getByRole('button', { name: 'Point at a spot in the picture' }).click();
  } },
  { id: 'file-edit', to: BRIEF, then: async (page) => { await page.locator('.cm-content').first().click(); } },
  { id: 'file-read', to: '/at/handbook.md?me=lee' },
  { id: 'file-many-versions', to: '/at/handbook.md?rev=211' },
  { id: 'file-fresh', to: '/at/projects/api/README.md' },
  { id: 'file-many', to: '/at/photos/archive/IMG_00417.jpg' },
  { id: 'file-no-preview', to: '/at/projects/api/contracts/lease%202026.pdf' },
  { id: 'file-long-name', to: encode(`/projects/boathouse/${LONG}`) },
  { id: 'file-offline', to: BRIEF, then: async (page) => { await page.locator('.cm-content').first().waitFor(); await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false)); await page.getByText('No connection.').waitFor(); } },
  { id: 'user', to: '/at/avatars/sam' },
  { id: 'user-avatar', to: '/at/avatars/claude?me=dana' },
  { id: 'user-avatar-watched', to: '/at/avatars/claude' },
  { id: 'user-managed', to: '/at/avatars/lee?me=dana' },
  { id: 'user-managed-ai', to: '/at/avatars/lee?me=dana&through=mail-helper' },
  { id: 'user-member', to: '/at/avatars/lee' },
  { id: 'user-connect-address', to: '/at/avatars/sam', then: async (page) => { await page.getByRole('button', { name: 'Connect an AI' }).click(); } },
  { id: 'user-connect', to: '/at/avatars/sam', then: async (page) => {
    await page.getByRole('button', { name: 'Connect an AI' }).click();
    await page.getByRole('button', { name: 'A key for a script' }).click();
    await page.getByRole('textbox', { name: 'Name' }).fill('backup script');
    await page.getByRole('dialog').getByRole('treeitem', { name: /^api/ }).click();
  } },
  { id: 'user-narrow', to: '/at/avatars/sam?through=editor' },
  { id: 'user-idle', to: '/at/avatars/sam?through=frame' },
  { id: 'user-move', to: '/at/avatars/sam', then: async (page, phone) => {
    if (phone) await page.getByRole('button', { name: 'Avatar', exact: true }).tap();
    await page.getByRole('button', { name: 'More for An AI, over MCP' }).click();
    await page.getByRole('menuitem', { name: 'Move to another avatar' }).click();
  } },
  { id: 'user-off', to: '/at/avatars/sam', then: async (page, phone) => {
    if (phone) await page.getByRole('button', { name: 'Avatar', exact: true }).tap();
    await page.getByRole('button', { name: 'More for A person' }).click();
    await page.getByRole('menuitem', { name: 'Take off' }).click();
  } },
  { id: 'connect', to: '/connect?request=claude&me=dana', then: async (page) => { await page.getByRole('radio', { name: /Dana/ }).click(); } },
  { id: 'user-undone', to: '/at/avatars/sam', then: async (page) => {
    await page.getByRole('button', { name: /^Undo all since/ }).click();
    await page.getByRole('button', { name: 'Put it all back' }).scrollIntoViewIfNeeded();
  } },
  { id: 'user-menu', to: '/at/avatars/sam', then: async (page) => { await page.getByRole('button', { name: 'More for Claude on my laptop' }).first().click(); } },
  { id: 'user-opened', to: '/at/avatars/sam?through=laptop&opened' },
  { id: 'user-offline', to: '/at/avatars/sam', then: async (page) => {
    await page.getByRole('list', { name: 'What you can open' }).waitFor();
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').waitFor();
  } },
  { id: 'chat', to: `${CREW}/harbor` },
  { id: 'chat-thread', to: `${CREW}/harbor?thread=heavy` },
  { id: 'chat-new', to: `${CREW}/general` },
  { id: 'chat-empty', to: `${CREW}/weather` },
  { id: 'chat-long-name', to: encode(`/projects/crew/${LONG.replace(/\.pdf$/, '')}`) },
  { id: 'chat-large', to: `${CREW}/log?large` },
  { id: 'chat-message', to: '/node/harbor%23message/m5' },
  { id: 'chat-loading', to: `${CREW}/harbor?slow` },
  { id: 'chat-offline', to: `${CREW}/harbor`, then: async (page) => {
    await page.getByText('He still talks about it.').waitFor();
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').waitFor();
    await page.locator('.cm-content, textarea').last().click();
    await page.keyboard.type('Yes, they are in the van already.');
    await page.keyboard.press('Enter');
    await page.getByText('Goes out when you are back online').waitFor();
  } },
  { id: 'chat-read', to: '/at/projects/harbor%20news?me=lee' },
  { id: 'chat-no-access', to: '/at/legal/keys?me=lee' },
  { id: 'chat-menu', to: `${CREW}/harbor`, then: async (page, phone) => {
    const mine = page.locator('[data-message="m13"]');
    if (phone) await mine.dispatchEvent('contextmenu', { clientX: 200, clientY: 300 });
    else await mine.click({ button: 'right' });
    await page.locator('[role=menu]').waitFor();
  } },
  { id: 'chat-about', to: `${CREW}/harbor`, then: async (page) => { await page.getByRole('button', { name: 'About' }).click(); } },
  { id: 'chat-files', to: `${CREW}/regatta` },
  { id: 'chat-brought', to: encode(`/projects/crew/${LONG.replace(/\.pdf$/, '')}`) },
  { id: 'chat-poll', to: '/at/projects/harbor%20news' },
  { id: 'chat-later', to: '/apps/chat/d-claude' },
  { id: 'chat-when', to: '/apps/chat/d-claude', then: async (page) => { await page.locator('.nb-foot .cm-content').click(); await page.keyboard.type('Happy new year'); await page.getByRole('button', { name: 'Send later' }).click(); await page.getByRole('dialog').waitFor(); } },
  { id: 'chat-ask', to: '/apps/chat/d-claude', then: async (page) => { await page.getByRole('button', { name: 'Ask everybody' }).click(); await page.getByRole('textbox', { name: 'Question' }).fill('What do we eat on Friday?'); await page.getByRole('textbox', { name: 'Answer 1' }).fill('Fish'); await page.getByRole('textbox', { name: 'Answer 2' }).fill('Soup'); } },
  { id: 'chat-folder', to: `${CREW}/general?beside` },
  { id: 'chat-command', to: `${CREW}/general?beside`, then: async (page) => { await page.locator('.nb-foot .cm-content').click(); await page.keyboard.type('/sea'); await page.getByRole('option', { name: /season quick_add/ }).first().waitFor(); } },
  { id: 'chat-pinned', to: `${CREW}/regatta`, then: async (page) => { await page.getByRole('button', { name: 'About' }).click(); await page.getByText('Pinned', { exact: true }).waitFor(); } },
  { id: 'chats', to: '/apps/chat' },
  { id: 'chats-open', to: '/apps/chat/harbor' },
  { id: 'chats-direct', to: '/apps/chat/d-dana' },
  { id: 'chats-group', to: '/apps/chat/d-three' },
  { id: 'chats-gone', to: '/apps/chat/nothing-here' },
  { id: 'chats-only', to: '/?only=chat' },
  { id: 'chats-write', to: '/apps/chat', then: async (page) => { await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New message' }).click(); await page.getByRole('option', { name: 'Dana' }).click(); } },
  { id: 'chats-menu', to: '/apps/chat?me=dana', then: async (page) => { await page.getByRole('row', { name: 'weather' }).getByRole('button', { name: /^More/ }).click(); await page.locator('[role=menu]').waitFor(); } },
  { id: 'chats-new', to: '/apps/chat', then: async (page) => { await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New channel' }).click(); await page.getByRole('dialog').waitFor(); } },
  ...['chat', 'calendar', 'mail', 'notes', 'code', 'tables', 'vaults'].map((one) => ({ id: `alone-${one}`, to: `/?only=${one}&told` })),
  { id: 'alone-bell', to: '/notices?only=chat&told' },
  { id: 'alone-bell-empty', to: '/notices?only=mail' },
  { id: 'alone-search', to: '/search?q=harbor&only=calendar' },
  { id: 'alone-search-nothing', to: '/search?q=dusk&only=calendar' },
  { id: 'alone-search-start', to: '/search?only=chat' },
  { id: 'alone-everywhere', to: '/search?q=harbor&everywhere&only=chat' },
  { id: 'alone-offline', to: '/?only=chat&plug=off', then: async (page) => { await page.getByText(/^Offline|No connection/).first().waitFor(); } },
  { id: 'alone-empty', to: '/?only=calendar&events=none' },
  { id: 'alone-person', to: '/?only=chat', then: async (page, isPhone) => { if (!isPhone) return; await page.locator('.nb-corner').getByRole('button', { name: 'Sam' }).click(); await page.locator('[role=menu]').waitFor(); } },
  { id: 'notices', to: '/notices' },
  { id: 'notices-quiet', to: '/notices', then: async (page) => { await page.getByRole('button', { name: 'What you hear about' }).click(); } },
  { id: 'sign-in', to: '/at?out' },
  { id: 'sign-in-invitation', to: '/invite/welcome' },
  { id: 'sign-in-old', to: '/invite/old' },
  { id: 'sign-in-app', to: '/?out&number' },
  { id: 'sign-in-scan', to: '/?out', then: async (page) => { await page.getByRole('button', { name: 'Use a phone that is signed in' }).click(); } },
  { id: 'sign-in-demo', to: '/?out&made-up' },
  { id: 'sign-in-first', to: '/?first' },
  { id: 'sign-in-organization', to: '/invite/welcome?first' },
  { id: 'sign-in-codes', to: '/invite/welcome', then: async (page) => { await page.getByRole('button', { name: 'Make a passkey' }).click(); } },
  { id: 'let-in', to: '/let-in?code=K7QF-93MD' },
  { id: 'user-invite', to: '/at/avatars?me=dana', then: async (page) => {
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await page.getByRole('menuitem', { name: 'Avatar' }).click();
  } },
  { id: 'user-made', to: '/at/avatars?me=dana', then: async (page) => {
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await page.getByRole('menuitem', { name: 'Avatar' }).click();
    await page.getByRole('textbox', { name: 'Name' }).fill('Mika Holm');
    await page.getByRole('button', { name: 'Make it' }).click();
    await page.getByText(/\/mcp$/).waitFor();
  } },
  { id: 'form', to: `${FORM}` },
  { id: 'form-questions', to: `${FORM}?show=questions` },
  { id: 'form-fill', to: `${FORM}?show=fill`, then: async (page) => { await page.getByText('Yes', { exact: true }).click(); } },
  { id: 'form-answer', to: `${FORM}?on=answer/a1` },
  { id: 'form-closed', to: '/at/projects/boathouse/lend%20a%20boat?show=fill' },
  { id: 'domain', to: '/at/tidewater.example' },
  { id: 'domain-setup', to: '/at/projects/plover.example?show=setup' },
  { id: 'domain-in-use', to: '/at/tidewater.example?show=setup' },
  { id: 'domain-details', to: '/at/tidewater.example?show=details' },
  { id: 'domain-details-none', to: '/at/projects/plover.example?show=details' },
  { id: 'domain-empty', to: '/at/projects/plover.example' },
  { id: 'domain-copy', to: '/at/projects/harbor.example' },
  { id: 'domain-reads', to: '/at/tidewater.example?me=lee' },
  { id: 'domain-offline', to: '/at/tidewater.example?plug=off' },
  { id: 'domain-loading', to: '/at/tidewater.example?slow' },
  { id: 'domain-add', to: '/at/tidewater.example', then: async (page) => {
    await page.getByRole('button', { name: 'Add a record' }).click();
    await page.getByRole('dialog').getByLabel('Name', { exact: true }).fill('cellar');
    await page.getByRole('dialog').getByLabel('Address').fill('192.168.4.9');
    await page.getByRole('dialog').getByText('only works inside').waitFor();
  } },
  { id: 'domain-second', to: '/at/projects/plover.example?show=setup', then: async (page) => {
    await page.getByRole('button', { name: 'Use a second server' }).click();
    await page.getByRole('dialog').getByLabel('Address of the other server').fill('198.51.100.7');
    await page.getByRole('dialog').getByRole('button', { name: 'Go on' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Done' }).waitFor();
  } },
  { id: 'domain-mail', to: '/at/tidewater.example?show=mail' },
  { id: 'domain-mail-none', to: '/at/projects/plover.example?show=mail' },
  { id: 'domain-mail-reads', to: '/at/tidewater.example?show=mail&me=lee' },
  { id: 'domain-mail-offline', to: '/at/tidewater.example?show=mail&plug=off' },
  { id: 'domain-mail-loading', to: '/at/tidewater.example?show=mail&slow' },
  { id: 'domain-mail-out', to: '/at/tidewater.example?show=mail&me=dana', then: async (page) => { await page.getByRole('button', { name: 'Change', exact: true }).last().click(); await page.getByRole('dialog').getByText('Through another mail server').click(); } },
  { id: 'domain-mail-new', to: '/at/projects/plover.example?show=mail', then: async (page) => {
    await page.getByRole('button', { name: 'Add an address' }).click();
    await page.getByRole('dialog').getByLabel('Address', { exact: true }).fill('hello');
    await page.getByRole('dialog').getByRole('button', { name: 'Add the address' }).click();
    await page.getByRole('dialog').waitFor({ state: 'detached' });
    await page.getByRole('button', { name: 'Add the 5 missing records' }).waitFor();
  } },
  { id: 'domain-new', to: '/at/projects', then: async (page) => { await page.getByRole('button', { name: 'Add', exact: true }).click(); await page.getByRole('menuitem', { name: 'Domain' }).click(); await page.getByRole('dialog').waitFor(); } },
  { id: 'automation', to: AUTOMATION, then: written },
  { id: 'automation-run', to: AUTOMATION, then: async (page, phone) => { await written(page, phone); await page.getByRole('button', { name: /^Did not work/ }).click(); await page.waitForTimeout(300); } },
  { id: 'automation-start', to: AUTOMATION, then: async (page, phone) => { await written(page, phone); await page.getByRole('button', { name: 'What starts it' }).click(); await page.getByRole('dialog').waitFor(); } },
  { id: 'automation-step', to: AUTOMATION, then: async (page, phone) => { await written(page, phone); await page.getByRole('button', { name: 'More for Write down a task' }).click(); await page.getByRole('menuitem', { name: 'Change' }).click(); await page.getByRole('dialog').waitFor(); } },
  { id: 'automation-try', to: AUTOMATION, then: async (page, phone) => { await written(page, phone); await page.getByRole('button', { name: 'Try it' }).click(); await page.getByText('Two books are due').click(); await page.getByText('This is what would happen').waitFor(); } },
  { id: 'automation-empty', to: `${AUTOMATION.replace('letters%20to%20tasks', 'new%20automation')}` },
  { id: 'table', to: TABLE, then: ready },
  { id: 'table-groups', to: `${TABLE}?view=by_status`, then: ready },
  { id: 'table-filtered', to: `${TABLE}?view=open`, then: ready },
  { id: 'table-filter', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    await page.locator('.tb-views .nb-act').click();
    await page.getByRole('menuitem', { name: 'Filter' }).click();
    await page.getByRole('dialog').getByRole('button', { name: /^Column/ }).click();
    await page.getByRole('option', { name: 'Status' }).click();
    await page.getByRole('dialog').getByRole('button', { name: /^Question/ }).click();
    await page.getByRole('option', { name: 'is one of' }).click();
  } },
  { id: 'table-column', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = el.scrollWidth; });
    await page.getByRole('button', { name: 'Add a column' }).click();
    await page.getByRole('dialog').getByRole('button', { name: /^Type/ }).click();
    await page.getByRole('option', { name: /^Sum over rows/ }).click();
  } },
  { id: 'table-rules', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    await page.locator('.tb-views .nb-act').click();
    await page.getByRole('menuitem', { name: 'Rules' }).click();
    await page.getByRole('list', { name: 'Rules' }).waitFor();
  } },
  { id: 'table-rule', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    await page.locator('.tb-views .nb-act').click();
    await page.getByRole('menuitem', { name: 'Rules' }).click();
    await page.getByRole('button', { name: 'Add a rule' }).click();
    await page.getByRole('button', { name: 'Add the rule' }).waitFor();
  } },
  { id: 'table-choices', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    const head = page.getByRole('columnheader', { name: 'Status', exact: true });
    if (phone) await head.getByRole('button').tap(); else await head.click();
    await page.getByRole('menuitem', { name: 'Choices' }).click();
    await page.getByRole('list', { name: 'Choices' }).waitFor();
  } },
  { id: 'table-for-all', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    const head = page.getByRole('columnheader', { name: 'Status', exact: true });
    if (phone) await head.getByRole('button').tap(); else await head.click();
    await page.getByRole('menuitem', { name: 'Sort downward' }).click();
    await page.getByText('for everybody.').waitFor();
  } },
  { id: 'table-calendar', to: `${TABLE}?view=month`, then: async (page) => { await page.locator('.tb-chip').first().waitFor(); } },
  { id: 'table-timeline', to: `${TABLE}?view=time`, then: async (page) => { await page.locator('.tb-bar-of').first().waitFor(); } },
  { id: 'table-gallery', to: `${TABLE}?view=gallery` },
  { id: 'table-form', to: `${TABLE}?view=ask`, then: async (page) => { await page.getByRole('button', { name: 'Send' }).waitFor(); } },
  { id: 'tables-app', to: '/apps/tables', then: async (page) => { await page.getByRole('list', { name: 'Tables' }).waitFor(); await page.waitForTimeout(300); } },
  { id: 'tables-new', to: '/apps/tables', then: async (page) => { await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New table' }).click(); await page.getByRole('dialog').waitFor(); } },
  { id: 'tables-task', to: '/apps/tables?new', then: async (page) => { await page.getByRole('dialog').getByRole('textbox').fill('Buy lamp oil tomorrow @sam'); } },
  { id: 'table-list', to: `${TABLE}?view=list`, then: async (page) => { await page.locator('.tb-line-of').first().waitFor(); } },
  { id: 'table-board', to: `${TABLE}?view=board`, then: async (page) => { await page.locator('.nb-card').first().waitFor(); } },
  { id: 'table-board-row', to: `${TABLE}?view=board&row=t1`, then: async (page) => { await page.locator('.tb-one').waitFor(); } },
  { id: 'table-row', to: `${TABLE}?row=t3`, then: async (page) => { await page.locator('.tb-one').waitFor(); } },
  { id: 'table-row-gone', to: `${TABLE}?row=nothing`, then: async (page) => { await page.getByText('This row is gone').waitFor(); } },
  { id: 'table-row-page', to: `${TABLE}?on=row/t1`, then: async (page) => { await page.locator('.tb-one').waitFor(); } },
  { id: 'table-right', to: TABLE, then: async (page, phone) => { await ready(page, phone); await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = 640; }); } },
  { id: 'table-block', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    if (phone) return;
    await page.locator('.tb-row').nth(1).locator('[aria-colindex="2"]').click();
    for (const key of ['Shift+ArrowDown', 'Shift+ArrowDown', 'Shift+ArrowRight', 'Shift+ArrowRight']) await page.keyboard.press(key);
  } },
  { id: 'table-status', to: TABLE, then: typeIn(2, 'Enter') },
  { id: 'table-day', to: TABLE, then: typeIn(4, 'tomorrow') },
  { id: 'table-quick', to: TABLE, then: async (page) => { await page.getByRole('textbox', { name: 'Add a row' }).fill('Call Noor tomorrow @dana !high #boats'); } },
  { id: 'table-search', to: TABLE, then: async (page, phone) => { await ready(page, phone); await page.getByRole('button', { name: 'Search', exact: true }).click(); await page.getByRole('searchbox').fill('the'); await page.waitForTimeout(400); } },
  { id: 'table-new', to: '/at/projects/boathouse/new%20table' },
  { id: 'table-loading', to: `${TABLE}?slow` },
  { id: 'table-read', to: `${TABLE}?me=claude`, then: ready },
  { id: 'table-offline', to: TABLE, then: async (page, phone) => {
    await ready(page, phone);
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').waitFor();
  } },
  { id: 'mail', to: '/apps/mail' },
  { id: 'mail-letter', to: '/apps/mail/inbox/support/t1' },
  { id: 'mail-files', to: '/apps/mail/inbox/support/t2', then: async (page) => { await page.getByText('Hi, something went wrong').last().click(); await page.getByText('booking 1.pdf').waitFor(); } },
  { id: 'mail-invite', to: '/apps/mail/inbox/support/t6' },
  { id: 'mail-html', to: '/apps/mail/inbox/support/t5' },
  { id: 'mail-warning', to: '/apps/mail/spam/support/t7' },
  { id: 'mail-reply', to: '/apps/mail/inbox/support/t1', then: async (page) => { await page.getByRole('button', { name: 'Reply' }).last().click(); await page.locator('.nb-write').waitFor(); } },
  { id: 'mail-write', to: '/apps/mail', then: async (page) => { await page.getByRole('button', { name: 'Write' }).first().click(); await page.locator('.nb-write').waitFor(); } },
  { id: 'mail-search', to: '/apps/mail', then: async (page) => { await page.getByRole('searchbox', { name: 'Search mail' }).fill('mika'); await page.waitForTimeout(500); } },
  { id: 'mail-out', to: '/apps/mail/out' },
  { id: 'mail-empty', to: '/apps/mail/trash' },
  { id: 'mail-loading', to: '/apps/mail?slow' },
  { id: 'mail-settings', to: '/apps/mail/settings?open=node:support' },
  { id: 'mail-brought', to: '/apps/mail/archive/old-mail/v1?old&open=node:old-mail' },
  { id: 'mail-brought-settings', to: '/apps/mail/settings?old&open=node:old-mail' },
  { id: 'mail-new-inbox', to: '/apps/mail/settings', then: async (page) => { await page.getByRole('button', { name: 'Make another inbox' }).click(); await page.getByRole('dialog').getByText('@tidewater.example').first().waitFor(); } },
  { id: 'mail-own', to: '/apps/mail/inbox/own-mail/v1?own' },
  { id: 'mail-own-spam', to: '/apps/mail/spam/own-mail/v2?own' },
  { id: 'mail-own-settings', to: '/apps/mail/settings?own&open=node:own-mail' },
  { id: 'mail-read', to: '/apps/mail/inbox/sams-mail/u1?me=lee' },
  { id: 'mail-none', to: '/apps/mail?me=claude' },
  { id: 'mail-offline', to: '/apps/mail', then: async (page) => {
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').waitFor();
  } },
  { id: 'lost', to: '/at/projects/nowhere' },
  { id: 'notes', to: '/apps/notes' },
  { id: 'vaults', to: '/apps/vaults' },
  { id: 'vaults-open', to: '/apps/vaults?proven' },
  { id: 'notes-one', to: '/apps/notes/ropes' },
  { id: 'notes-journal', to: '/apps/notes/day', then: async (page) => {
    const tab = page.getByRole('tab', { name: 'Journal' });
    if (await tab.count()) await tab.click();
  } },
  { id: 'notes-write', to: '/apps/notes', then: async (page) => {
    await page.getByRole('button', { name: 'Write something down' }).click();
    await page.getByRole('dialog').getByRole('textbox').fill('The lamp at the end of the jetty is out');
  } },
  { id: 'notes-linked', to: '/node/ropes' },
  { id: 'notes-offline', to: '/apps/notes', then: async (page) => {
    await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
    await page.getByText('No connection.').first().waitFor();
  } },
  // Colors that somebody chose, and where they choose them.
  { id: 'backups', to: '/settings?me=dana', then: async (page) => {
    const key = page.getByRole('heading', { name: 'The key', exact: true });
    await key.waitFor();
    await key.scrollIntoViewIfNeeded();
    await page.getByText('Not encrypted are').scrollIntoViewIfNeeded();
  } },
  { id: 'backups-places', to: '/settings?me=dana', then: async (page) => {
    await page.getByRole('button', { name: 'Add a place' }).scrollIntoViewIfNeeded();
  } },
  { id: 'backups-add', to: '/settings?me=dana', then: async (page) => {
    await page.getByRole('button', { name: 'Add a place' }).click();
    await page.getByRole('dialog').getByText('Everything is encrypted before it leaves').waitFor();
  } },
  { id: 'colors-own', to: '/at/avatars/dana?me=dana', then: async (page, phone) => {
    if (phone) await page.getByRole('button', { name: 'Avatar', exact: true }).tap();
    await page.getByRole('group', { name: 'Background' }).scrollIntoViewIfNeeded();
  } },
  { id: 'colors-default', to: '/settings?me=dana', then: async (page) => {
    await choosing({ 'colors/accent': { hue: 262, saturation: 70 } }, 'set_defaults')(page, false);
    await page.getByRole('group', { name: 'Background' }).scrollIntoViewIfNeeded();
  } },
  { id: 'direct-for-all', to: '/settings?me=dana', then: async (page) => {
    await page.getByRole('switch', { name: 'Pass files directly' }).scrollIntoViewIfNeeded();
  } },
  { id: 'colors-blue', to: '/at/projects/api', then: choosing({ 'colors/accent': { hue: 262, saturation: 80 }, 'colors/surface': { hue: 250, saturation: 70 } }) },
  { id: 'colors-warm', to: '/apps/calendar', then: choosing({ 'colors/accent': { hue: 45, saturation: 80 }, 'colors/surface': { hue: 60, saturation: 100 } }) },
  { id: 'colors-contrast', to: '/at/projects/api', then: async (page, phone) => {
    await choosing({ 'colors/contrast': true, 'colors/accent': { hue: 145, saturation: 80 } })(page, phone);
    if (phone) await page.locator(row('contracts')).getByRole('button', { name: 'More' }).tap();
    else await page.locator(row('contracts')).click({ button: 'right', position: { x: 90, y: 20 } });
    await page.locator('[role=menu]').waitFor();
  } },
  { id: 'colors-contrast-page', to: '/at/projects/api/launch%20brief.md', then: choosing({ 'colors/contrast': true }) },
  // What somebody pinned and where they were, and what an account can open.
  { id: 'side', to: '/at/projects/api', then: async (page, phone) => {
    await choosing({ 'pins/launch': 1, 'pins/budget': 2, 'pins/scans': 3 })(page, phone);
    if (!phone) await page.locator('.nb-side').getByRole('link', { name: 'budget.md' }).hover();
  } },
  { id: 'side-more', to: '/at/projects/api', then: async (page, phone) => {
    if (phone) return;
    await page.locator('.nb-side').getByRole('button', { name: 'Show more' }).click();
  } },
  { id: 'access-own', to: '/at/avatars/dana?me=dana' },
  { id: 'access-unfolded', to: '/at/avatars/claude?me=dana', then: async (page) => {
    await page.getByRole('list', { name: 'What Claude can open' }).getByRole('button', { name: /^api/ }).click();
    await page.waitForTimeout(400);
  } },
  { id: 'access-person', to: '/at/avatars/lee?me=dana' },
  { id: 'access-ai', to: '/at/avatars/sam?through=editor' },
];
