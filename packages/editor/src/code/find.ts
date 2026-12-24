// Find and replace, for code and for pages.

import { closeSearchPanel, findNext, findPrevious, getSearchQuery, gotoLine, openSearchPanel, replaceAll, replaceNext, search, searchKeymap, SearchQuery, selectSelectionMatches, setSearchQuery } from '@codemirror/search';
import { type Extension, Prec } from '@codemirror/state';
import { type EditorView, keymap, type Panel, type ViewUpdate } from '@codemirror/view';

const MOST = 1000;

function button(label: string, text: string, run: () => void): HTMLButtonElement {
  const dom = document.createElement('button');
  dom.type = 'button';
  dom.textContent = text;
  dom.ariaLabel = label;
  dom.title = label;
  dom.addEventListener('mousedown', (event) => event.preventDefault());
  dom.addEventListener('click', run);
  return dom;
}

function field(label: string, value: string): HTMLInputElement {
  const dom = document.createElement('input');
  dom.type = 'text';
  dom.placeholder = label;
  dom.ariaLabel = label;
  dom.value = value;
  dom.autocapitalize = 'off';
  dom.spellcheck = false;
  dom.setAttribute('autocorrect', 'off');
  return dom;
}

function panel(view: EditorView): Panel {
  const start = getSearchQuery(view.state);
  const how = { caseSensitive: start.caseSensitive, wholeWord: start.wholeWord, regexp: start.regexp };
  const dom = document.createElement('div');
  dom.className = 'ed-find';
  dom.role = 'search';
  const words = field('Find', start.search);
  words.setAttribute('main-field', 'true');
  const other = field('Replace with', start.replace);
  const count = document.createElement('span');
  count.className = 'ed-find-count';
  count.role = 'status';

  const query = () => new SearchQuery({ search: words.value, replace: other.value, ...how, literal: !how.regexp });
  const tell = () => {
    const next = query();
    if (!next.eq(getSearchQuery(view.state))) view.dispatch({ effects: setSearchQuery.of(next) });
    tally();
  };
  let waiting: ReturnType<typeof setTimeout> | undefined;
  /** "3 of 12". Counting a large file takes a moment, so it waits for a pause. */
  const tally = () => {
    clearTimeout(waiting);
    waiting = setTimeout(() => {
      const now = query();
      dom.classList.toggle('ed-find-bad', Boolean(words.value) && !now.valid);
      if (!words.value || !now.valid) return void (count.textContent = '');
      let all = 0;
      let at = 0;
      const { from } = view.state.selection.main;
      const cursor = now.getCursor(view.state);
      for (let one = cursor.next(); !one.done && all < MOST; one = cursor.next()) {
        all += 1;
        if (one.value.from <= from) at = all;
      }
      count.textContent = all === 0 ? 'Nothing found' : `${at || 1} of ${all === MOST ? `${MOST}+` : all}`;
    }, view.state.doc.length > 200_000 ? 200 : 30);
  };
  const toggle = (name: keyof typeof how, label: string, text: string) => {
    const one = button(label, text, () => {
      how[name] = !how[name];
      one.ariaPressed = String(how[name]);
      tell();
    });
    one.ariaPressed = String(how[name]);
    return one;
  };
  const go = (run: (view: EditorView) => boolean) => () => {
    tell();
    run(view);
    tally();
  };
  const top = document.createElement('div');
  top.append(words, count, toggle('caseSensitive', 'Match capitals', 'Aa'), toggle('wholeWord', 'Whole words', 'W'), toggle('regexp', 'Pattern', '.*'), button('Previous', '\u2191', go(findPrevious)), button('Next', '\u2193', go(findNext)), button('Close', '\u2715', () => closeSearchPanel(view)));
  dom.append(top);
  if (!view.state.readOnly) {
    const bottom = document.createElement('div');
    bottom.append(other, button('Replace this one', 'Replace', go(replaceNext)), button('Replace all of them', 'All', go(replaceAll)));
    dom.append(bottom);
  }
  words.addEventListener('input', tell);
  other.addEventListener('input', tell);
  dom.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    if (event.key === 'Escape') closeSearchPanel(view);
    else if (event.key === 'Enter' && event.target === words) go(event.shiftKey ? findPrevious : findNext)();
    else if (event.key === 'Enter' && event.target === other) go(event.metaKey || event.ctrlKey ? replaceAll : replaceNext)();
    else return;
    event.preventDefault();
    event.stopPropagation();
  });
  return {
    dom,
    top: true,
    mount() {
      words.select();
      tally();
    },
    update(update: ViewUpdate) {
      for (const tr of update.transactions) {
        for (const effect of tr.effects) {
          if (effect.is(setSearchQuery) && effect.value.search !== words.value) words.value = effect.value.search;
        }
      }
      if (update.docChanged || update.selectionSet) tally();
    },
    destroy: () => clearTimeout(waiting),
  };
}

export const finding: Extension = [
  search({ top: true, createPanel: panel }),
  Prec.high(keymap.of([
    { key: 'Mod-f', run: openSearchPanel, scope: 'editor search-panel', preventDefault: true },
    { key: 'Mod-Alt-g', mac: 'Ctrl-g', run: gotoLine, preventDefault: true },
    { key: 'Mod-Shift-l', run: selectSelectionMatches, preventDefault: true },
  ])),
  keymap.of(searchKeymap),
];
export { gotoLine, openSearchPanel };
