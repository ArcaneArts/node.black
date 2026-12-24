import { CalendarDays, Code, LayoutGrid, Mail, Share2, Waves } from 'lucide-react';
import type { ReactNode } from 'react';
import { user } from '../data/people.ts';
import { find, get, pathOf, useStore } from './store.ts';
import { Face, KindIcon, Where } from './marks.tsx';
import { useMe } from './me.ts';
import { href, usePlace } from './router.ts';

const soon = (what: string) => href('/_/soon', `what=${what}`);

/** The desktop app's window. The three dots stand in for the real ones, which
 * the system draws on top of the page. */
export function Frame({ children }: { children: ReactNode }) {
  useStore();
  const { path, shows } = usePlace();
  const here = path.startsWith('/_') ? `soon:${shows.get('what')}` : path;
  const me = useMe();
  const mine = pathOf(`u-${me}`);
  const kept = ['api', 'code', 'summer', 'boathouse', 'handbook'].flatMap((id) => find(id) ?? [])
    .filter((item) => item.sync === 'always' && get(item.parent ?? 'root').sync !== 'always');

  const link = (to: string, at: string, icon: ReactNode, label: string, end?: ReactNode) => (
    <a key={at} className="side-row" href={to} aria-current={here === at ? 'page' : undefined}>
      {icon}
      <span>{label}</span>
      {end}
    </a>
  );
  const icon = { size: 17, strokeWidth: 1.7, 'aria-hidden': true } as const;
  const inTree = here !== mine && !here.startsWith('soon:');

  return (
    <div className="window">
      <nav className="side" aria-label="Places">
        <span className="lights" aria-hidden><i /><i /><i /></span>
        {link(href('/'), inTree ? here : '/', <Waves {...icon} />, get('root').name)}
        {link(soon('Shared with me'), 'soon:Shared with me', <Share2 {...icon} />, 'Shared with me')}
        {link(href(mine), mine, <Face id={me} size={18} />, user(me).name)}
        <h2>Apps</h2>
        {link(soon('Calendar'), 'soon:Calendar', <CalendarDays {...icon} />, 'Calendar')}
        {link(soon('Mail'), 'soon:Mail', <Mail {...icon} />, 'Mail', <small>4</small>)}
        {link(soon('Code'), 'soon:Code', <Code {...icon} />, 'Code')}
        {kept.length > 0 && <h2>Always synced</h2>}
        {kept.map((item) => link(href(pathOf(item.id)), `kept:${item.id}`, <KindIcon item={item} size={17} />, item.name, <Where sync="always" />))}
      </nav>
      <main>{children}</main>
      <nav className="tabs" aria-label="Places">
        {[
          { to: href('/'), on: inTree, icon: <Waves size={22} strokeWidth={1.7} />, label: 'Tidewater' },
          { to: soon('Shared with me'), on: here === 'soon:Shared with me', icon: <Share2 size={22} strokeWidth={1.7} />, label: 'Shared' },
          { to: soon('Apps'), on: here === 'soon:Apps', icon: <LayoutGrid size={22} strokeWidth={1.7} />, label: 'Apps' },
          { to: href(mine), on: here === mine, icon: <Face id={me} size={24} />, label: user(me).name },
        ].map(({ to, on, icon, label }) => (
          <a key={label} href={to} aria-current={on ? 'page' : undefined}>
            {icon}
            <span>{label}</span>
          </a>
        ))}
      </nav>
    </div>
  );
}

/** For everything a draft links to that has not been drawn yet. */
export function Soon({ what }: { what: string }) {
  return (
    <div className="message">
      <h1>{what}</h1>
      <p>This screen has not been drawn yet.</p>
      <a className="button" href={href('/')}>Back to the tree</a>
    </div>
  );
}
