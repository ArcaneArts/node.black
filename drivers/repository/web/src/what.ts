// What a file is, by its name.

const PICTURES = /\.(png|jpe?g|gif|webp|avif|svg|ico|bmp)$/i;
const PAGES = /\.(md|markdown)$/i;

export const isPicture = (path: string): boolean => PICTURES.test(path);
export const isPage = (path: string): boolean => PAGES.test(path);
