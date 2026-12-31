// A file sent in parts: on the board once, and whole, whatever is lost on the way.
const { test } = require('node:test'), fs = require('fs'), crypto = require('crypto');
const { setup, file, png, assert } = require('./helpers');
const t = setup({ name: 'parts' });

const CLIP = file('clip.mp4'), PIECE = Math.ceil(CLIP.length / 5), WRONG_KIND = Buffer.alloc(9000, 'words ');
const made = () => crypto.randomBytes(8).toString('hex');
const url = (upload, from, size = CLIP.length, more = '') => `/images?name=film&upload=${upload}&from=${from}&size=${size}${more}`;
const send = (upload, from, to = from + PIECE, more) => t.post(url(upload, from, CLIP.length, more), CLIP.subarray(from, to));
const items = async () => (await t.get('/items?all=true')).items.length;
const left = () => fs.readdirSync(t.folder('parts', '.incoming'));

test('in parts, it’s the same file as sent whole', async () => {
  const id = made();
  for (let n = 0; n < 4; n++) assert.deepEqual(await send(id, n * PIECE), { received: (n + 1) * PIECE });
  assert.equal(await items(), 0);
  const it = await send(id, 4 * PIECE, undefined, '&x=7&y=9&caption=Take%201');
  assert.deepEqual([it.kind, it.x, it.y, it.caption, it.iw], ['video', 7, 9, 'Take 1', 640]);
  assert.ok(fs.readFileSync(t.folder('parts', it.file)).equals(CLIP)); assert.deepEqual(left(), []);
  assert.equal((await t.post(url(made(), 0, 0 + png(9, 9).length), png(9, 9))).kind, 'image', 'in one part');
});

test('a part sent again changes nothing, and nor does a restart', async () => {
  const id = made(), before = await items();
  await send(id, 0); await send(id, PIECE); await send(id, PIECE); await send(id, 0, 2 * PIECE);
  await t.restart();
  await send(id, 2 * PIECE, 4 * PIECE);
  const last = await Promise.all([send(id, 4 * PIECE), send(id, 4 * PIECE), send(id, 4 * PIECE)]);
  assert.equal(new Set(last.map((i) => i.id)).size, 1); assert.equal(await items(), before + 1);
  assert.ok(fs.readFileSync(t.folder('parts', last[0].file)).equals(CLIP));
});

test('what can’t be right is refused', async () => {
  const id = made(), part = CLIP.subarray(0, PIECE), before = await items();
  const no = (status, about, at, body = part) => t.refused(status, about, 'POST', at, body);
  await no(412, /only 0 bytes/, url(id, PIECE));
  await send(id, 0); await no(412, new RegExp(`only ${PIECE} bytes`), url(id, 2 * PIECE));
  await no(400, /lies inside the file/, url(id, CLIP.length - 5)); await no(400, /lies inside/, url(id, '18446744073709551615'));
  await no(400, /at least a byte/, url(id, 0), Buffer.alloc(0));
  await no(400, /too large: 200 MB at most/, url(made(), 0, 200 * 1024 * 1024 + 1));
  assert.ok((await t.post(url(made(), 0, 200 * 1024 * 1024), part)).received);
  await no(422, /not a supported/, url(made(), 0, 1e6), WRONG_KIND); await no(422, /not a supported/, url(made(), 0, 0), Buffer.alloc(0));
  for (const bad of ['../../../x', 'short', 'a%2Fbcdefghij', 'x'.repeat(65)]) await no(400, /letters and digits/, url(bad, 0));
  await no(400, /all three/, '/images?upload=abcdefgh12'); await no(400, /all three/, '/images?from=0&size=5');
  assert.equal(await items(), before);
});
