import { EmbedText, type KindEmbed, useOfNode } from '@node-black/app';
import { Embed } from '@node-black/ui';

/** Another note in the middle of a text, or what is under one of its headings. */
export default function NoteEmbed({ node, part }: KindEmbed) {
  const heading = part?.type === 'heading' ? part.id : undefined;
  return <Embed {...useOfNode(node)} note={heading}><EmbedText node={node} heading={heading} /></Embed>;
}
