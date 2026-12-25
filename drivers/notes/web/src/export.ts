// A note as a web page that needs nothing else, and as paper or a PDF.

import { download, type Links, nameFor, textHosts, titleOf, toRef } from '@node-black/app';
import { type Client, type Entry, isRef } from '@node-black/client';
import { printPaper, toPaper } from '@node-black/editor';
import { say } from '@node-black/ui';

/** The whole note in one file. Its pictures come along, and links to other things
 * here lead back here. `links` is `useLinks()`. */
export async function paperOf(client: Client, links: Links, node: Entry, title: string): Promise<string> {
  const text = (await client.ask('read', { ref: node.ref })).text ?? '';
  const { picture } = textHosts(client, node);
  return toPaper(text, {
    title,
    picture: async (address) => {
      const from = await picture?.(address);
      return from ? (await fetch(from)).blob() : null;
    },
    link: (address) => (isRef(address) ? links.to(toRef(address)) : address),
  });
}

export async function saveAsPage(client: Client, links: Links, node: Entry, title: string): Promise<void> {
  const address = URL.createObjectURL(new Blob([await paperOf(client, links, node, title)], { type: 'text/html' }));
  const name = `${titleOf(nameFor(title))}.html`;
  download(address, name);
  setTimeout(() => URL.revokeObjectURL(address), 60_000);
  say(`Saved as ${name}`);
}

export const print = async (client: Client, links: Links, node: Entry, title: string): Promise<void> => printPaper(await paperOf(client, links, node, title), title);
