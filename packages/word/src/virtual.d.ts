declare module 'virtual:word-frame' {
  /** Where the script of the frame is. */
  export const script: string;
  /** Fonts and the program that shapes letters, by name. */
  export const assets: Readonly<Record<string, string>>;
}
