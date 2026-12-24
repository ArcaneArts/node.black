// Drawn harbors that stand in for photographs. The same seed always gives the
// same picture.

function numbers(seed: number) {
  let n = (seed + 1) * 0x9e3779b1;
  return () => {
    n = Math.imul(n ^ (n >>> 15), 0x2c1b3c6d);
    n = Math.imul(n ^ (n >>> 12), 0x297a2d39);
    n ^= n >>> 15;
    return (n >>> 0) / 0xffffffff;
  };
}

const SKIES = [
  ['#1b2440', '#c4694f', '#f3b27a'],
  ['#20344a', '#6f93a8', '#dfe3d3'],
  ['#2a2038', '#8a4e6d', '#f0a48a'],
  ['#16323a', '#4f9189', '#e9d9a6'],
  ['#2b2d3a', '#7b7f95', '#e7c9b4'],
  ['#0f2747', '#3d74a6', '#f5d7a1'],
] as const;

export interface Done {
  /** What an earlier version of a picture had wrong with it. */
  crooked?: boolean;
  dull?: boolean;
}

export function art(seed: number, { crooked = false, dull = false }: Done = {}): string {
  const next = numbers(seed);
  const [top, middle, low] = SKIES[Math.floor(next() * SKIES.length)] ?? SKIES[0];
  const sun = { x: 70 + next() * 260, y: 96 + next() * 52, r: 10 + next() * 16 };
  const water = 186 + next() * 18;
  const hills = [0, 1, 2].map((layer) => {
    const height = 62 - layer * 17;
    const a = next() * 6;
    const b = next() * 6;
    const points = Array.from({ length: 21 }, (_, i) => {
      const x = i * 20;
      const wave = Math.sin(x / (70 - layer * 14) + a) * 0.6 + Math.sin(x / (31 - layer * 5) + b) * 0.3;
      return `${x},${(water - height * (0.55 + wave * 0.45)).toFixed(1)}`;
    });
    return `<path d="M0,${water} L${points.join(' L')} L400,${water} Z" fill="${top}" opacity="${0.34 + layer * 0.24}"/>`;
  });
  const masts = Array.from({ length: 5 }, () => ({ x: 30 + next() * 340, h: 18 + next() * 34 }));
  const glow = Array.from({ length: 9 }, (_, i) => `<rect x="${sun.x - 6 - i * 3}" y="${water + 6 + i * 9}" width="${12 + i * 6}" height="2" rx="1" fill="#fff4dc" opacity="${0.55 - i * 0.05}"/>`);
  const boats = masts.map(({ x, h }) => `<g fill="${top}"><rect x="${x}" y="${water + 8 - h}" width="1.6" height="${h}"/><path d="M${x - 11},${water + 6} h24 l-5,7 h-14 Z"/></g>`);
  const stops = (all: readonly (readonly [number, string])[]) => all.map(([at, color]) => `<stop offset="${at}" stop-color="${color}"/>`).join('');
  const drawn = `<rect width="400" height="300" fill="url(#s)"/><circle cx="${sun.x}" cy="${sun.y}" r="${sun.r * 2.6}" fill="${low}" opacity="0.25"/><circle cx="${sun.x}" cy="${sun.y}" r="${sun.r}" fill="#fff4dc"/>${hills.join('')}<rect y="${water}" width="400" height="${300 - water}" fill="url(#w)"/>${glow.join('')}${boats.join('')}`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" width="1600" height="1200" preserveAspectRatio="xMidYMid slice"><defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1">${stops([[0, top], [0.45, middle], [0.66, low]])}</linearGradient><linearGradient id="w" x1="0" y1="0" x2="0" y2="1">${stops([[0, low], [0.35, middle], [1, top]])}</linearGradient><filter id="d"><feColorMatrix type="saturate" values="0.5"/></filter></defs><g${dull ? ' filter="url(#d)" opacity="0.86"' : ''}${crooked ? ' transform="rotate(-3.2 200 150) translate(-26 -19.5) scale(1.13)"' : ''}>${drawn}</g></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
