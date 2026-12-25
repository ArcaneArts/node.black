// "Lunch with Dana friday 12:30 at the harbor", with what was understood shown
// while somebody types.

import { useClient } from '@node-black/client';
import { Act, ActRow, Canvas, Dialog, say, show } from '@node-black/ui';
import { Plus } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { Listed } from './data.ts';
import type { ZoneClock } from './days.ts';
import { place } from './events.ts';
import { whenOf } from './event-panel.tsx';
import type { AnswerTo } from './types.ts';
import './quick.css';

export function quickAdd(into: Listed, zone: ZoneClock, hour12: boolean, start = ''): void {
  show((close) => <Quick into={into} zone={zone} hour12={hour12} start={start} onClose={close} />);
}

function Quick({ into, zone, hour12, start, onClose }: { into: Listed; zone: ZoneClock; hour12: boolean; start: string; onClose: () => void }) {
  const client = useClient();
  const [text, setText] = useState(start);
  const [found, setFound] = useState<{ text: string; it: AnswerTo['understand'] } | null>(null);
  const turn = useRef(0);
  const { ref } = into.node;
  // So that 7:00 is in the morning for whoever reads 24 hours.
  const clock = hour12 ? '12' : '24';

  useEffect(() => {
    const mine = ++turn.current;
    if (text.trim() === '') return setFound(null);
    const later = setTimeout(() => {
      client.ask('call', { ref, action: 'understand', input: { text, zone: zone.name, clock } }).then((answer) => {
        // An older answer may arrive after a newer one.
        if (turn.current === mine) setFound({ text, it: answer.reply as AnswerTo['understand'] });
      }, () => {});
    }, 120);
    return () => clearTimeout(later);
  }, [text, client, ref, zone, clock]);

  const add = () => {
    if (text.trim() === '') return;
    const it = client.do('call', { ref, action: 'quick_add', input: { text, zone: zone.name, clock } }, { waits: true, quiet: true });
    it.done.then((answer) => {
      const { understood } = answer.reply as { understood: AnswerTo['understand'] };
      say(`${understood.title} is added`, it.undo);
    }, (e: Error) => {
      // What was typed is not lost.
      say(e.message);
      quickAdd(into, zone, hour12, text);
    });
    onClose();
  };
  // Marks go under the words they are about, and only while they still fit.
  const parts = found && text.startsWith(found.text.slice(0, found.it.parts.at(-1)?.to ?? 0)) ? found.it.parts : [];
  const letters = [...text];
  const when = found && whenOf(place({ id: '', title: '', busy: true, start: found.it.start, end: found.it.end }, into.node, into.tint, zone, false), hour12);
  return (
    <Dialog title="New event" onClose={onClose} foot={<ActRow><Act main do={{ label: 'Add', icon: Plus, does: add }} /></ActRow>}>
      <Canvas reason="A line of text with marks under the words that were understood" label="What, when and where">
        <div className="cal-quick">
          <div aria-hidden>
            {parts.length === 0 ? text : parts.map((part, i) => (
              <span key={part.from}>{letters.slice(parts[i - 1]?.to ?? 0, part.from).join('')}<mark data-what={part.what}>{letters.slice(part.from, part.to).join('')}</mark></span>
            ))}
            {parts.length > 0 && letters.slice(parts.at(-1)?.to).join('')}
          </div>
          <input
            autoFocus value={text} placeholder="Lunch with Dana friday 12:30" aria-label="What, when and where" enterKeyHint="done"
            onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) add(); }}
            onScroll={(e) => { const under = e.currentTarget.previousElementSibling; if (under) under.scrollLeft = e.currentTarget.scrollLeft; }}
          />
        </div>
        <div className="cal-quick-says" aria-live="polite">
          {found ? <><b>{found.it.title}</b><span>{[when, found.it.rule_words, found.it.place].filter(Boolean).join(' · ')}</span></> : <span>In {into.node.name}</span>}
        </div>
      </Canvas>
    </Dialog>
  );
}
