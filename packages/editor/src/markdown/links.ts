// A small bubble at a link: open it, change where it goes, or make it words
// again.

import { type EditorState, type Extension, StateEffect, StateField } from '@codemirror/state';
import { EditorView, keymap, showTooltip, type Tooltip } from '@codemirror/view';
import { linkAlone, linkAt } from './blocks.ts';
import { COMMANDS, link } from './commands.ts';
import { hosts } from './hosts.ts';
import { exact } from './settle.ts';

const ask = StateEffect.define<boolean>();

/** Whether somebody is typing an address. */
const asking = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(ask)) return effect.value;
    return tr.docChanged || tr.selection ? false : value;
  },
});

const short = (address: string) => address.replace(/^https?:\/\/(?:www\.)?|\/$/g, '').replace(/^mailto:/, '');

function bubble(state: EditorState): Tooltip | null {
  const { main } = state.selection;
  const typing = state.field(asking);
  const found = main.empty ? linkAt(state) : null;
  if (!typing && (!found || !found.address)) return null;
  const from = found?.from ?? main.from;
  const address = found?.address ?? '';
  return {
    pos: from,
    end: found?.to ?? main.to,
    above: false,
    create(view) {
      const dom = document.createElement('div');
      dom.className = 'ed-bubble';
      if (typing) dom.append(entry(view, address));
      else {
        const open = button(address.startsWith('node:') ? 'Open' : short(address).slice(0, 40) || 'Open', () => view.state.facet(hosts).open?.({ address }));
        open.classList.add('ed-bubble-open');
        open.title = address;
        dom.append(open);
        // A link that stands alone can be the thing itself.
        const alone = !view.state.readOnly && address.startsWith('node:') && view.state.facet(hosts).card ? linkAlone(view.state) : null;
        if (alone !== null) dom.append(button('Show it here', () => {
          view.dispatch({ changes: { from: alone, insert: '!' }, annotations: exact.of(true), userEvent: 'input.format', scrollIntoView: true });
          view.focus();
        }));
        if (!view.state.readOnly) dom.append(button('Change', () => view.dispatch({ effects: ask.of(true) })), button('Remove', () => {
          view.dispatch(COMMANDS.unlink(view.state) ?? {});
          view.focus();
        }));
      }
      return { dom, mount: () => dom.querySelector('input')?.focus(), offset: { x: 0, y: 6 } };
    },
  };
}

function button(label: string, run: () => void): HTMLButtonElement {
  const dom = document.createElement('button');
  dom.type = 'button';
  dom.textContent = label;
  dom.addEventListener('mousedown', (event) => event.preventDefault());
  dom.addEventListener('click', run);
  return dom;
}

function entry(view: EditorView, address: string): HTMLInputElement {
  const dom = document.createElement('input');
  dom.type = 'text';
  dom.inputMode = 'url';
  dom.value = address;
  dom.placeholder = 'Paste or type an address';
  dom.ariaLabel = 'Address';
  dom.autocapitalize = 'off';
  dom.spellcheck = false;
  dom.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' && event.key !== 'Escape') return;
    event.preventDefault();
    const to = dom.value.trim();
    const spec = event.key === 'Enter' ? (to ? link(/^[\w-]+(\.[\w-]+)+(\/|$)/.test(to) ? `https://${to}` : to) : COMMANDS.unlink)(view.state) : null;
    view.dispatch(spec ?? {}, { effects: ask.of(false) });
    view.focus();
  });
  return dom;
}

const bubbles = StateField.define<Tooltip | null>({
  create: () => null,
  update: (old, tr) => (tr.docChanged || tr.selection || tr.effects.some((effect) => effect.is(ask)) ? bubble(tr.state) : old),
  provide: (field) => showTooltip.from(field),
});

export const askForLink = (view: EditorView): boolean => {
  if (view.state.readOnly || (view.state.selection.main.empty && !linkAt(view.state))) return false;
  view.dispatch({ effects: ask.of(true) });
  return true;
};

const follow = EditorView.domEventHandlers({
  click(event, view) {
    if (!(event.target instanceof Element) || !(view.state.readOnly || event.metaKey || event.ctrlKey)) return false;
    const dom = event.target.closest<HTMLElement>('.ed-link[data-address]');
    if (!dom) return false;
    const { address } = dom.dataset;
    if (address) view.state.facet(hosts).open?.({ address });
    event.preventDefault();
    return true;
  },
});

export const links: Extension = [asking, bubbles, follow, keymap.of([{ key: 'Mod-k', run: askForLink, preventDefault: true }])];
