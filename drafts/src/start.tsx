import { Smartphone } from 'lucide-react';
import { useState } from 'react';
import { SCREENS } from './cases.ts';
import { href, usePlace } from './shared/router.ts';

const address = (to: string) => {
  const [path = '/', query] = to.split('?');
  return href(path, query);
};

export type Theme = 'system' | 'light' | 'dark';

export function useTheme(): [Theme, (to: Theme) => void] {
  const read = (): Theme => {
    const saved = localStorage.getItem('theme');
    return saved === 'light' || saved === 'dark' ? saved : 'system';
  };
  const [theme, setTheme] = useState(read);
  return [theme, (to) => {
    localStorage.setItem('theme', to);
    document.documentElement.dataset.theme = to;
    setTheme(to);
  }];
}

/** The page the owner starts from: every screen and every awkward case. */
export function Start() {
  const [theme, setTheme] = useTheme();
  return (
    <div className="start">
      <header>
        <h1>Drafts</h1>
        <div className="themes" role="radiogroup" aria-label="Theme">
          {(['system', 'light', 'dark'] as const).map((one) => (
            <button key={one} type="button" role="radio" aria-checked={theme === one} onClick={() => setTheme(one)}>
              {one === 'system' ? 'System' : one === 'light' ? 'Light' : 'Dark'}
            </button>
          ))}
        </div>
      </header>
      {SCREENS.filter((one) => one.cases.length > 0).map(({ name, about, cases }) => (
        <section key={name}>
          <h2>{name}</h2>
          <p className="muted">{about}</p>
          {cases.map((one) => (
            <div key={one.id} className="start-row">
              <a href={address(one.to)}>{one.title}</a>
              <a className="icon" href={href('/_/phone', `of=${encodeURIComponent(one.to)}`)} aria-label={`${one.title}, on a phone`}>
                <Smartphone size={16} />
              </a>
            </div>
          ))}
        </section>
      ))}
    </div>
  );
}

/** A draft at phone width, on a big screen. */
export function Phone() {
  const { shows } = usePlace();
  const to = address(shows.get('of') ?? '/');
  return (
    <div className="phone">
      <a href={href('/_')}>All drafts</a>
      <iframe title="At phone width" src={`${location.pathname}${to}`} width={390} height={844} />
    </div>
  );
}
