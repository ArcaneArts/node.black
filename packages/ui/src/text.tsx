// Words on a page. Screens have no other way to write, so these stay few.

import { ArrowRight, Check, Copy as CopyIcon } from 'lucide-react';
import { Fragment, type ReactNode, useEffect, useState } from 'react';
import './text.css';
import { useLink } from './host.tsx';

/** A paragraph. */
export function Text({ children, quiet = false, small = false }: {
  children: ReactNode;
  /** Gray, for what explains and is not the point. */
  quiet?: boolean;
  small?: boolean;
}) {
  return <p className="nb-text" data-quiet={quiet || undefined} data-small={small || undefined}>{children}</p>;
}

/** The sentence a screen is about, large, with what matters marked:
 * `<Headline><b>Claude</b> can open <Mark>everything you can</Mark>.</Headline>` */
export function Headline({ children }: { children: ReactNode }) {
  return <p className="nb-headline">{children}</p>;
}
/** A few words with a fill behind them. `full` is stronger. */
export function Mark({ children, full = false }: { children: ReactNode; full?: boolean }) {
  return <mark className="nb-mark" data-full={full || undefined}>{children}</mark>;
}
/** A name or a word that matters. */
export function Strong({ children }: { children: ReactNode }) {
  return <b className="nb-strong">{children}</b>;
}
/** Something a machine reads: a path, a command, a hash. */
export function Code({ children }: { children: string }) {
  return <code className="nb-code">{children}</code>;
}

/** Goes to another page in the app. For doing something, use `Act`. */
export function Go({ to, children, quiet = false }: {
  to: string;
  children: ReactNode;
  /** At the end of a section, with an arrow. */
  quiet?: boolean;
}) {
  const link = useLink();
  return <a className="nb-go" data-quiet={quiet || undefined} {...link(to)}>{children}{quiet && <ArrowRight size={14} aria-hidden />}</a>;
}

/** An address or a key, ready to be taken somewhere else. */
export function Copy({ text, onCopy }: { text: string; onCopy?: () => void }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2400);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <div className="nb-copy">
      <code>{text.split(/(?<=\w[/.])/).map((part, i) => <Fragment key={i}>{part}<wbr /></Fragment>)}</code>
      <button
        type="button"
        className="nb-act"
        data-kind="button"
        onClick={() => {
          navigator.clipboard?.writeText(text).catch(() => {});
          setCopied(true);
          onCopy?.();
        }}
      >
        {copied ? <Check size={15} aria-hidden /> : <CopyIcon size={15} aria-hidden />}<span>{copied ? 'Copied' : 'Copy'}</span>
      </button>
    </div>
  );
}

/** Room for something that cannot be made from parts, such as an editor, a
 * calendar grid or a map. Inside it any markup is allowed, with the colors and
 * sizes from the theme. Every use is listed with its reason, so say why. */
export function Canvas({ reason, label, tall = false, children }: {
  /** Why no component does this. */
  reason: string;
  /** What it is, for someone who cannot see it. */
  label: string;
  /** Fills the height that is left. */
  tall?: boolean;
  children: ReactNode;
}) {
  return <div className="nb-canvas" role="group" aria-label={label} data-reason={reason} data-tall={tall || undefined}>{children}</div>;
}
