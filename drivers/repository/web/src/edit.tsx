// Changing a file right here. Saving makes a commit, on this branch or on a new
// one that asks for a review.

import { go } from '@node-black/app';
import { type Client, type Entry, Problem, refInto } from '@node-black/client';
import { Dialog, Form, say, show } from '@node-black/ui';
import { useSyncExternalStore } from 'react';
import { type Branch, endOf, type Place, pathOf } from './data.ts';
import type { Places } from './places.ts';

type Failed = Record<string, string>;
export interface Changing {
  client: Client;
  node: Entry;
  places: Places;
  place: Place;
  branches: readonly Branch[];
  /** The commit somebody was looking at. If the file is another one by the time
   * they save, they hear of it and nothing is written over. */
  seen: string | undefined;
}

/** What somebody typed and did not save, by the ref of the file. Going to
 * another file and back finds it again. */
interface Draft { seen: string; text: string | null }
const drafts = new Map<string, Draft>();
const listeners = new Set<() => void>();
export const setDraft = (ref: string, draft: Draft | null): void => {
  if (draft) drafts.set(ref, draft);
  else drafts.delete(ref);
  for (const tell of listeners) tell();
};
/** Without telling anybody: the editor has it already. */
export const keepDraft = (ref: string, text: string): void => {
  const draft = drafts.get(ref);
  if (draft) draft.text = text;
};
const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => listeners.delete(tell);
};
export const useDraft = (ref: string): Draft | undefined => useSyncExternalStore(listen, () => drafts.get(ref));
if (typeof window !== 'undefined') {
  addEventListener('beforeunload', (e) => { if ([...drafts.values()].some((one) => one.text !== null)) e.preventDefault(); });
}

const APART = 'On a new branch, and ask for a review';

/** A name for a branch that is not taken yet: `change-main-rs`. */
export function branchFor(path: string, branches: readonly Pick<Branch, 'name'>[]): string {
  const name = `change-${endOf(path).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'file'}`;
  const taken = new Set(branches.map((one) => one.name));
  for (let n = 1; ; n++) {
    const free = n === 1 ? name : `${name}-${n}`;
    if (!taken.has(free)) return free;
  }
}

/** Asks what to say about a change, and where it goes. `does` is an action of
 * the driver that makes the commit. */
function askCommit({ client, node, places, place, branches, seen }: Changing, { title, label = 'Save', says, does, input, start = {}, more = [], done }: {
  title: string;
  /** What the button says. */
  label?: string;
  says: string;
  does: string;
  start?: Record<string, string>;
  input: (values: Record<string, unknown>) => Record<string, unknown>;
  more?: Parameters<typeof Form>[0]['fields'];
  /** Where to go, with the name of the branch it is on. */
  done: (branch: string, values: Record<string, unknown>) => void;
}): void {
  const here = `On ${place.name}`;
  show((close) => (
    <Dialog title={title} onClose={close} stays>
      <Form
        does={label} onCancel={close} start={{ ...start, where: here, branch: branchFor(place.path, branches) }}
        fields={[
          ...more,
          { id: 'message', name: 'What changed', holds: 'text', example: says },
          { id: 'where', name: 'Where', holds: { one_of: [here, APART] }, required: true },
          { id: 'branch', name: 'Name of the new branch', holds: 'text', when: (values) => values.where === APART },
        ]}
        onSave={async (values): Promise<Failed | undefined> => {
          const message = String(values.message ?? '').trim() || says;
          const apart = values.where === APART;
          const branch = apart ? String(values.branch ?? '').trim() : place.name;
          const call = (ref: string, action: string, sent: Record<string, unknown>) => client.do('call', { ref, action, input: sent }, { quiet: true }).done;
          try {
            if (apart) await call(node.ref, 'make_branch', { name: branch, from: place.name });
            await call(refInto(node.ref, pathOf({ name: branch, path: place.path })), does, { ...input(values), message, ...(seen && { seen }) });
            if (apart) {
              const { reply } = await call(node.ref, 'open_pull', { title: message, from: branch, into: place.name });
              close();
              say('Saved, and it asks for a review');
              setDraft(refInto(node.ref, pathOf(place)), null);
              go(places.toPull(String((reply as { id: string }).id)));
              return undefined;
            }
          } catch (e) {
            const why = e instanceof Error ? e.message : String(e);
            const field = e instanceof Problem && e.wrong.error === 'bad_input' ? e.wrong.field : '';
            if (e instanceof Problem && e.wrong.error === 'conflict') return { '': 'Somebody else changed this file meanwhile. Copy what you wrote, and open it again.' };
            return { [field === 'name' || field === 'from' ? 'branch' : field === 'to' ? 'to' : '']: why };
          }
          close();
          say(`Saved on ${branch}`);
          done(branch, values);
          return undefined;
        }}
      />
    </Dialog>
  ));
}

export const askSave = (it: Changing, text: string, done: () => void): void =>
  askCommit(it, { title: `Save ${endOf(it.place.path)}`, says: `Change ${it.place.path}`, does: 'write_file', input: () => ({ text }), done });

export const askRemove = (it: Changing): void =>
  askCommit(it, { title: `Remove ${endOf(it.place.path)}`, label: 'Remove', says: `Remove ${it.place.path}`, does: 'remove_file', input: () => ({}), done: (name) => go(it.places.to({ name, path: it.place.path.split('/').slice(0, -1).join('/') })) });

export const askMove = (it: Changing): void =>
  askCommit(it, {
    title: `Rename or move ${endOf(it.place.path)}`, label: 'Move', start: { to: it.place.path }, says: `Move ${it.place.path}`, does: 'move_file', input: ({ to }) => ({ to }),
    more: [{ id: 'to', name: 'New path', holds: 'text', required: true }],
    done: (name, { to }) => go(it.places.to({ name, path: String(to) })),
  });
