/** Phones and tablets show the first page of a PDF in a frame, or nothing. */
export const framesPdf = (): boolean => navigator.pdfViewerEnabled !== false && !matchMedia('(pointer: coarse)').matches;
