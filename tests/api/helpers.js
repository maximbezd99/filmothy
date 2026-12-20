// What the API and MCP tests share. Each file starts its own board: `const t = setup(...)`.
const { before, after } = require('node:test'), assert = require('node:assert/strict');
const fs = require('fs'), os = require('os'), path = require('path'), zlib = require('zlib');
const board = require('../lib/board'), openrouter = require('../lib/openrouter');

const FILES = path.join(__dirname, '../files/');
const file = (name) => fs.readFileSync(FILES + name);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/// Starts a board server before the tests and stops it after them. `key: ''`: not connected
/// to OpenRouter. `models`, `elsewhere`: see ../lib/openrouter.js; may be functions.
function setup({ name, key = openrouter.KEY, models, elsewhere } = {}) {
  const t = {};
  const start = async () => { t.server = await board.serve({ library: t.library, config: t.config, openrouter: t.openrouter.base, key, pollMs: 60 }); t.base = t.server.base; };

  // One request -> { status, body, headers }
  t.call = async (method, url, body, headers = {}) => {
    const raw = body === undefined || typeof body === 'string' || Buffer.isBuffer(body);
    const r = await fetch(t.base + url, { method, headers: { ...(raw ? {} : { 'content-type': 'application/json' }), ...headers }, body: raw ? body : JSON.stringify(body) });
    const bytes = Buffer.from(await r.arrayBuffer());
    let parsed = bytes;
    if (/json/.test(r.headers.get('content-type'))) parsed = JSON.parse(bytes.toString());
    return { status: r.status, body: parsed, headers: r.headers };
  };
  // ... that must work -> body
  for (const m of ['GET', 'POST', 'PUT', 'PATCH', 'DELETE']) t[m.toLowerCase()] = async (url, body) => {
    const r = await t.call(m, url, body);
    assert.equal(r.status, 200, `${m} ${url}: ${r.status} ${JSON.stringify(r.body).slice(0, 300)}`);
    return r.body;
  };
  // ... that must be refused, saying why
  t.refused = async (status, about, method, url, body) => {
    const r = await t.call(method, url, body);
    assert.equal(r.status, status, `${method} ${url}: ${r.status} ${JSON.stringify(r.body).slice(0, 300)}`);
    assert.match(r.body.error, about);
  };

  let id = 0;
  t.called = new Set();
  t.rpc = async (message, headers = {}) => t.call('POST', '/mcp', typeof message === 'string' ? message : JSON.stringify(message), { 'content-type': 'application/json', accept: 'application/json, text/event-stream', ...headers });
  // One tool call -> its result as it came
  t.tool = async (name, args = {}) => {
    t.called.add(name);
    const r = await t.rpc({ jsonrpc: '2.0', id: ++id, method: 'tools/call', params: { name, arguments: args } });
    assert.equal(r.body.id, id);
    return r.body.result;
  };
  // ... that must work -> its answer
  t.mcp = async (name, args) => {
    const r = await t.tool(name, args);
    assert.ok(!r.isError, `${name}: ${r.content[0].text}`);
    return JSON.parse(r.content[0].text);
  };
  t.mcpRefused = async (about, name, args) => {
    const r = await t.tool(name, args);
    assert.equal(r.isError, true, `${name} should be refused`);
    assert.match(r.content[0].text, about);
  };

  t.text = (text, place = {}) => t.post('/api/texts', { text, ...place });
  t.upload = (bytes, query = '') => t.post('/api/images?' + query, bytes);
  t.item = async (i) => (await t.get('/api/items/' + i));
  // A video once the server has taken its keyframes (or found it can't: `frames: []`)
  t.looked = async (id) => {
    for (let i = 0; i < 200; i++) { const it = await t.item(id); if (it.frames) return it; await wait(50); }
    assert.fail(`no keyframes from ${id} after 10 s`);
  };
  t.ids = async (query = '') => (await t.get('/api/items?' + query)).items.map((i) => i.id);
  t.folder = (...p) => path.join(t.library, ...p);
  t.restart = async () => { await t.server.stop(); await start(); };
  t.stop = () => t.server.stop();
  t.start = start;

  before(async () => {
    board.build();
    t.tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'moodboard-api-'));
    t.library = path.join(t.tmp, 'library'); t.config = path.join(t.tmp, 'config');
    t.openrouter = await openrouter.start({ models, elsewhere: typeof elsewhere === 'function' ? await elsewhere() : elsewhere });
    await start();
    if (name) await t.post('/api/create', { name });
  });
  after(async () => {
    await t.server?.stop(); t.openrouter?.close();
    if (t.tmp) fs.rmSync(t.tmp, { recursive: true, force: true });
  });
  return t;
}

// ---------- files to add ----------

const crcs = [...Array(256).keys()].map((n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcs[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n >>> 0); return b; };

function png(w, h, shade = 120) {
  const part = (type, data) => { const b = Buffer.concat([Buffer.from(type), data]); return Buffer.concat([u32(data.length), b, u32(crc(b))]); };
  const row = Buffer.alloc(1 + w * 3, shade); row[0] = 0;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', Buffer.concat([u32(w), u32(h), Buffer.from([8, 2, 0, 0, 0])])),
    part('IDAT', zlib.deflateSync(Buffer.concat(Array(h).fill(row)))), part('IEND', Buffer.alloc(0))]);
}

/// The headers of an MP4 of 1280 x 720 and 5.5 s; `turned`: filmed upright on a phone.
function mp4({ turned = false, brand = 'isom' } = {}) {
  const box = (kind, ...body) => { const b = Buffer.concat(body); return Buffer.concat([u32(b.length + 8), Buffer.from(kind), b]); };
  const mvhd = Buffer.alloc(100); mvhd.writeUInt32BE(1000, 12); mvhd.writeUInt32BE(5500, 16);
  const tkhd = Buffer.alloc(84); tkhd.writeUInt32BE(0x10000, turned ? 44 : 40); tkhd.writeUInt32BE(1280 * 65536, 76); tkhd.writeUInt32BE(720 * 65536, 80);
  const hdlr = Buffer.alloc(24); hdlr.write('vide', 8);
  // the video data first, as many encoders write it
  return Buffer.concat([box('ftyp', Buffer.from(brand + '\0\0\0\0isom')), box('mdat', Buffer.alloc(50, 7)), box('moov', box('mvhd', mvhd), box('trak', box('tkhd', tkhd), box('mdia', box('hdlr', hdlr))))]);
}

module.exports = { setup, file, wait, png, mp4, assert, KEY: openrouter.KEY, SIGNED_IN_KEY: openrouter.SIGNED_IN_KEY };
