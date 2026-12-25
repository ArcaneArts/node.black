// The library has no types of its own, and `draw.ts` says what it needs of it.
declare module 'react-reconciler' {
  const make: (host: never) => unknown;
  export default make;
}
declare module 'react-reconciler/constants.js' {
  export const ConcurrentRoot: number;
  export const DefaultEventPriority: number;
}
