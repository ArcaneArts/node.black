import { BookOpenText, File, FileAudio, FileCode, FileText, FileVideo, Globe, Image, NotebookText, Table } from 'lucide-react';
import type { What } from './what.ts';

export const ICONS: Readonly<Record<What, typeof File>> = { picture: Image, page: NotebookText, plain: FileText, code: FileCode, video: FileVideo, sound: FileAudio, pdf: BookOpenText, web: Globe, grid: Table, reading: FileText, other: File };
