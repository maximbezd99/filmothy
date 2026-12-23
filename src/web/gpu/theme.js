// The page's colors and font (ui/base.css), as the graphics card and the cards need them.

const dark = matchMedia('(prefers-color-scheme: dark)');

export let theme = {};   // { bg, dot, ink, ink2, surface, accent: '#rrggbb', dark, font }

export function followTheme(changed) {
  read();
  dark.addEventListener('change', () => { read(); changed(); });
}

function read() {
  const css = getComputedStyle(document.documentElement), v = (name) => css.getPropertyValue(name).trim();
  theme = {
    bg: v('--bg'), dot: v('--dot'), ink: v('--ink'), ink2: v('--ink-2'), surface: v('--surface'), accent: v('--accent'),
    dark: dark.matches, font: getComputedStyle(document.body).fontFamily,
  };
}

// '#rrggbb' -> [r, g, b], 0..1
const known = new Map();
export function rgb(color) {
  let v = known.get(color);
  if (!v) {
    const n = parseInt(color.slice(1), 16);
    v = color.length === 7 && n >= 0 ? [(n >> 16) / 255, (n >> 8 & 255) / 255, (n & 255) / 255] : [.5, .5, .5];
    known.set(color, v);
  }
  return v;
}

// `share` of color `a`, the rest of `b`.
export const mix = (a, b, share) => { const q = rgb(b); return rgb(a).map((v, i) => v * share + q[i] * (1 - share)); };
