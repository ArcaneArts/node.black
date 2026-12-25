// The examples from the README, so they keep compiling. Nothing runs this.

import { type Entry, useChoice, useDo, useInside } from '../src/index.ts';
import { DRIVERS, standIn } from '../src/stand-in/index.ts';

const say = (text: string, undo: () => void) => void [text, undo];

export function Contents({ folder }: { folder: string }) {
  const { items, loading, error, old, more, bringMore } = useInside(folder);
  const act = useDo();
  const trash = (one: Entry) => {
    const it = act('trash', { ref: one.ref });
    say(`${one.name} is in the trash`, it.undo);
  };
  void [items, loading, error, old, more, bringMore, trash];
  return null;
}

export function Remove({ ref, event }: { ref: string; event: { id: string } }) {
  const act = useDo();
  const does = () => act('call', { ref, action: 'remove', on: event.id }, {
    waits: true,
    guess: (op, input, answer) => (op === 'query' && 'ref' in input && input.ref === ref && 'items' in answer ? { ...answer, items: (answer.items as { id: string }[]).filter((one) => one.id !== event.id) } : answer),
  });
  void does;
  return null;
}

export function OpenAs() {
  const { value: view, choose } = useChoice('open/json', (value) => (value === 'code' ? 'code' : 'form'));
  void [view, () => choose('code'), () => choose(null)];
  return null;
}

export async function tried() {
  const [chat] = DRIVERS;
  const wire = standIn({ world: (all) => ({ ...all, drivers: chat ? [...all.drivers, chat] : all.drivers, nodes: [...all.nodes, { id: 'harbor', name: 'harbor', kind: 'channel', parent: 'api', records: [] }] }) });
  wire.plug(false);
  await wire.other('dana', 'call', { ref: 'node:harbor', action: 'post', input: {} });
}
