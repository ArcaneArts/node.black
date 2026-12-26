// A text in a quick look. Whoever may change it types right where they read, with
// everybody else who is in it, and it saves by itself, as on its page. Comments and
// history are on the page.

import { type Entry, useGoing } from '@node-black/client';
import { type Editor, EditorBar } from '@node-black/editor';
import { Canvas, QuickPage, Status } from '@node-black/ui';
import { useState } from 'react';
import { type Saving, type TextKind, Words } from './words.tsx';

export interface TextQuickProps {
  node: Entry;
  what: TextKind;
  /** Once the text is there, and after every change. `typed` is whether somebody made
   * it here. */
  onText?: (text: string, typed: boolean) => void;
}

const NONE = [] as const;
const nothing = () => {};

export function TextQuick({ node, what, onText }: TextQuickProps) {
  const { online } = useGoing();
  const can = node.rev !== null && !node.trashed && (node.level === 'write' || node.level === 'admin');
  const [saving, setSaving] = useState<Saving>('saved');
  const [editor, setEditor] = useState<Editor | null>(null);
  const flows = what === 'page' || what === 'rich';
  return (
    <QuickPage
      room={flows ? 'reading' : 'under'}
      tools={saving !== 'saved' && <Status live={saving === 'stuck' ? { tone: 'trouble', text: 'Not saved' } : !online ? { tone: 'attention', text: 'Waiting to send' } : { tone: 'quiet', text: 'Saving' }} />}
      foot={editor && flows && <Canvas reason="The buttons of the editor" label="Looks"><EditorBar editor={editor} /></Canvas>}
    >
      <Words node={node} what={what} can={can} past={undefined} before={undefined} onSaving={setSaving} onEditor={setEditor} marks={NONE} chosen={null} onTalk={nothing} {...(onText && { onText })} />
    </QuickPage>
  );
}
