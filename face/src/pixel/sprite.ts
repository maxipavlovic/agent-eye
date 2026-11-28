/**
 * Pixel art authored as text: one string per row, one character per pixel.
 * The palette maps characters to colours; '.' and ' ' (and any unmapped char) are transparent.
 * Colours may be CSS variables (e.g. 'var(--ink)') when drawn inline with <Pix>.
 */
export type Rows = readonly string[];
export type Palette = Readonly<Record<string, string>>;

export function size(rows: Rows): { w: number; h: number } {
  return { w: Math.max(0, ...rows.map((r) => r.length)), h: rows.length };
}

/** SVG <rect>s for one frame, horizontal runs merged, shifted by dx. */
export function rects(rows: Rows, pal: Palette, dx = 0): string {
  let out = '';
  rows.forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      const ch = row[x]!;
      let run = 1;
      while (x + run < row.length && row[x + run] === ch) run++;
      const fill = pal[ch];
      if (fill) out += `<rect x="${x + dx}" y="${y}" width="${run}" height="1" fill="${fill}"/>`;
      x += run;
    }
  });
  return out;
}

export function svg(rows: Rows, pal: Palette): string {
  const { w, h } = size(rows);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" shape-rendering="crispEdges">${rects(rows, pal)}</svg>`;
}

/** FNV-1a: a stable 32-bit number from a string (e.g. a session id). */
export function hash(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

/** mulberry32: a small seeded random generator returning [0, 1). */
export function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
