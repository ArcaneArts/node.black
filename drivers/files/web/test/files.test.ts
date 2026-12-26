import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cardOf } from '../src/contact.ts';
import { linksOf } from '../src/pdf-links.ts';
import { placeOf } from '../src/places.ts';
import { columnsIn, columnsOf, HIGH, lettersOf, rowsIn, scrollFor, sheetOf } from '../src/sheet.ts';
import { aboutOf, codecOf } from '../src/plays.ts';
import { cannotDraw, draws, isOurs, smallOf, whatIs, writtenAs } from '../src/what.ts';

test('a name says what a file is, whatever its letters', () => {
  assert.deepEqual(['a.PNG', 'launch brief.md', 'x.tar.gz', 'Makefile', '.gitignore', 'notes', 'main.rs', 'png', 'song.flac', 'lease 2026.pdf', 'Offer.DOCX', 'costs.xlsx', 'letter.eml', 'index.html', 'default.nix', 'Inter.woff2', 'sails.zip', 'note.rtf', 'old.mbox', 'us.vcf'].map(whatIs), ['picture', 'page', 'archive', 'code', 'code', 'other', 'code', 'other', 'sound', 'pdf', 'reading', 'grid', 'reading', 'web', 'code', 'font', 'archive', 'rich', 'mailbox', 'people']);
  assert.deepEqual(['a.csv', 'a.HTML', 'tides.ipynb', 'costs.xlsx', 'csv'].map(writtenAs), ['plain', 'code', 'code', undefined, undefined]);
});

test('a list asks for small pictures, and only where there are any', () => {
  const asked = (name: string, rev: number | null = 3) => smallOf({ name, rev }, ({ below = 'all of it' } = {}) => below);
  assert.deepEqual(['a.JPG', 'b.png', 'map.svg', 'c.avif', 'from a phone.heic', 'raw.CR3', 'plan.md', 'png'].map(asked), ['small.jpg', 'small.jpg', 'all of it', 'all of it', 'small.jpg', 'small.jpg', undefined, undefined]);
  // In a repository, which has no small copies.
  assert.deepEqual([asked('a.png', null), asked('a.heic', null)], ['all of it', undefined]);
});

test('a column is named like in every other program, and is as wide as it needs', () => {
  assert.deepEqual([0, 25, 26, 51, 52, 701, 702].map(lettersOf), ['A', 'Z', 'AA', 'AZ', 'BA', 'ZZ', 'AAA']);
  const sheet = sheetOf(JSON.stringify({ sheets: [], head: true, columns: 3, total: 3, cut: false, rows: [['Boat', 'Price', 'Note'], ['Tern', '€ 1,204.50', 'x'.repeat(900)], ['Gull', '(12)']] }));
  const columns = columnsOf(sheet!);
  assert.deepEqual(columns.map((one) => [one.name, one.numbers]), [['Boat', false], ['Price', true], ['Note', false]]);
  assert.deepEqual(columns.map((one) => one.width), [64, 111, 340]);
  assert.deepEqual([columnsIn(columns, 0, 100), columnsIn(columns, 70, 100), columnsIn(columns, 9000, 90)], [[0, 2], [1, 2], [0, 0]]);
  assert.equal(sheetOf('no table'), undefined);
});

test('both ends of a table can be reached, however long it is', () => {
  for (const count of [3, 1000, 5_000_000]) {
    const { height } = rowsIn(count, 0, 600);
    const start = rowsIn(count, 0, 600);
    const end = rowsIn(count, Math.max(0, height - 600), 600);
    assert.deepEqual([start.first, start.top, end.end], [0, 0, count]);
    // The last row ends where the height ends.
    assert.ok(Math.abs(end.top + (end.end - end.first) * HIGH - height) < 1, `${count}`);
    // Going to a row brings it into view, and one in view moves nothing.
    for (const row of [0, Math.floor(count / 2), count - 1]) {
      const at = scrollFor(count, row, 0, 600);
      const seen = rowsIn(count, at, 600);
      assert.ok(seen.first <= row && row < seen.end, `${row} of ${count}`);
      assert.ok(Math.abs(scrollFor(count, row, at, 600) - at) < 1);
    }
  }
});

test('a list asks for small pictures, and only where there are any', () => {
  const asked = (name: string, rev: number | null = 3) => smallOf({ name, rev }, ({ below = 'all of it' } = {}) => below);
  assert.deepEqual(['a.JPG', 'b.png', 'map.svg', 'c.avif', 'from a phone.heic', 'raw.CR3', 'plan.md', 'png'].map(asked), ['small.jpg', 'small.jpg', 'all of it', 'all of it', 'small.jpg', 'small.jpg', undefined, undefined]);
  // In a repository, which has no small copies.
  assert.deepEqual([asked('a.png', null), asked('a.heic', null)], ['all of it', undefined]);
});

test('a place that another program wrote is left alone unless it makes sense', () => {
  assert.deepEqual(placeOf({ place: { x: 0.5, y: 1 } }), { x: 0.5, y: 1 });
  assert.deepEqual(placeOf({ place: { quote: 'about 140', line: 'x' } }), { quote: 'about 140', line: 'x' });
  for (const place of [null, 'here', { x: 3, y: 0 }, { x: 0.1 }, { page: 4 }, { x: Number.NaN, y: 0 }]) assert.equal(placeOf({ place }), null);
});

test('a PDF leads to the web and to its own pages, and to nothing else', async () => {
  const marks = [
    { subtype: 'Link', url: 'https://harbor.example/', rect: [10, 20, 110, 40] },
    { subtype: 'Link', url: 'javascript:alert(1)', rect: [0, 0, 1, 1] },
    { subtype: 'Link', url: 'file:///etc/passwd', rect: [0, 0, 1, 1] },
    { subtype: 'Link', dest: 'costs', rect: [10, 50, 60, 60] },
    { subtype: 'Link', dest: [{ num: 9, gen: 0 }, { name: 'XYZ' }], rect: [0, 0, 1, 1] },
    { subtype: 'Link', dest: 'gone', rect: [0, 0, 1, 1] },
    { subtype: 'Text', url: 'https://harbor.example/', rect: [0, 0, 1, 1] },
  ];
  // A page 100 high, which counts from the bottom.
  const page = { getAnnotations: async () => marks, getViewport: () => ({ convertToViewportPoint: (x: number, y: number) => [x, 100 - y] }) };
  const file = { getDestination: async (name: string) => (name === 'costs' ? [2] : null), getPageIndex: async () => { throw new Error('no such page'); } };
  assert.deepEqual(await linksOf(file as never, page as never), [
    { left: 10, top: 60, width: 100, height: 20, to: 'https://harbor.example/' },
    { left: 10, top: 40, width: 50, height: 10, to: { page: 3 } },
  ]);
});

test('a card says who somebody is, and only real addresses are links', () => {
  const nobody = { name: '', nickname: null, organization: [], title: null, emails: [], phones: [], links: [], addresses: [], birthday: null, note: null };
  assert.deepEqual(cardOf(nobody), { name: 'No name', does: undefined, facts: [] });
  const card = cardOf({
    ...nobody, name: 'Orla Kell', title: 'Bronze', organization: ['Kell and Daughters'],
    emails: [{ label: 'work', value: 'orla@kell.example' }, { label: 'work', value: 'x](https://eve.test) @ y' }],
    links: [{ label: '', value: 'javascript:alert(1)' }, { label: '', value: 'https://kell.example/a' }],
    birthday: { year: null, month: 4, day: 12 },
  });
  assert.equal(card.does, 'Bronze, Kell and Daughters');
  assert.deepEqual(card.facts.map(({ name, link }) => [name, link]), [
    ['Mail, work', '[orla@kell.example](mailto:orla@kell.example)'], ['Mail, work 2', undefined], ['Web', undefined], ['Web 2', '[https://kell.example/a](https://kell.example/a)'], ['Birthday', undefined],
  ]);
  assert.equal(card.facts.at(-1)?.value, '12 April');
  assert.equal(cardOf({ ...nobody, name: 'Harbor Office', organization: ['Harbor Office'] }).does, undefined);
});

test('the path to something in an archive says no word of ours', () => {
  const said = (path: string) => path.split('/').filter((_, i, all) => !isOurs(all, i)).join('/');
  assert.equal(said('inside/a/b.txt'), 'a/b.txt');
  assert.equal(said('inside/old.tar.gz/inside/x/inside/c.log.gz/inside/c.log'), 'old.tar.gz/x/inside/c.log.gz/c.log');
  assert.equal(said('mails/12.eml/parts/3-a.zip/inside/parts'), '12.eml/3-a.zip/parts');
});

test('what a browser cannot draw is known once it was tried', () => {
  assert.deepEqual(['a.PNG', 'a.dng', 'a.heic'].map(draws), [true, false, undefined]);
  cannotDraw('another.HEIC');
  assert.equal(draws('a.heic'), false);
});

test('a film that does not play says what it is and where it would', () => {
  const said = (name: string, media: object | undefined, sound = false) => codecOf(name, sound, media && aboutOf(JSON.stringify({ media, copies: true })));
  assert.equal(said('a.mov', { picture: 'hvc1', sound: 'mp4a' }).name, 'HEVC');
  assert.match(said('a.mkv', { picture: 'mpegh/iso/hevc' }).where, /^Safari does/);
  assert.equal(said('a.AVI', { picture: 'xvid' }).name, 'Xvid');
  assert.equal(said('a.wmv', undefined).name, 'Windows Media');
  assert.equal(said('a.m4a', { sound: 'alac' }, true).name, 'Apple Lossless');
  assert.equal(said('a.mp4', { picture: 'avc1' }).name, 'this film');
  assert.equal(aboutOf('no'), undefined);
});

test('a name says that a file has variables in it', () => {
  assert.deepEqual(['.env', '.env.local', '.ENV.production.local', 'prod.env', '.env.example'].map(whatIs), ['env', 'env', 'env', 'env', 'env']);
  assert.deepEqual(['env', '.env.ts', '.envrc', 'env.md', '.environment'].map(whatIs), ['other', 'code', 'other', 'page', 'other']);
});
