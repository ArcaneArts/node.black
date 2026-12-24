import '../../../drafts/src/shared/theme.css';
import '../src/editor.css';
import './bench.css';
import { Editor } from '../src/editor.ts';
import { CASES } from './cases.ts';

const root = document.querySelector<HTMLElement>('#root');
if (!root) throw new Error('no root');

const show = () => {
  const one = CASES.find(({ id }) => id === location.hash.slice(2));
  root.replaceChildren();
  if (!one) {
    for (const { id, name } of CASES) {
      const link = document.createElement('a');
      link.href = `#/${id}`;
      link.textContent = name;
      root.append(link);
    }
    root.className = 'bench-list';
    return;
  }
  root.className = 'bench-page';
  const parent = document.createElement('div');
  root.append(parent);
  const editor = new Editor({ parent, file: one.text, locked: one.locked ?? false, show: { kind: 'page', hint: 'Write, or press / to put something in', picture: () => null } });
  Object.assign(window, { editor });
};
addEventListener('hashchange', () => location.reload());
show();
