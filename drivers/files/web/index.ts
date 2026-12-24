import { driver, endingOf } from '@node-black/app';
import { BookOpenText, File, FileAudio, FileCode, FileText, FileVideo, Folder, Image, NotebookText } from 'lucide-react';

const PICTURES = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'svg', 'heic']);
const ICONS = {
  md: NotebookText, rtf: NotebookText, txt: FileText, pdf: BookOpenText, mp4: FileVideo, mov: FileVideo, webm: FileVideo, mp3: FileAudio, wav: FileAudio, m4a: FileAudio,
  rs: FileCode, ts: FileCode, tsx: FileCode, js: FileCode, py: FileCode, go: FileCode, toml: FileCode, json: FileCode, yaml: FileCode, yml: FileCode, html: FileCode, css: FileCode, sh: FileCode,
} as const;

export const isPicture = (name: string): boolean => PICTURES.has(endingOf(name));

export default driver({
  id: 'files',
  kinds: {
    folder: { icon: Folder },
    file: {
      icon: File,
      iconOf: ({ name }) => (isPicture(name) ? Image : ((ICONS as Record<string, typeof File>)[endingOf(name)] ?? File)),
      lead: (node, address) => (isPicture(node.name) ? { picture: address() } : undefined),
      cover: (node, address) => (isPicture(node.name) ? address() : undefined),
      look: () => import('./src/look.tsx'),
    },
  },
});
