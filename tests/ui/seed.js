// Makes a large board, about like a real one: 658 items in 19 zones on one page.
const fs = require('fs'), path = require('path'), zlib = require('zlib');

const ITEMS = 658, ZONES = 19, AT_ONCE = 16;
const WORDS = 'harbor light before the storm, slow pan over wet stone – someone waits under a red awning and nobody speaks well-lit corridor'
  .split(' ');

const range = (count) => [...Array(count).keys()];

const CRC_TABLE = range(256).map((n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
  return n >>> 0;
});
function crc(bytes) {
  let c = 0xffffffff;
  for (const byte of bytes) c = CRC_TABLE[(c ^ byte) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

const uint32 = (n) => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(n);
  return bytes;
};

// `valueAt(x, y, c)`: how much red (c = 0), green (1) or blue (2) there is, up to 255.
function png(width, height, valueAt) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    return Buffer.concat([uint32(data.length), body, uint32(crc(body))]);
  };
  const bitDepth = 8, rgb = 2, header = Buffer.concat([uint32(width), uint32(height), Buffer.from([bitDepth, rgb, 0, 0, 0])]);
  const rowLength = 1 + width * 3, pixels = Buffer.alloc(height * rowLength);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) for (let c = 0; c < 3; c++) {
    pixels[y * rowLength + 1 + x * 3 + c] = valueAt(x, y, c);
  }
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  return Buffer.concat([
    signature, chunk('IHDR', header), chunk('IDAT', zlib.deflateSync(pixels)), chunk('IEND', Buffer.alloc(0)),
  ]);
}
const stripes = (hue) => (x, y, c) => 128 + 90 * Math.sin(x / 60 + y / (40 + c * 9) + hue + c * 2);

function textOf(n) {
  const words = range(2 + (n * 7) % 30).map((i) => WORDS[(n * 5 + i * 3) % WORDS.length]).join(' ');
  return words + (n % 9 === 0 ? '\n\nSecond part ' + n : '') + (n % 11 === 0 ? '\n' : '');
}

const zoneArea = (i) => ({ x: (i % 3) * 3300, y: Math.floor(i / 3) * 4600, w: 2900, h: 4200 });

exports.seed = async (base) => {
  const post = async (url, body, type = 'application/json') => {
    const response = await fetch(url, { method: 'POST', headers: { 'content-type': type }, body });
    if (!response.ok) throw Error(url + ' ' + await response.text());
    return response.json();
  };
  const board = `${base}/api/boards/${(await post(base + '/api/boards', '{"name":"large"}')).id}`;

  const images = range(8).map((i) => png([1200, 900, 640][i % 3], [800, 900, 960][i % 3], stripes(i)));
  const clip = fs.readFileSync(path.join(__dirname, '../files/clip.mp4'));
  const skippedBox = (i) => Buffer.from([0, 0, 0, 9, ...Buffer.from('free'), i]);   // (makes each clip a different MP4)
  const clips = range(6).map((i) => Buffer.concat([clip, skippedBox(i)]));

  const addItem = (n) => {
    const area = zoneArea(n % ZONES), place = Math.floor(n / ZONES);
    const x = area.x + 60 + (place % 5) * 560, y = area.y + 60 + Math.floor(place / 5) * 590;
    const kind = n % 13;
    if (kind < 7) return post(board + '/texts', JSON.stringify({ text: textOf(n), x, y, w: 300 + (n % 4) * 50, font: [22, 28, 28, 36][n % 4] }));
    const caption = n % 3 ? '&caption=' + encodeURIComponent(`Take ${n}, ${textOf(n % 5)}`) : '';
    const where = `&x=${x}&y=${y}&w=480${caption}`;
    if (kind < 11) return post(`${board}/images?name=v${n}.mp4${where}`, clips[n % 6], 'video/mp4');
    return post(`${board}/images?name=p${n}.png${where}`, images[n % 8], 'image/png');
  };
  for (const i of range(ZONES)) await post(board + '/zones', JSON.stringify({ tag: 'Scene ' + (i + 1), ...zoneArea(i) }));
  const left = range(ITEMS);
  await Promise.all(range(AT_ONCE).map(async () => { while (left.length) await addItem(left.shift()); }));

  // Taking the videos' stills changes the board: it stays put once they all have one.
  for (let i = 0; i < 600; i++) {
    const { items } = await (await fetch(board)).json();
    if (items.every((item) => item.kind !== 'video' || item.poster)) return;
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  throw Error('the videos got no stills in 2 minutes');
};
exports.png = png;
