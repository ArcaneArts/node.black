import type { KindQuick } from '@node-black/app';
import { nodeOf, partOf, refOf, useAsk, useNode } from '@node-black/client';
import { Loading, Nothing, QuickPage } from '@node-black/ui';
import { AnswerText } from './answer.tsx';
import { numberIn } from './answers.ts';

/** One answer, where it is listed below its form. */
export default function AnswerQuick({ node }: KindQuick) {
  const at = partOf(node.ref);
  const { data: form } = useNode(refOf(nodeOf(node.ref)));
  const number = at.kind === 'path' ? numberIn(at.path) : null;
  const { data, loading } = useAsk('query', form && number !== null ? { ref: form.ref, query: { kind: 'answer', only: [{ field: 'at', is: 'equal', value: number }], limit: 1 } } : null);
  const answer = data?.items[0];
  if (form && answer) return <QuickPage room="reading"><AnswerText node={form} answer={answer} /></QuickPage>;
  return <QuickPage>{!form || loading ? <Loading as="page" /> : <Nothing title="This answer is not there any more" />}</QuickPage>;
}
