// Scrolls our real lists and says how smooth that was. Only in builds for ourselves: open
// nbk-main:/lists on a phone, wait half a minute, and read the numbers.
//
// The first line is the phone doing nothing. If that one is not smooth, the rest means nothing.

import { TextEditor } from '@node-black/editor';
import { Browse, Canvas, type Message, Screen, Text, Thread, Ui } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { type ReactNode, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';

const PEOPLE = ['dana', 'sam', 'lee', 'claude'];
const NOW = Date.now();
const host = { go: () => {}, href: (to: string) => to, person: (id: string) => ({ id, name: id, is: 'person' as const }), me: 'sam', device: 'this phone', now: () => NOW };
const things = Array.from({ length: 50_000 }, (_, i) => ({ id: `n${i}`, name: `Crew list ${i}.md`, face: PEOPLE[i % 4]!, at: NOW - i * 60_000 }));
const messages: Message[] = Array.from({ length: 300 }, (_, i) => ({
  id: `m${i}`, who: PEOPLE[(i >> 1) % 4]!, at: NOW - (300 - i) * 90_000,
  body: <Text>{`Message ${i}. ${'The harbor wants the new times before friday, and the crew list is not done yet. '.repeat((i % 3) + 1)}`}</Text>,
  ...(i % 5 === 0 ? { reactions: [{ sign: '👍', who: ['sam', 'lee'] }] } : {}),
}));
const page = new TextEncoder().encode(Array.from({ length: 5000 }, (_, i) => (i % 14 === 0 ? `\n## Part ${i / 14}\n` : `Line ${i} with **some** words, a [link](node:k29x) and enough text to wrap on the screen of a phone.`)).join('\n'));

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
/** How long each frame took while `move` ran for every one of them, and how much of that was ours:
 * the code, the styles and the layout. The rest is drawing, which a graphics card does. */
function frames(ms: number, move: (t: number) => void): Promise<string> {
  return new Promise((done) => {
    const took: number[] = [];
    const ours: number[] = [];
    // This comes after the page was laid out for the frame.
    const after = new MessageChannel();
    after.port1.onmessage = ({ data }) => ours.push(performance.now() - (data as number));
    let last = 0;
    const begun = performance.now();
    const frame = (t: number) => {
      if (last) took.push(t - last);
      last = t;
      after.port2.postMessage(performance.now());
      move(t - begun);
      if (t - begun < ms) return requestAnimationFrame(frame);
      const at = (all: number[], part: number) => Math.round(all.sort((a, b) => a - b)[Math.floor((all.length - 1) * part)] ?? 0);
      done(`${took.length} frames, typical ${at(took, 0.5)} ms, slowest 1% ${at(took, 0.99)} ms, over 25 ms: ${took.filter((one) => one > 25).length}. Of that ours: typical ${at(ours, 0.5)} ms, slowest 1% ${at(ours, 0.99)} ms`);
    };
    requestAnimationFrame(frame);
  });
}
/** The part of the page that scrolls. */
function scroller(): HTMLElement {
  const all = [...document.querySelectorAll<HTMLElement>('#root *')].filter((one) => one.scrollHeight > one.clientHeight + 200 && /auto|scroll/.test(getComputedStyle(one).overflowY));
  return all.sort((a, b) => b.scrollHeight - a.scrollHeight)[0] ?? document.documentElement;
}

const PARTS: [name: string, what: ReactNode][] = [
  ['50,000 files', <Browse key="b" label="Files" things={things} draw={(one) => ({ id: one.id, name: one.name, face: one.face })} onOpen={() => {}} />],
  ['300 messages', <Thread key="t" label="Messages" messages={messages} />],
  ['A page of 5,000 lines', <Canvas key="c" label="Page" reason="The editor"><TextEditor id="page" file={page} show={{ kind: 'page' }} /></Canvas>],
];

function Lists() {
  const [at, setAt] = useState(0);
  const [said, setSaid] = useState<string[]>([]);
  useEffect(() => {
    let on = true;
    void (async () => {
      const say = (text: string) => { if (!on) return; setSaid((was) => [...was, text]); void invoke('said', { line: `lists: ${text}` }); };
      await wait(1500);
      say(`Nothing moves: ${await frames(1500, () => {})}`);
      for (let i = 0; i < PARTS.length && on; i++) {
        setAt(i);
        await wait(1500);
        const box = scroller();
        for (const speed of [1500, 6000]) say(`${PARTS[i]![0]}, ${speed} pixels a second: ${await frames(3000, (t) => { box.scrollTop = (t / 1000) * speed; })}`);
      }
      if (on) setAt(PARTS.length);
      say('done');
    })();
    return () => { on = false; };
  }, []);
  return <Screen title="Measure the lists">{at < PARTS.length ? PARTS[at]![1] : said.map((one) => <Text key={one}>{one}</Text>)}</Screen>;
}

createRoot(document.getElementById('root')!).render(<Ui host={host}><Lists /></Ui>);
