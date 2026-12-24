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

/** The same cases, with the same names, as the drafts had, so each picture can
 * be put beside the one it came from. */
export const CASES: readonly Case[] = [
  { id: 'tree', to: '/at', then: open('projects', 'api', 'users') },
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
  { id: 'share-folder', to: '/at/projects/api?share=node:api' },
  { id: 'share-change', to: '/at/projects/api?share=node:api', then: async (page) => { await page.getByRole('dialog').getByRole('button', { name: /Claude/ }).click(); } },
  { id: 'share-add', to: '/at/projects/boathouse?share=node:boathouse', then: async (page) => { await page.getByRole('searchbox', { name: 'Add or find someone' }).fill('cl'); } },
  { id: 'share-avatar', to: '/at/projects/boathouse?share=node:boathouse', then: async (page) => { await page.getByRole('searchbox', { name: 'Add or find someone' }).fill('cl'); await page.getByRole('dialog').getByRole('button', { name: /Claude/ }).click(); } },
  { id: 'share-own-list', to: '/at/projects/api?share=node:contracts' },
  { id: 'share-read', to: '/at/projects/boathouse?share=node:boathouse&me=lee' },
  { id: 'share-no-access', to: '/at?share=node:legal' },
  { id: 'share-alone', to: '/at/users/sam?share=node:sam' },
  { id: 'app-example', to: '/apps/example-calendar' },
  { id: 'lost', to: '/at/projects/nowhere' },
];
