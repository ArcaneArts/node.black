import { BookOpenText, File, FileAudio, FileCode, FileText, FileVideo, Globe, Image, NotebookText } from 'lucide-react';
import type { What } from './what.ts';

export const ICONS: Readonly<Record<What, typeof File>> = { picture: Image, page: NotebookText, plain: FileText, code: FileCode, video: FileVideo, sound: FileAudio, pdf: BookOpenText, web: Globe, reading: FileText, other: File };
