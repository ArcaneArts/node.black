import { type Bench, type Check, goTo, must, paste, press, same, seen, text } from './try.ts';

const MOD = 'ControlOrMeta';
/** Files in several styles, to open and change one word in. */
const ODD = [
  '# T\r\n\r\na *b*\r\n- c\n\n\n\n\nend', 'Title\n===\n\n* a\n+ b\n1) c\n\n\n---\n***\n', '\n\n  text  \nmore\t\n\n\n', '- a\n\n\n  - b\n\t- c\n\n10. x\n10. y', '> a\nlazy\n>b\n\n>> c',
  '|a|b\n|-|:-:|\n|c\n| d | e | f |\n', '```\nopen\n\n# not a title', '~~~ js\n~~~\n\n    code\n\tcode\n', '<div>\n*x*\n</div>\n\n<!-- a\n\nb -->\n', '[a]: /b "c"\n[^1]: d\n    e\n\n[a] [^1] ![x][a]',
  '---\na: 1\n---\n# T', '\\*a\\* &amp; &copy; <b>x</b> `` a`b ``', '__a__ _b_ ***c*** **d*e*f**', 'a  \nb\\\nc', 'tab\there\u00a0and \u200bhere', '- [ ] a\n- [X] b\n  - [x] c', '#no\n#\n# \n####### x', '***\n---\n___',
];

export const PAGE_CHECKS: Check[] = [
  {
    name: 'page: writing with the bar never shows a mark',
    at: 'empty',
    async run(page) {
      const clean = async () => must(!/[*#`~]|\[ \]|^- /m.test(await seen(page)), `a mark is showing: ${JSON.stringify(await seen(page))}`);
      const tool = (name: string) => page.getByRole('button', { name, exact: true }).click();
      await page.locator('.cm-content').click();
      await page.getByRole('button', { name: 'Text' }).click();
      await page.getByRole('menuitem', { name: 'Title' }).click();
      await page.keyboard.type('Launch');
      await clean();
      await press(page, 'Enter');
      await page.keyboard.type('We open ');
      await tool('Bold');
      await page.keyboard.type('very soon');
      await clean();
      await tool('Italic');
      await page.keyboard.type(' indeed');
      await clean();
      await tool('Bold');
      await tool('Italic');
      await page.keyboard.type('. Bring');
      await press(page, 'Enter');
      await tool('Checklist');
      await page.keyboard.type('ropes');
      await press(page, 'Enter');
      await page.keyboard.type('oars');
      await clean();
      await press(page, 'Enter', 'Enter');
      await tool('Quote');
      await page.keyboard.type('Said Sam');
      await clean();
      same(await text(page), '# Launch\n\nWe open **very soon *indeed***. Bring\n\n- [ ] ropes\n- [ ] oars\n\n> Said Sam');
      for (let i = 0; i < 3; i++) await press(page, 'Shift+ArrowLeft');
      await tool('Strike through');
      same((await text(page)).split('\n').at(-1), '> Said ~~Sam~~');
      await clean();
    },
  },
  {
    name: 'page: writing in Markdown gives what it says',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('# Title\nSome **bold**, *thin* and `code`.\n- one\ntwo\n\n1. first\nsecond\n\n> quoted\n\n[ ] not a box\n');
      await page.keyboard.type('```js\nconst a = 1;');
      same(await text(page), '# Title\n\nSome **bold**, *thin* and `code`.\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n\n[ ] not a box\n\n```js\nconst a = 1;\n```');
      must(!/[*#`]/.test(await seen(page)), 'a mark is showing');
      same(await page.locator('.ed-pick').inputValue(), 'js');
    },
  },
  {
    name: 'page: every press of an arrow moves the cursor',
    at: 'empty',
    async run(page) {
      await page.evaluate(() => (window as unknown as Bench).editor.replace('ab **cd** *e***f** [gh](/i) \\*j &amp; `k` l'));
      await page.evaluate(() => (window as unknown as Bench).editor.goTo(1));
      const place = () => page.evaluate(() => {
        const { view } = (window as unknown as Bench).editor;
        const { head, assoc } = view.state.selection.main;
        return { x: Math.round((view.coordsAtPos(head, assoc < 0 ? -1 : 1)?.left ?? 0) * 10), at: head };
      });
      const words = 'ab cd ef gh *j & k l';
      const there: number[] = [(await place()).x];
      // Both edges of code are a place of their own.
      for (let i = 0; i < words.length + 2; i++) {
        await press(page, 'ArrowRight');
        there.push((await place()).x);
      }
      must(there.every((x, i) => i === 0 || x > (there[i - 1] ?? 0)), `went ${there.join(' ')}`);
      const end = await place();
      await press(page, 'ArrowRight');
      same(await place(), end, 'past the end');
      const back: number[] = [end.x];
      for (let i = 0; i < words.length + 2; i++) {
        await press(page, 'ArrowLeft');
        back.push((await place()).x);
      }
      must(back.every((x, i) => i === 0 || x < (back[i - 1] ?? 0)), `came back ${back.join(' ')}`);
    },
  },
  {
    name: 'page: up and down stay in their column and skip what is hidden',
    at: 'empty',
    async run(page) {
      await page.evaluate(() => (window as unknown as Bench).editor.replace('first line here\n\n## Second line\n\n- third line here\n\n---\n\nlast line here'));
      await goTo(page, 'first li');
      const line = () => page.evaluate(() => {
        const { state } = (window as unknown as Bench).editor.view;
        return state.doc.lineAt(state.selection.main.head).number;
      });
      const went: number[] = [];
      for (let i = 0; i < 3; i++) {
        await press(page, 'ArrowDown');
        went.push(await line());
      }
      same(went, [3, 5, 9]);
      for (let i = 0; i < 3; i++) await press(page, 'ArrowUp');
      await page.keyboard.type('|');
      same((await text(page)).split('\n')[0], 'first li|ne here');
    },
  },
  {
    name: 'page: Backspace takes one letter at a time through bold and links',
    at: 'empty',
    async run(page) {
      await page.evaluate(() => (window as unknown as Bench).editor.replace('a **bc** [de](/f)'));
      await page.evaluate(() => (window as unknown as Bench).editor.goTo(1));
      await press(page, 'End');
      const all: string[] = [];
      for (let i = 0; i < 7; i++) {
        await press(page, 'Backspace');
        all.push(await text(page));
      }
      same(all, ['a **bc** [d](/f)', 'a **bc** ', 'a **bc**', 'a **b**', 'a ', 'a', '']);
    },
  },
  {
    name: 'page: a box is ticked with a click and nothing else changes',
    at: 'brief',
    async run(page) {
      const before = await text(page);
      await page.getByRole('checkbox').nth(1).click();
      same(await text(page), before.replace('- [ ] Ask', '- [x] Ask'));
      await page.getByRole('checkbox').nth(1).click();
      same(await text(page), before);
    },
  },
  {
    name: 'page: a file for reading cannot be changed',
    at: 'locked',
    async run(page) {
      const before = await text(page);
      await page.locator('.cm-content').click();
      await page.keyboard.type('x');
      await press(page, 'Delete', 'Enter');
      await page.getByRole('checkbox').nth(1).click({ force: true });
      await page.locator('td').first().click();
      await page.keyboard.type('x');
      same(await text(page), before);
      same(await page.locator('.ed-bar').count(), 0, 'bars');
      await page.locator('.ed-link', { hasText: 'the handbook' }).click();
      same(await page.evaluate(() => (window as unknown as Bench).opened), [{ address: 'node:h4ndb' }]);
    },
  },
  {
    name: 'page: a table is edited as a table',
    at: 'brief',
    async run(page) {
      const table = async () => (await text(page)).split('## Prices\n\n')[1]?.split('\n\n```')[0]?.split('\n') ?? [];
      const before = await table();
      await page.locator('td').first().click();
      await press(page, 'End');
      await page.keyboard.type('est');
      same(await table(), ['| Boat  | People | Half a day |', '| :---- | -----: | ---------: |', '| Smallest |      4 |        120 |', '| Big   |      9 |        210 |']);
      await press(page, 'Tab', `${MOD}+a`);
      await page.keyboard.type('a | b');
      await press(page, 'Enter', `${MOD}+a`);
      await page.keyboard.type('12');
      await press(page, 'Tab', 'Tab');
      await page.keyboard.type('new ');
      await press(page, `${MOD}+b`);
      await page.keyboard.type('bold');
      same((await table()).slice(2), ['| Smallest | a \\| b |        120 |', '| Big   |     12 |        210 |', '| new **bold** |        |            |']);
      await page.getByRole('button', { name: 'Rows and columns' }).click();
      await page.getByRole('menuitem', { name: 'Delete the row' }).click();
      same((await table()).length, 4);
      await page.keyboard.type('!');
      for (let i = 0; i < 40; i++) await press(page, `${MOD}+z`);
      same(await table(), before, 'after undoing everything');
      await press(page, 'Escape');
      await page.keyboard.type('under');
      same((await table()).slice(-2), ['', 'under']);
      await press(page, 'ArrowUp');
      await page.keyboard.type('Z');
      same((await table())[3], '| ZBig  |      9 |        210 |');
    },
  },
  {
    name: 'page: a cell is still the place to write after a look at another window',
    at: 'brief',
    async run(page) {
      await page.locator('td').first().click();
      await press(page, 'End');
      await page.keyboard.type('est');
      // What a browser says when the window goes to the back: the focus leaves for
      // nowhere, and the element that had it still has it.
      const stayed = await page.evaluate(() => {
        const had = document.activeElement;
        had?.dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: null }));
        return had === document.activeElement;
      });
      must(stayed, 'the cell was closed');
      await press(page, 'Tab', `${MOD}+a`);
      await page.keyboard.type('5');
      must((await text(page)).includes('| Smallest |      5 |'), await text(page));
      // Pressing beside the table still leaves it.
      await page.locator('.cm-line').first().click();
      same(await page.locator('.ed-cell-on').count(), 0);
    },
  },
  {
    name: 'page: replacing a word everywhere, also in tables, code and bold',
    at: 'empty',
    async run(page) {
      await page.evaluate(() => (window as unknown as Bench).editor.replace('---\nboat: one\n---\n\nA **boat** and [boat](/boat)\n\n| boat | b |\n| ---- | - |\n| c    | boat |\n\n```\nboat\n```'));
      await page.evaluate(() => (window as unknown as Bench).editor.do('find'));
      await page.getByRole('textbox', { name: 'Find' }).fill('boat');
      await page.getByRole('textbox', { name: 'Replace with' }).fill('*raft');
      await page.getByRole('button', { name: 'Replace all of them' }).click();
      const now = await text(page);
      must(now.startsWith('---\n*raft: one\n---\n') && now.includes('| c    | *raft |') && now.includes('```\n*raft\n```') && /A \*\*\\?\*raft\*\* and \[\\?\*raft\]\(\/\*raft\)/.test(now), now);
    },
  },
  {
    name: 'page: cells from a spreadsheet land in cells',
    at: 'brief',
    async run(page) {
      await page.locator('td').nth(3).click();
      await paste(page, { 'text/plain': 'Raft\t2\nCanoe\t3\n' });
      const all = await page.locator('.ed-table tr').evaluateAll((rows) => rows.map((row) => [...row.children].map((cell) => cell.textContent)));
      same(all, [['Boat', 'People', 'Half a day'], ['Small', '4', '120'], ['Raft', '2', '210'], ['Canoe', '3', '']]);
    },
  },
  {
    name: 'page: the slash menu, a mention, a link and a new table',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      // Too fast for any menu to open.
      await page.keyboard.type('/tit\n');
      await page.keyboard.type('Plan\nAsk @da');
      await page.locator('.ed-offers li', { hasText: 'Dana' }).waitFor();
      await press(page, 'Enter');
      // Going on before the search has answered.
      await page.keyboard.type('about [[hand\ntoday.');
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('h4ndb'));
      await page.keyboard.type('\n/tab');
      await page.locator('.ed-offers li', { hasText: 'Table' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('Who');
      same((await text(page)).split('\n').slice(0, 5), ['# Plan', '', 'Ask [@Dana](node:dana) about [Handbook](node:h4ndb) today.', '', '| Who |     |     |']);
      must(!/node:|\]\(/.test(await seen(page)), 'an address is showing');
    },
  },
  {
    name: 'page: a link in the middle of the text leaves the lines below alone',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('one\nlast');
      await goTo(page, 'one');
      await page.keyboard.type(' [[hand');
      await page.locator('.ed-offers li', { hasText: 'Handbook' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('and more');
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('h4ndb'));
      same(await text(page), 'one [Handbook](node:h4ndb) and more\n\nlast');
    },
  },
  {
    name: 'page: a search that finds nothing yet, while somebody types on, is asked again',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.evaluate(async () => {
        const { view } = (window as unknown as Bench).editor;
        const type = (insert: string) => {
          const { head } = view.state.selection.main;
          view.dispatch({ changes: { from: head, insert }, selection: { anchor: head + insert.length }, userEvent: 'input.type' });
        };
        // Three letters are too few to find anything. The rest comes before the answer.
        type('see [[Lig');
        await new Promise((done) => setTimeout(done, 8));
        type('hthouse');
      });
      await page.locator('.ed-offers li', { hasText: 'New page' }).waitFor({ timeout: 5000 });
    },
  },
  {
    name: 'page: a link to something that is made for it, while somebody goes on typing',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('see [[Lighthouse');
      await page.locator('.ed-offers li', { hasText: 'New page' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('and the pier');
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('node:made'));
      same((await text(page)).replace(/ +/g, ' '), 'see [Lighthouse](node:made) and the pier');
    },
  },
  {
    name: 'page: saved as a web page it has everything, and nothing that runs',
    at: 'empty',
    async run(page) {
      const paper = await page.evaluate(() => (window as unknown as { toPaper: (text: string, options: object) => Promise<string> }).toPaper(
        '# T & <b>\n\n![Tasks](node:t4ble)\n\n![Lease](node:l) and [a](node:x) [bad](javascript:alert(1)) <img src=x onerror=alert(1)>\n\n![in](node:pic) ![gone](node:none)\n\n- [x] done\n\n<script>alert(1)</script>\n',
        {
          title: '</title><script>alert(1)</script>',
          link: (address: string) => address.replace('node:', 'https://example.org/'),
          embed: async (address: string) => (address === 'node:t4ble' ? '<table onclick="x()"><tr><td style="color: red; background: url(https://spy.example)">sails<script>alert(1)</script></td><td><a href="javascript:x()">a</a><a href="node:t">row</a><img src="https://spy.example/p.png"></td></tr></table><iframe src="https://spy.example"></iframe>' : null),
          picture: async (address: string) => { if (address !== 'node:pic') throw new Error('not here'); return new Blob(['<svg/>'], { type: 'image/svg+xml' }); },
        },
      ));
      const found = await page.evaluate((html) => {
        const made = new DOMParser().parseFromString(html, 'text/html');
        return {
          title: made.title, head: made.querySelector('h1')?.textContent, links: [...made.querySelectorAll('p a')].map((one) => one.getAttribute('href')), table: made.querySelector('body > table')?.textContent, looks: made.querySelector('td')?.getAttribute('style'), loads: html.includes('spy.example'),
          pictures: [...made.querySelectorAll('img')].map((one) => one.src.slice(0, 19)), scripts: made.querySelectorAll('script, iframe, object').length,
          handlers: [...made.querySelectorAll('*')].flatMap((one) => one.getAttributeNames()).filter((name) => name.startsWith('on')).length, gone: made.body.textContent?.includes('gone'), done: made.querySelectorAll('input[checked]').length,
        };
      }, paper);
      same(found, { title: '</title><script>alert(1)</script>', head: 'T & ', links: ['https://example.org/l', 'https://example.org/x', '', 'https://example.org/none'], table: 'sailsarow', looks: 'color:red', loads: false, pictures: ['data:image/svg+xml;'], scripts: 0, handlers: 0, gone: true, done: 1 });
    },
  },
  {
    name: 'page: something is shown in a paragraph of its own, by name and from the menu',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('See this ![[harbor');
      await page.locator('.ed-offers li', { hasText: 'Harbor calendar' }).waitFor();
      await press(page, 'Enter');
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('node:c4l'));
      same((await text(page)).trimEnd(), 'See this\n\n![Harbor calendar](node:c4l)');
      await page.locator('.bench-card b', { hasText: 'Harbor calendar' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('/show');
      await page.locator('.ed-offers li', { hasText: 'Show something here' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('task');
      await page.locator('.ed-offers li', { hasText: 'Tasks' }).waitFor();
      await press(page, 'Enter');
      await page.locator('.bench-table b').waitFor();
      must(/\(node:c4l\)\n\n!\[Tasks\]\(node:t4ble\)\s*$/.test(await text(page)), await text(page));
    },
  },
  {
    name: 'page: a link that stands alone can become the thing itself',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.evaluate(() => (window as unknown as Bench).editor.replace('[Tasks](node:t4ble)\n\nand [Tasks](node:t4ble) in a line'));
      await page.locator('.ed-link').nth(1).click();
      await page.getByRole('button', { name: 'Remove' }).waitFor();
      same(await page.getByRole('button', { name: 'Show it here' }).count(), 0, 'in a line');
      await page.locator('.ed-link').first().click();
      await page.getByRole('button', { name: 'Show it here' }).click();
      same(await text(page), '![Tasks](node:t4ble)\n\nand [Tasks](node:t4ble) in a line');
      await press(page, `${MOD}+z`);
      same(await text(page), '[Tasks](node:t4ble)\n\nand [Tasks](node:t4ble) in a line', 'after undo');
    },
  },
  {
    name: 'page: what is pressed in a card belongs to the card, and it keeps its room',
    at: 'embeds',
    async run(page) {
      const chosen = () => page.evaluate(() => { const { main } = (window as unknown as Bench).editor.view.state.selection; return [main.from, main.to]; });
      await page.locator('.cm-line', { hasText: 'What is open' }).click();
      const before = await chosen();
      await page.locator('.bench-table input').click();
      must(await page.locator('.bench-table input').isChecked(), 'the box was not ticked');
      same(await chosen(), before, 'the cursor');
      await page.locator('.bench-table b').click();
      const at = (await text(page)).indexOf('![Tasks]');
      same(await chosen(), [at, at + '![Tasks](node:t4ble)'.length], 'by its name');
      // Back from out of sight it has its room at once, and what somebody reads
      // moves only as far as they scroll.
      await page.evaluate(() => document.querySelector('.bench-page')?.scrollTo(0, 100_000));
      await page.waitForFunction(() => !document.querySelector('.bench-table'));
      const seen = await page.evaluate(async () => {
        const { view } = (window as unknown as Bench).editor;
        const box = document.querySelector('.bench-page') as HTMLElement;
        const frames = async (count: number) => { for (let i = 0; i < count; i++) await new Promise((done) => requestAnimationFrame(done)); };
        const middle = box.getBoundingClientRect().top + box.clientHeight / 2;
        let [least, jump, cards] = [Infinity, 0, 0];
        await frames(5);
        while (box.scrollTop > 0) {
          const pos = view.posAtCoords({ x: box.clientWidth / 2, y: middle }, false);
          const before = view.coordsAtPos(pos)?.top ?? 0;
          const step = Math.min(150, box.scrollTop);
          box.scrollBy(0, -step);
          await frames(3);
          const card = document.querySelector('.ed-card');
          if (card) { cards++; least = Math.min(least, card.getBoundingClientRect().height); }
          const after = view.coordsAtPos(pos)?.top;
          if (after !== undefined) jump = Math.max(jump, Math.abs(after - before - step));
        }
        return { least, jump, cards };
      });
      must(seen.cards > 0 && seen.least >= 255 && seen.least < 400, `it was ${seen.least} high for a moment`);
      must(seen.jump < 12, `the page jumped by ${seen.jump}`);
    },
  },
  {
    name: 'page: an address of ours that is dropped is a link with a name, and code stays code',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.evaluate(() => (window as unknown as Bench).editor.replace('see here\n\n```\ncode\n```'));
      const drop = (words: string, type: string, address: string) => page.evaluate(([words, type, address]) => {
        const line = [...document.querySelectorAll('.cm-line')].find((one) => one.textContent?.includes(words));
        const range = document.createRange();
        range.selectNodeContents(line as Element);
        const { right, top, height } = range.getBoundingClientRect();
        const data = new DataTransfer();
        data.setData(type, address);
        line?.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: data, clientX: right - 1, clientY: top + height / 2 }));
      }, [words, type, address] as const);
      await drop('see here', 'text/uri-list', 'https://bench.example/t4ble\r\n');
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('node:'));
      must((await text(page)).startsWith('see here[Tasks](node:t4ble)'), await text(page));
      await drop('code', 'text/plain', 'https://bench.example/t4ble');
      must((await text(page)).includes('```\ncodehttps://bench.example/t4ble\n```'), await text(page));
    },
  },
  {
    name: 'page: a link is made, changed, opened and removed',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('see the tides');
      await goTo(page, 'the tides', true);
      await press(page, `${MOD}+k`);
      await page.getByRole('textbox', { name: 'Address' }).fill('example.org/tides');
      await press(page, 'Enter');
      same(await text(page), 'see [the tides](https://example.org/tides)');
      await goTo(page, 'the ti');
      await page.getByRole('button', { name: 'example.org/tides' }).click();
      same(await page.evaluate(() => (window as unknown as Bench).opened), [{ address: 'https://example.org/tides' }]);
      await page.getByRole('button', { name: 'Remove' }).click();
      same(await text(page), 'see the tides');
    },
  },
  {
    name: 'page: pictures and nodes are drawn, and a pasted picture is kept',
    at: 'things',
    async run(page) {
      same(await page.locator('.bench-card b').innerText(), 'Harbor calendar');
      must(await page.locator('.ed-picture img').count() >= 2, 'no pictures');
      same(await page.locator('.ed-missing').innerText(), 'Old map');
      await goTo(page, 'A picture on its own:');
      await page.evaluate(() => {
        const data = new DataTransfer();
        data.items.add(new File([new Uint8Array([137, 80, 78, 71])], 'the harbor.png', { type: 'image/png' }));
        document.activeElement?.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data }));
      });
      await page.waitForFunction(() => (window as unknown as Bench).editor.text.includes('node:new1'));
      must((await text(page)).includes('A picture on its own:\n\n![the harbor](node:new1)\n\n![The small boat'), 'it landed somewhere else');
    },
  },
  {
    name: 'page: web pages, mail and Word come in as clean Markdown',
    at: 'empty',
    async run(page) {
      const from = async (html: string, plain = 'x') => {
        await page.locator('.cm-content').click();
        await press(page, `${MOD}+a`, 'Backspace');
        await paste(page, { 'text/html': html, 'text/plain': plain });
        return text(page);
      };
      same(await from('<meta charset="utf-8"><b style="font-weight:normal" id="docs-internal-guid-1"><h1><span style="font-weight:400">Plan</span></h1><p><span>One </span><span style="font-weight:700">bold</span><span style="font-style:italic"> thin</span></p><ul><li><p><span>a</span></p></li><ul><li><p><span>b</span></p></li></ul><li><p><span>c</span></p></li></ul></b>'), '# Plan\n\nOne **bold** *thin*\n\n- a\n  - b\n- c');
      same(await from('<html xmlns:o="x"><head><style>p{color:red}</style></head><body><!--StartFragment--><p class=MsoNormal>Dear&nbsp;<b>Sam</b>,<o:p></o:p></p><p class=MsoListParagraph style="text-indent:-.25in;mso-list:l0 level1 lfo1"><![if !supportLists]><span style="mso-list:Ignore">\u00b7<span>&nbsp;&nbsp;</span></span><![endif]>first</p><p class=MsoListParagraph style="mso-list:l0 level2 lfo1"><span style="mso-list:Ignore">1.<span>&nbsp;</span></span>second</p><!--EndFragment--></body></html>'), 'Dear\u00a0**Sam**,\n\n- first\n  1. second');
      same(await from('<div>Hi,</div><div><br></div><div>see <a href="https://a.b/c">this</a> and <a href="javascript:alert(1)">that</a></div><script>x()</script><pre><code class="language-js">a &lt; b\n  c</code></pre>'), 'Hi,\n\nsee [this](https://a.b/c) and that\n\n```js\na < b\n  c\n```');
      same(await from('<table><tr><th>A</th><th>B</th></tr><tr><td>1 | 2</td><td><b>x</b></td></tr></table>'), '| A      | B     |\n| ------ | ----- |\n| 1 \\| 2 | **x** |');
      same(await from('<p>5 * 3 * 2 and snake_case, 1. not a list</p><p>- nor this</p><p># nor this</p>'), '5 * 3 * 2 and snake_case, 1. not a list\n\n\\- nor this\n\n\\# nor this');
      same(await from('', '12 Harbor Road\nTidewater\n\nRing twice'), '12 Harbor Road\\\nTidewater\n\nRing twice');
      same(await from('', '# Title\n\n- a\n- **b**'), '# Title\n\n- a\n- **b**');
    },
  },
  {
    name: 'page: copying gives a page to pages and words to everything else',
    at: 'brief',
    async run(page) {
      const copied = () => page.evaluate(() => {
        const data = new DataTransfer();
        document.activeElement?.dispatchEvent(new ClipboardEvent('copy', { bubbles: true, cancelable: true, clipboardData: data }));
        return Object.fromEntries(['text/plain', 'text/html', 'text/markdown'].map((kind) => [kind, data.getData(kind)]));
      });
      await goTo(page, 'on **14 Jan', true);
      same(await copied(), { 'text/plain': 'on 14 Jan', 'text/html': '<p>on <strong>14 Jan</strong></p>\n', 'text/markdown': 'on **14 Jan**' });
      await page.locator('.cm-content').click();
      await press(page, `${MOD}+a`);
      const all = await copied();
      same(all['text/markdown'], (await text(page)).trimEnd() === all['text/markdown'] ? all['text/markdown'] : await text(page), 'the whole page');
      must(!/\*\*|^#|`|\]\(/m.test(all['text/plain'] ?? '**'), 'plain words have marks in them');
      must(/<h1>Launch brief<\/h1>[^]*<table>[^]*<pre><code class="language-js">/.test(all['text/html'] ?? ''), 'the HTML is missing something');
    },
  },
  {
    name: 'page: a change from outside leaves the cursor and the undo alone',
    at: 'empty',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('mine');
      const theirs = (words: string) => page.evaluate((all) => (window as unknown as Bench).editor.replace(all), words);
      await theirs('theirs\n\nmine');
      await page.keyboard.type('!');
      same(await text(page), 'theirs\n\nmine!');
      for (let i = 0; i < 9; i++) await press(page, `${MOD}+z`);
      must((await text(page)).startsWith('theirs'), 'undo took back their words');
    },
  },
  {
    name: 'page: letters that are put together, as in Japanese, arrive whole',
    at: 'empty',
    only: 'chromium',
    async run(page) {
      await page.locator('.cm-content').click();
      await page.keyboard.type('**a**');
      await press(page, 'ArrowLeft', 'ArrowRight');
      const client = await page.context().newCDPSession(page);
      for (const words of ['k', 'か', 'かn', 'かん']) await client.send('Input.imeSetComposition', { text: words, selectionStart: words.length, selectionEnd: words.length });
      await client.send('Input.insertText', { text: '缶' });
      await page.keyboard.type(' x');
      same(await text(page), '**a缶 x**');
    },
  },
  {
    name: 'page: on a phone, a tap, a suggested word and Backspace',
    at: 'brief',
    phone: true,
    async run(page) {
      const before = await text(page);
      await page.getByRole('checkbox').nth(1).tap();
      same(await text(page), before.replace('- [ ] Ask', '- [x] Ask'));
      await goTo(page, '**14 January');
      await page.keyboard.insertText(' at noon');
      await page.keyboard.insertText(' ');
      await page.keyboard.insertText('sharp');
      const line = async () => (await text(page)).split('\n').find((one) => one.includes('14 January'));
      const was = before.split('\n').find((one) => one.includes('14 January')) ?? '';
      same(await line(), was.replace('14 January**', '14 January at noon sharp**'), 'a suggested word');
      await press(page, 'Backspace');
      same(await line(), was.replace('14 January**', '14 January at noon shar**'), 'Backspace');
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      same(wide, 0, 'scrolls sideways');
    },
  },
  {
    name: 'page: the settings at the top open, change and close',
    at: 'wrapped',
    async run(page) {
      await page.getByRole('button', { name: 'Properties' }).click();
      await press(page, 'End');
      await page.keyboard.type('!');
      await press(page, 'Enter');
      await page.keyboard.type('by: Sam');
      must((await text(page)).startsWith('---\ntitle: Old readme!\nby: Sam\ntags: [boats, water]\n---\n'), await text(page));
      must(!(await seen(page)).includes('---'), 'the dashes are showing');
      await page.getByRole('button', { name: 'Properties' }).click();
      must((await seen(page)).includes('title, by, tags'), 'it did not close');
    },
  },
  {
    name: 'page: odd files stay as they were, byte for byte, and one new word is one new word',
    at: 'empty',
    async run(page) {
      const wrong = await page.evaluate(async (files) => {
        const out: string[] = [];
        const { editor } = window as unknown as Bench;
        const Same = editor.constructor as new (options: ConstructorParameters<typeof import('../src/index.ts').Editor>[0]) => typeof editor;
        const bytes = (words: string) => new TextEncoder().encode(words).join();
        for (const file of files) {
          const parent = document.createElement('div');
          document.body.append(parent);
          const one = new Same({ parent, file: new TextEncoder().encode(file), show: { kind: 'page' } });
          one.focus();
          for (let at = 0; at <= one.view.state.doc.length; at += 1) one.view.dispatch({ selection: { anchor: at }, userEvent: 'select' });
          await new Promise(requestAnimationFrame);
          if (one.bytes.join() !== bytes(file)) out.push(`changed by looking at it: ${JSON.stringify(file)}`);
          const word = /[a-z]{4,}|\b[a-z]\b/.exec(one.text);
          if (word) {
            one.view.dispatch({ changes: { from: word.index, to: word.index + word[0].length, insert: 'new' }, userEvent: 'input.type' });
            const at = file.replace(/\r\n/g, '\n').indexOf(word[0]);
            const want = file.replace(word[0], 'new');
            if (at === word.index && one.bytes.join() !== bytes(want)) out.push(`${JSON.stringify(file)} became ${JSON.stringify(new TextDecoder().decode(one.bytes))}`);
          }
          one.destroy();
          parent.remove();
        }
        return out;
      }, ODD);
      same(wrong, []);
    },
  },
];
