// Draws the app icon, src/app/macos/icon.png (1024 x 1024): node src/app/macos/icon.js src/app/macos/icon.png
const zlib = require('zlib'), fs = require('fs');
const N = 1024, SS = 3;
const rr = (x0, y0, x1, y1, r) => (x, y) => { const cx = Math.max(x0 + r - x, 0, x - (x1 - r)), cy = Math.max(y0 + r - y, 0, y - (y1 - r)); const inX = Math.max(x0 - x, x - x1), inY = Math.max(y0 - y, y - y1); return cx > 0 && cy > 0 ? Math.hypot(cx, cy) - r : Math.max(inX, inY, cx > 0 || cy > 0 ? Math.max(cx, cy) - r : Math.max(inX, inY)); };
const tri = (a, b, c) => (x, y) => { const s = (p, q) => (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]); const d1 = s(a, b), d2 = s(b, c), d3 = s(c, a); return (d1 >= 0 && d2 >= 0 && d3 >= 0) || (d1 <= 0 && d2 <= 0 && d3 <= 0) ? -1 : 1; };
const circle = (cx, cy, r) => (x, y) => Math.hypot(x - cx, y - cy) - r;
const and = (f, g) => (x, y) => Math.max(f(x, y), g(x, y));
const hex = (h, a = 1) => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16), a];

const base = rr(100, 100, 924, 924, 185);
const pic = rr(205, 235, 565, 565, 34), vid = rr(470, 440, 830, 705, 34), note = rr(240, 620, 560, 830, 30);
const shadow = (f, dy, blur, a) => ({ shadow: true, f: (x, y) => f(x, y - dy), blur, a });
const layers = [
  shadow(base, 12, 22, .28),
  { f: base, c: (x, y) => { const t = (y - 100) / 824; return [245 - 10 * t, 243 - 11 * t, 239 - 13 * t, 1]; } },
  shadow(pic, 8, 16, .22), { f: pic, c: () => hex('#4a7cf7') },
  { f: and(pic, circle(470, 330, 42)), c: () => hex('#c7d6ff') },
  { f: and(pic, tri([180, 580], [350, 385], [520, 580])), c: () => hex('#2c58c9') },
  { f: and(pic, tri([380, 580], [480, 465], [600, 580])), c: () => hex('#3a6ae0') },
  shadow(note, 8, 16, .2), { f: note, c: () => hex('#ffffff') },
  ...[0, 1, 2].map((i) => ({ f: rr(285, 670 + i * 45, i === 2 ? 440 : 515, 688 + i * 45, 9), c: () => hex('#cfc9bf') })),
  shadow(vid, 8, 16, .24), { f: vid, c: () => hex('#f2a65a') },
  { f: circle(650, 572, 66), c: () => hex('#ffffff', .28) },
  { f: tri([628, 537], [628, 607], [688, 572]), c: () => hex('#ffffff') },
];
const px = Buffer.alloc(N * N * 4);
for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
  let out = [0, 0, 0, 0];
  const over = (c, a) => { const oa = a + out[3] * (1 - a); if (oa > 0) for (let k = 0; k < 3; k++) out[k] = (c[k] * a + out[k] * out[3] * (1 - a)) / oa; out[3] = oa; };
  for (const L of layers) {
    if (L.shadow) { const d = L.f(x + .5, y + .5); const a = L.a * Math.exp(-Math.max(d, 0) / L.blur) * (d < 0 ? 1 : 1); if (a > .002) over([20, 18, 15], a); continue; }
    if (L.f(x + .5, y + .5) > 3) continue;
    let cov = 0; for (let i = 0; i < SS; i++) for (let j = 0; j < SS; j++) if (L.f(x + (i + .5) / SS, y + (j + .5) / SS) <= 0) cov++;
    if (cov) { const c = L.c(x, y); over(c, c[3] * cov / (SS * SS)); }
  }
  px.set(out.map((v, k) => Math.round(k === 3 ? v * 255 : v)), (y * N + x) * 4);
}
const crcs = [...Array(256).keys()].map((n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = 0xffffffff; for (const v of b) c = crcs[(c ^ v) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n >>> 0); return b; };
const part = (t, d) => { const b = Buffer.concat([Buffer.from(t), d]); return Buffer.concat([u32(d.length), b, u32(crc(b))]); };
const rows = Buffer.concat([...Array(N).keys()].map((y) => Buffer.concat([Buffer.from([0]), px.subarray(y * N * 4, (y + 1) * N * 4)])));
fs.writeFileSync(process.argv[2], Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', Buffer.concat([u32(N), u32(N), Buffer.from([8, 6, 0, 0, 0])])), part('IDAT', zlib.deflateSync(rows, { level: 9 })), part('IEND', Buffer.alloc(0))]));
