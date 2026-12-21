// How quick the server is on a large board, over HTTP, as pages and assistants use it.
//
//   node tests/speed/bench.js BIN [ITEMS=3000]                 one JSON line of medians (ms)
//   node tests/speed/bench.js --compare OLD NEW [ITEMS] [RUNS=3]   the two side by side
//
// The board (images, texts, videos, zones, keyframes, search vectors) is made the first
// time for each size and kept in target/speed-boards/: later runs copy it and take a
// minute or less. --compare runs OLD and NEW in turn and exits with 1 if NEW is slower
// at anything by more than 20% (and 2 ms). PERF=file records a profile of the server.
const fs = require('fs'), os = require('os'), path = require('path'), zlib = require('zlib');
const ROOT = path.join(__dirname, '../..');
const board = require(ROOT + '/tests/lib/board'), openrouter = require(ROOT + '/tests/lib/openrouter');
const FILES = ROOT + '/tests/files/';

const crcs = [...Array(256).keys()].map((n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcs[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n >>> 0); return b; };
function png(w, h, shade) {
  const part = (type, data) => { const b = Buffer.concat([Buffer.from(type), data]); return Buffer.concat([u32(data.length), b, u32(crc(b))]); };
  const row = Buffer.alloc(1 + w * 3, shade); row[0] = 0;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', Buffer.concat([u32(w), u32(h), Buffer.from([8, 2, 0, 0, 0])])),
    part('IDAT', zlib.deflateSync(Buffer.concat(Array(h).fill(row)))), part('IEND', Buffer.alloc(0))]);
}
const WORDS = 'harbor light before the storm, slow pan over wet stone – someone waits under a red awning and nobody speaks well-lit corridor'.split(' ');
const text = (n) => [...Array(2 + (n * 7) % 30)].map((_, i) => WORDS[(n * 5 + i * 3) % WORDS.length]).join(' ') + (n % 9 === 0 ? '\n\nSecond part ' + n : '');
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const median = (a) => { a = [...a].sort((x, y) => x - y); return a[Math.floor(a.length / 2)]; };

async function bench(BIN, N) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'mb-bench-')), library = path.join(tmp, 'lib'), config = path.join(tmp, 'cfg');
  const dir = path.join(library, 'big');
  // (a board prepared once per size and copied for each run)
  const PREP = path.join(ROOT, 'target/speed-boards', String(N)), prepared = fs.existsSync(PREP);
  if (prepared) fs.cpSync(PREP, dir, { recursive: true });
  else for (const d of ['images', 'videos', 'texts']) fs.mkdirSync(path.join(dir, d), { recursive: true });
  const clip = fs.readFileSync(FILES + 'clip.mp4');
  const nVid = Math.round(N * 0.1), nTxt = Math.round(N * 0.35), nImg = N - nVid - nTxt;
  if (!prepared) for (let i = 0; i < nImg; i++) fs.writeFileSync(path.join(dir, 'images', `p${i}.png`), png(40 + (i % 7), 30 + (i % 5), i % 250));
  if (!prepared) for (let i = 0; i < nTxt; i++) fs.writeFileSync(path.join(dir, 'texts', `t${i}.md`), text(i));
  // (different files: a skipped MP4 box at the end)
  if (!prepared) for (let i = 0; i < nVid; i++) fs.writeFileSync(path.join(dir, 'videos', `v${i}.mp4`), Buffer.concat([clip, Buffer.from([0, 0, 0, 12, ...Buffer.from('free'), i & 255, i >> 8, 0, 0])]));

  const or = await openrouter.start({});
  const s = await board.serve({ bin: BIN, library, config, openrouter: or.base, key: openrouter.KEY, log: process.env.KEEPLOG || path.join(tmp, 'server.log') });
  const B = s.base;
  const call = async (method, u, body) => {
    const r = await fetch(B + u, { method, headers: { 'content-type': 'application/json', 'accept-encoding': 'identity' }, body: body === undefined ? undefined : JSON.stringify(body) });
    const t = await r.text(); if (!r.ok) throw Error(`${method} ${u}: ${r.status} ${t.slice(0, 200)}`); return t;
  };
  const t0 = Date.now();
  await call('POST', '/api/open', { name: 'big' });
  const openMs = Date.now() - t0;
  // Zones and tags, pages, like a real board.
  if (!prepared) for (let z = 0; z < 20; z++) await call('POST', '/api/zones', { tag: 'Scene ' + z, x: (z % 5) * 3000, y: Math.floor(z / 5) * 3000, w: 2800, h: 2800 });
  if (!prepared) await call('POST', '/api/pages', { name: 'Second' });
  let b = JSON.parse(await call('GET', '/api/board'));
  // Spread the items over the zones.
  const ids = b.items.map((i) => i.id);
  if (!prepared) await Promise.all([...Array(8)].map(async (_, w) => { for (let k = w; k < ids.length; k += 8) await call('PATCH', '/api/items/' + ids[k], { x: (k % 100) * 150, y: Math.floor(k / 100) * 400 }); }));
  // Wait for keyframes and for search to settle.
  for (let i = 0; i < 1200; i++) {
    b = JSON.parse(await call('GET', '/api/board'));
    const st = JSON.parse(await call('POST', '/api/sync'));
    if (b.items.every((i) => i.kind !== 'video' || i.poster) && !st.indexing) break;
    await wait(500);
  }
  const ready = b.items.filter((i) => i.kind !== 'video' || i.poster).length;
  if (!prepared && ready === b.items.length) fs.cpSync(dir, PREP, { recursive: true });
  if (!prepared) console.error(`(the board of ${N} is kept in ${path.relative(process.cwd(), PREP)}: later runs are quicker)`);

  let perf;
  if (process.env.PERF) { perf = require('child_process').spawn('perf', ['record', '-F', '1999', '--call-graph', 'fp', '-o', process.env.PERF, '-p', String(s.process.pid)], { stdio: 'ignore' }); await wait(500); }
  const time = async (n, f) => { const out = []; for (let i = 0; i < n; i++) { const a = process.hrtime.bigint(); await f(i); out.push(Number(process.hrtime.bigint() - a) / 1e6); } return +median(out).toFixed(3); };
  const r = { items: b.items.length, ready, open_ms: openMs };
  const bytes = (await call('GET', '/api/board')).length;
  r.board_kb = Math.round(bytes / 1024);
  r.state = await time(15, () => call('GET', '/api/state'));
  r.board = await time(15, () => call('GET', '/api/board'));
  let k = 0;
  // The steady state of a live board: one item moves, every open page asks what changed.
  r.move = await time(40, () => call('PATCH', '/api/items/' + ids[(k++ * 37) % ids.length], { x: k * 3, y: 7 }));
  r.since = await time(40, async () => {
    const rev = JSON.parse(await call('POST', '/api/sync')).rev;
    await call('PATCH', '/api/items/' + ids[(k++ * 37) % ids.length], { x: k * 3, y: 9 });
    const a = process.hrtime.bigint();
    await call('GET', '/api/board?since=' + rev);
    return Number(process.hrtime.bigint() - a) / 1e6;
  });
  // (the line above measured move+since; measure since alone)
  const sinceAlone = [];
  for (let i = 0; i < 40; i++) {
    const rev = JSON.parse(await call('POST', '/api/sync')).rev;
    await call('PATCH', '/api/items/' + ids[(k++ * 37) % ids.length], { x: k * 3, y: 9 });
    const a = process.hrtime.bigint(); await call('GET', '/api/board?since=' + rev); sinceAlone.push(Number(process.hrtime.bigint() - a) / 1e6);
  }
  r.since = +median(sinceAlone).toFixed(3);
  r.sync = await time(40, () => call('POST', '/api/sync'));
  await wait(1000);
  // (a second later: a folder looked through every second would be now)
  const rs = []; for (let i = 0; i < 6; i++) { await wait(950); const a = process.hrtime.bigint(); await call('POST', '/api/sync'); rs.push(Number(process.hrtime.bigint() - a) / 1e6); } r.sync_rescan = +median(rs).toFixed(3);
  // A text edited by another program: how soon a page waiting for changes hears of it.
  const texts = b.items.filter((i) => i.kind === 'text');
  const edits = [];
  for (let i = 0; i < 5; i++) {
    const rev = JSON.parse(await call('POST', '/api/sync')).rev;
    const heard = call('POST', '/api/sync?wait=' + rev);
    await wait(300);
    const a = process.hrtime.bigint();
    fs.writeFileSync(path.join(dir, texts[i * 7 % texts.length].file), 'edited elsewhere ' + i);
    await heard;
    edits.push(Number(process.hrtime.bigint() - a) / 1e6);
  }
  r.outside_edit = +median(edits).toFixed(1);
  r.item = await time(40, (i) => call('GET', '/api/items/' + ids[i * 13 % ids.length]));
  r.items_tag = await time(15, () => call('GET', '/api/items?tag=Scene%203'));
  const rpc = (name, args) => call('POST', '/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } });
  r.mcp_get_page = await time(15, () => rpc('get_page', { tag: 'Scene 3' }));
  r.mcp_get_board = await time(15, () => rpc('get_board', {}));
  r.search = await time(15, (i) => call('GET', '/api/search?q=' + encodeURIComponent(['storm', 'harbor light', 'red awning'][i % 3])));
  r.add_text = await time(15, (i) => call('POST', '/api/texts', { text: 'bench ' + i, zone: 'Scene 4' }));
  // A burst: 50 moves while 3 pages keep up with since=.
  const a = Date.now();
  let rev = JSON.parse(await call('POST', '/api/sync')).rev;
  for (let i = 0; i < 50; i++) {
    await call('PATCH', '/api/items/' + ids[i * 11 % ids.length], { x: i, y: i });
    const got = await Promise.all([0, 1, 2].map(() => call('GET', '/api/board?since=' + rev)));
    rev = JSON.parse(got[0]).rev;
  }
  r.burst_50_moves_3_pages_ms = Date.now() - a;
  if (perf) { perf.kill('SIGINT'); await new Promise((ok) => perf.on('exit', ok)); }
  await s.stop(); or.close();
  fs.rmSync(tmp, { recursive: true, force: true });
  return r;
}

// OLD and NEW in turn, `runs` times each: the median of each measure, side by side.
async function compare(oldBin, newBin, n, runs) {
  // (the board is made first, so that no run is timed while it's made)
  if (!fs.existsSync(path.join(ROOT, 'target/speed-boards', String(n)))) await bench(newBin, n);
  const got = { old: [], new: [] };
  for (let k = 0; k < runs; k++) {
    for (const [name, bin] of [['old', oldBin], ['new', newBin]]) {
      console.error(`${name}, run ${k + 1} of ${runs}…`);
      got[name].push(await bench(bin, n));
    }
  }
  const keys = Object.keys(got.new[0]).filter((k) => !['items', 'ready', 'board_kb'].includes(k));
  let worse = 0;
  console.log(`${n} items, median of ${runs} run(s), ms\n${'measure'.padEnd(28)}${'old'.padStart(10)}${'new'.padStart(10)}  change`);
  for (const k of keys) {
    const [a, b] = ['old', 'new'].map((w) => median(got[w].map((r) => r[k])));
    // (timings of a few ms vary by a third from run to run: only more than that counts)
    const bad = b > a * 1.2 && b - a > 2;
    worse += bad;
    console.log(`${k.padEnd(28)}${a.toFixed(1).padStart(10)}${b.toFixed(1).padStart(10)}  ${((b / a - 1) * 100).toFixed(0).padStart(5)}%${bad ? '  slower' : ''}`);
  }
  return worse;
}

(async () => {
  const args = process.argv.slice(2);
  if (args[0] === '--compare') {
    const [, oldBin, newBin, n = 3000, runs = 3] = args;
    process.exit(await compare(oldBin, newBin, +n, +runs) ? 1 : 0);
  }
  console.log(JSON.stringify(await bench(args[0], +(args[1] || 3000))));
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
