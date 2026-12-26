import { Component, type ReactNode, StrictMode, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { type Colors, PLAIN, Ui } from '../src/index.ts';
import type { Specimen } from './bench.ts';
import { ASK } from './parts/ask.tsx';
import { DO } from './parts/do.tsx';
import { LISTS, LOOKS, MARKS } from './parts/show.tsx';
import { TALK } from './parts/talk.tsx';
import { TELL } from './parts/tell.tsx';
import { host } from './sample.tsx';
import { EXAMPLES } from './screens/index.tsx';
import './workbench.css';

const SHEETS: Record<string, Specimen[]> = { lists: LISTS, looks: LOOKS, marks: MARKS, do: DO, ask: ASK, talk: TALK, tell: TELL };

/** For the tools, which ask the page what there is. */
export interface Workbench {
  sheets: Record<string, string[]>;
  screens: string[];
}
const all: Workbench = {
  sheets: Object.fromEntries(Object.entries(SHEETS).map(([name, some]) => [name, [...new Set(some.map((one) => one.of))]])),
  screens: EXAMPLES.map((one) => one.id),
};
Object.assign(window, { workbench: all });

/** `#/sheet/ask` is all parts of one group. `#/screen/mail` is a whole window. */
function usePlace() {
  const read = () => location.hash.slice(1).split('?')[0]?.split('/').filter(Boolean) ?? [];
  const [place, setPlace] = useState(read);
  useEffect(() => {
    const look = () => setPlace(read());
    addEventListener('hashchange', look);
    return () => removeEventListener('hashchange', look);
  }, []);
  return place;
}

class Safe extends Component<{ children: ReactNode }, { wrong?: Error }> {
  override state: { wrong?: Error } = {};
  static getDerivedStateFromError = (wrong: Error) => ({ wrong });
  override render() {
    return this.state.wrong ? <pre className="wb-wrong">{this.state.wrong.message}</pre> : this.props.children;
  }
}

function Bench() {
  const [kind, id] = usePlace();
  const [colors, setColors] = useState<Colors>(PLAIN);
  const { brightness } = colors;
  const example = kind === 'screen' ? EXAMPLES.find((one) => one.id === id) : undefined;
  if (example) return <Ui host={host} colors={colors}><Safe key={example.id}>{example.draw()}</Safe></Ui>;
  const sheets = kind === 'sheet' && id && SHEETS[id] ? { [id]: SHEETS[id] } : SHEETS;
  return (
    <Ui host={host} colors={colors}>
      <div className="wb" data-scroll>
        <nav>
          <b>Workbench</b>
          {Object.keys(SHEETS).map((one) => <a key={one} href={`#/sheet/${one}`} aria-current={one === id || undefined}>{one}</a>)}
          <span>{EXAMPLES.map((one) => <a key={one.id} href={`#/screen/${one.id}`}>{one.title}</a>)}</span>
          <button type="button" onClick={() => setColors({ ...colors, brightness: brightness === 'dark' ? 'light' : 'dark' })}>{brightness === 'dark' ? 'Light' : 'Dark'}</button>
          <button type="button" onClick={() => setColors({ ...colors, contrast: !colors.contrast })}>Contrast</button>
          <button type="button" onClick={() => setColors({ ...colors, accent: { hue: ((colors.accent?.hue ?? 210) + 40) % 360, saturation: 70 }, surface: { hue: ((colors.surface?.hue ?? 210) + 40) % 360, saturation: 70 } })}>Hue</button>
        </nav>
        {Object.entries(sheets).map(([name, all]) => (
          <section key={name}>
            {[...new Set(all.map((one) => one.of))].map((of) => (
              <article key={of} id={of}>
                <h2>{of}</h2>
                <div className="wb-row">
                  {all.filter((one) => one.of === of).map((one) => (
                    <figure key={one.state} data-wide={one.wide || undefined} data-specimen={`${of}: ${one.state}`}>
                      <figcaption>{one.state}</figcaption>
                      <Safe>{one.draw()}</Safe>
                    </figure>
                  ))}
                </div>
              </article>
            ))}
          </section>
        ))}
      </div>
    </Ui>
  );
}

const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><Bench /></StrictMode>);
