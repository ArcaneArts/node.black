import { Canvas } from '@node-black/ui';
import './whole.css';

/** Something the browser shows by itself, in a frame that can do nothing to the
 * app around it. For a web page the server also forbids it to load anything or
 * to run scripts, so the frame is only the second lock. */
export function Boxed({ src, name, as }: { src: string; name: string; as: 'pdf' | 'web' }) {
  return (
    <Canvas reason={as === 'pdf' ? 'The browser shows PDFs itself' : 'A web page from a file, locked in'} label={name} tall>
      <iframe
        src={src} title={name} referrerPolicy="no-referrer"
        // The viewers of browsers do not work in a sandbox. A PDF has no scripts
        // that reach out of them.
        {...(as === 'web' && { sandbox: '' })}
        className="fil-whole" style={{ border: 0, borderRadius: 14, background: 'white' }}
      />
    </Canvas>
  );
}
