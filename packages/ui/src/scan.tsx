// Something for the camera of another device, and codes to write down.

import { Check, Copy as CopyIcon, Download } from 'lucide-react';
import { useState } from 'react';
import './scan.css';
import { copyText } from './copy.ts';
import { say } from './tell.tsx';

/** A picture that a phone reads with its camera. Always dark on white, because
 * some cameras cannot read it the other way. */
export function Scan({ rows, label, code }: {
  /** From the server, with `1` for dark. Missing while it is on its way. */
  rows: readonly string[] | undefined;
  /** What it does, for somebody who cannot see it. */
  label: string;
  /** The same to type, for a device without a camera. */
  code?: string | undefined;
}) {
  const wide = (rows?.length ?? 33) + 8;
  // One path for all of it, or thin lines show between the squares.
  const path = (rows ?? []).flatMap((row, y) => [...row.matchAll(/1+/g)].map((run) => `M${run.index + 4} ${y + 4}h${run[0].length}v1h-${run[0].length}z`)).join('');
  return (
    <figure className="nb-scan" data-waits={rows === undefined || undefined}>
      <svg viewBox={`0 0 ${wide} ${wide}`} role="img" aria-label={label} shapeRendering="crispEdges"><path d={path} /></svg>
      {code && <figcaption>{code}</figcaption>}
    </figure>
  );
}

/** Codes that somebody keeps on paper or in a file, shown once. */
export function Codes({ codes, file, about, onKept }: {
  codes: readonly string[];
  /** The name of the file they are saved in. */
  file: string;
  /** The first line in it, so that whoever finds it knows what it is. */
  about: string;
  /** Once somebody copied or saved them. */
  onKept?: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const text = `${about}\n\n${codes.join('\n')}\n`;
  const save = () => {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain' }));
    link.download = file;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    onKept?.();
  };
  const copy = async () => {
    if (!(await copyText(text))) return say('This browser does not let us copy them. Write them down, or save the file.');
    setCopied(true);
    onKept?.();
  };
  return (
    <div className="nb-codes">
      <ol>{codes.map((one) => <li key={one}><code>{one}</code></li>)}</ol>
      <div className="nb-act-row">
        <button type="button" className="nb-act" data-kind="button" onClick={() => void copy()}>{copied ? <Check size={15} aria-hidden /> : <CopyIcon size={15} aria-hidden />}<span>{copied ? 'Copied' : 'Copy'}</span></button>
        <button type="button" className="nb-act" data-kind="button" onClick={save}><Download size={15} aria-hidden /><span>Save as a file</span></button>
      </div>
    </div>
  );
}
