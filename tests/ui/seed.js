// Makes a large board, about like a real one: 658 items in 19 zones on one page.
const fs = require('fs'), zlib = require('zlib'); const F = __dirname + '/../files/';

const crcs = [...Array(256).keys()].map((n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcs[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
function png(w, h, hue) {   // soft stripes in a color
  const part = (type, data) => { const b = Buffer.concat([Buffer.from(type), data]), n = Buffer.alloc(4), c = Buffer.alloc(4); n.writeUInt32BE(data.length); c.writeUInt32BE(crc(b)); return Buffer.concat([n, b, c]); };
  const head = Buffer.alloc(13), px = Buffer.alloc(h * (1 + w * 3)); head.writeUInt32BE(w); head.writeUInt32BE(h, 4); head[8] = 8; head[9] = 2;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) for (let c = 0; c < 3; c++) px[y * (1 + w * 3) + 1 + x * 3 + c] = 128 + 90 * Math.sin(x / 60 + y / (40 + c * 9) + hue + c * 2);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', head), part('IDAT', zlib.deflateSync(px)), part('IEND', Buffer.alloc(0))]);
}

const WORDS = 'harbor light before the storm, slow pan over wet stone – someone waits under a red awning and nobody speaks well-lit corridor'.split(' ');
const text = (n) => [...Array(2 + (n * 7) % 30)].map((_, i) => WORDS[(n * 5 + i * 3) % WORDS.length]).join(' ') + (n % 9 === 0 ? '\n\nSecond part ' + n : '') + (n % 11 === 0 ? '\n' : '');

exports.seed = async (base) => {
  const call = async (u, body, type = 'application/json') => { const r = await fetch(base + u, { method: 'POST', headers: { 'content-type': type }, body }); if (!r.ok) throw Error(u + ' ' + await r.text()); return r.json(); };
  await call('/api/create', '{"name":"large"}');
  const clip = fs.readFileSync(F + 'clip.mp4');
  const images = [...Array(8).keys()].map((i) => png([1200, 900, 640][i % 3], [800, 900, 960][i % 3], i));
  const free = (i) => Buffer.from([0, 0, 0, 9, ...Buffer.from('free'), i]);   // (an MP4 box that's skipped)
  const clips = [...Array(6).keys()].map((i) => Buffer.concat([clip, free(i)]));   // (different files)
  const zone = (i) => ({ x: (i % 3) * 3300, y: Math.floor(i / 3) * 4600, w: 2900, h: 4200 });
  const jobs = [...Array(19).keys()].map((i) => () => call('/api/zones', JSON.stringify({ tag: 'Scene ' + (i + 1), ...zone(i) })));
  for (let n = 0; n < 658; n++) jobs.push(async () => {
    const z = zone(n % 19), k = Math.floor(n / 19), x = z.x + 60 + (k % 5) * 560, y = z.y + 60 + Math.floor(k / 5) * 590;
    const kind = n % 13 < 7 ? 'text' : n % 13 < 11 ? 'video' : 'image', said = n % 3 ? '&caption=' + encodeURIComponent('Take ' + n + ', ' + text(n % 5)) : '';
    if (kind === 'text') return call('/api/texts', JSON.stringify({ text: text(n), x, y, w: 300 + (n % 4) * 50, font: [22, 28, 28, 36][n % 4] }));
    if (kind === 'image') return call(`/api/images?name=p${n}.png&x=${x}&y=${y}&w=480${said}`, images[n % 8], 'image/png');
    return call(`/api/images?name=v${n}.mp4&x=${x}&y=${y}&w=480${said}`, clips[n % 6], 'video/mp4');
  });
  for (const j of jobs.splice(0, 19)) await j();
  await Promise.all([...Array(16)].map(async () => { while (jobs.length) await jobs.shift()(); }));
  // The server takes the videos' stills: the board is ready (and stays put) once they all have one.
  for (let i = 0; i < 600; i++) {
    const b = await (await fetch(base + '/api/board')).json();
    if (b.items.every((i) => i.kind !== 'video' || i.poster)) return;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw Error('the videos got no stills in 2 minutes');
};
