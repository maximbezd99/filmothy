// Pictures in one shade, made for the tests, and the size of any.
const zlib = require('zlib');

const crcs = [...Array(256).keys()].map((n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcs[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n >>> 0); return b; };

function png(w, h, shade = 120) {
  const part = (type, data) => { const b = Buffer.concat([Buffer.from(type), data]); return Buffer.concat([u32(data.length), b, u32(crc(b))]); };
  const row = Buffer.alloc(1 + w * 3, shade); row[0] = 0;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', Buffer.concat([u32(w), u32(h), Buffer.from([8, 2, 0, 0, 0])])),
    part('IDAT', zlib.deflateSync(Buffer.concat(Array(h).fill(row)))), part('IEND', Buffer.alloc(0))]);
}

/// Width and height, of a PNG or a JPEG.
function sizeOf(b) {
  if (b[0] === 137) return [b.readUInt32BE(16), b.readUInt32BE(20)];
  let at = 2;
  // To the frame's header, past the parts before it.
  while (!(b[at + 1] >= 0xc0 && b[at + 1] <= 0xc3)) at += 2 + b.readUInt16BE(at + 2);
  return [b.readUInt16BE(at + 7), b.readUInt16BE(at + 5)];
}

module.exports = { png, sizeOf };
