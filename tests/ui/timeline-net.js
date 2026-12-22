// A timeline's preview played over a poor link (web/timeline/feed.js): on a slow one the picture's
// made smaller rather than stalling; a stream cut off part way is asked for again from where
// what's there runs out, and plays on without a pause; streams that can't be had are asked for
// again, backing off, till they can; and when the link goes for a few seconds, it plays on from what
// it has and then carries on (saying it's waiting only if it runs dry).
const { chromium } = require('./browser'); const http = require('http'), path = require('path'), { execFileSync } = require('child_process'), os = require('os'), fs = require('fs');
const B = process.env.BASE, ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const FF = path.join(process.env.MOODBOARD_FFMPEG_DIR || '/usr/bin', 'ffmpeg');
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.json();
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// The way between the page and the server, as a link it can be told to slow (`rate`, bytes a
// second, for streams) or drop (`down`: what's under way cut off, nothing new let through).
const way = { rate: 0, down: false, streams: new Set() };
const proxy = http.createServer((req, res) => {
  const stream = /\/live\?/.test(req.url);
  if (stream && way.down) return req.socket.destroy();
  const up = http.request(B + req.url, { method: req.method, headers: req.headers }, (r) => {
    res.writeHead(r.statusCode, r.headers);
    if (!stream) return r.pipe(res);
    way.streams.add(res);
    r.on('data', (d) => { res.write(d); if (way.rate) { r.pause(); setTimeout(() => r.resume(), (d.length / way.rate) * 1000); } });
    r.on('end', () => res.end());
  });
  up.on('error', () => res.destroy());
  res.on('close', () => { way.streams.delete(res); up.destroy(); });
  req.pipe(up);
});

// A 20 s video of a test pattern with a tone; `noise`: grainy (so it's large: a few Mbit/s at 640 px).
function made(noise) {
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'tl-net-')), 'v.mp4');
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc=size=640x360:rate=25:duration=20', '-f', 'lavfi', '-i', 'sine=f=440:duration=20:sample_rate=48000',
    ...(noise ? ['-vf', `noise=alls=${noise}:allf=t`] : []), '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '23', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', out]);
  return fs.readFileSync(out);
}

// Watches a preview: each frame shown and each wait, from now on.
function watching(id) {
  const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player, v = pl.vid, W = window.W = { frames: [], waits: [], dry: [] };
  const frame = (now, md) => { W.frames.push({ at: now, t: md.mediaTime, n: md.presentedFrames }); v.requestVideoFrameCallback(frame); };
  v.requestVideoFrameCallback(frame);
  v.addEventListener('waiting', () => W.waits.push(performance.now()));
  new MutationObserver(() => { if (pl.stage.classList.contains('dry')) W.dry.push(performance.now()); }).observe(pl.stage, { attributes: true, attributeFilter: ['class'] });
}

// How it played from `a` to `b` (ms, the page's clock): the longest a frame stayed, waits, and
// seconds of it played.
function played(W, a, b) {
  const fs = W.frames.filter((f) => f.at >= a && f.at <= b), gaps = fs.slice(1).map((f, i) => (f.at - fs[i].at) / Math.max(1, f.n - fs[i].n));
  return { gap: Math.round(Math.max(0, ...gaps)), waits: W.waits.filter((x) => x >= a && x <= b).length, went: fs.length ? +(fs.at(-1).t - fs[0].t).toFixed(2) : 0 };
}

(async () => {
  await api('POST', '/api/create', { name: 'net' });
  const up = (name, x, body) => api('POST', `/api/images?name=${name}&x=${x}&y=0`, body);
  const plain = await up('plain.mp4', 1400, made(0)), grainy = await up('grainy.mp4', 1800, made(6));
  for (let i = 0; i < 200 && !((await api('GET', '/api/items/' + plain.id)).seconds && (await api('GET', '/api/items/' + grainy.id)).seconds); i++) await wait(100);
  // A long one (a minute of the pattern), and a grainy one (large, for a slow link).
  const long = await api('POST', '/api/timelines', { name: 'Long', size: '640x360', fps: 25, x: 0, y: 0, ops: [0, 20, 40].map((start) => ({ op: 'add_clip', item: plain.id, track: 'V1', start, duration: 20 })) });
  const big = await api('POST', '/api/timelines', { name: 'Big', size: '640x360', fps: 25, x: 0, y: 1100, ops: [{ op: 'add_clip', item: grainy.id, track: 'V1', start: 0, duration: 20 }] });
  const br = await chromium.launch(), p = await (await br.newContext({ viewport: { width: 1300, height: 900 } })).newPage(), errs = [];
  p.on('pageerror', (e) => errs.push(e.message)); p.on('console', (m) => m.type() === 'error' && !/Failed to load resource|ERR_/.test(m.text()) && errs.push(m.text()));
  const asked = [];
  p.on('request', (r) => { const u = new URL(r.url()); if (u.pathname.endsWith('/live')) asked.push({ at: Date.now(), part: u.searchParams.get('part'), t: +u.searchParams.get('t'), width: +u.searchParams.get('width'), tl: u.pathname.split('/')[3] }); });
  const cdp = await p.context().newCDPSession(p);
  await cdp.send('Network.enable');
  const link = (o) => cdp.send('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1, ...o });
  await new Promise((r) => proxy.listen(0, '127.0.0.1', r));
  await p.goto(`http://127.0.0.1:${proxy.address().port}/`); await p.evaluate(() => moodboard.scriptsReady);
  const PL = (id) => `moodboard.nodes.get(${JSON.stringify(id)}).querySelector('.tl')._ctl.player`, T = (id) => `.item[data-id="${id}"] `;
  const now = () => p.evaluate(() => performance.now());

  // 0. A fast link: the server makes it only a little faster than it plays (after a head start),
  // which isn't a slow link: the picture stays as large as it's shown.
  await p.evaluate((id) => moodboard.focusItem(id), long.id); await p.waitForSelector(T(long.id) + '.tl-clip'); await p.waitForTimeout(1500);
  let sent = Date.now();
  await p.evaluate((s) => document.querySelector(s).click(), T(long.id) + '.tl-play');
  await p.waitForTimeout(14000);
  const kept = asked.filter((a) => a.at >= sent && a.part === 'video' && a.tl === long.id).map((a) => a.width);
  ok('a fast link: the picture stays as large as it\'s shown, playing paced', kept.length >= 1 && kept.every((w) => w === kept[0]), kept);
  await p.evaluate(`${PL(long.id)}.pause()`);

  // 1. A slow link (1.5 Mbit/s, 80 ms away), a grainy picture (4 Mbit/s at 640 px): made smaller till it keeps up.
  await p.evaluate((id) => moodboard.focusItem(id), big.id); await p.waitForSelector(T(big.id) + '.tl-clip'); await p.waitForTimeout(1500);
  await p.evaluate(watching, big.id);
  await link({ latency: 80, downloadThroughput: 1.5e6 / 8, uploadThroughput: 1e6 / 8 });
  sent = Date.now(); let from = await now();
  await p.evaluate((s) => document.querySelector(s).click(), T(big.id) + '.tl-play');   // (sound aside: it may play muted)
  await p.waitForTimeout(16000);
  let W = await p.evaluate(() => window.W);
  const widths = asked.filter((a) => a.at >= sent && a.part === 'video').map((a) => a.width), last = played(W, from + 11000, from + 16000), all = played(W, from, from + 16000);
  ok('a slow link: the picture\'s made smaller', widths.length >= 2 && widths.at(-1) < widths[0], widths);
  ok('a slow link: once it is, it plays on without waiting (its last 5 s)', last.waits === 0 && last.gap < 250 && last.went > 4.5, { last, all });
  await p.evaluate(`${PL(big.id)}.pause()`); await link({});

  // 2. Cut off part way while it's coming (the server's stopped it): asked for again from where
  // what's there runs out (not from the playhead), so it plays on without a pause.
  await p.evaluate((id) => moodboard.focusItem(id), long.id); await p.waitForSelector(T(long.id) + '.tl-clip'); await p.waitForTimeout(1500);
  await p.evaluate(watching, long.id);
  way.rate = 2e6 / 8;   // (so it comes no faster than a few times as fast as it plays)
  await p.evaluate((s) => document.querySelector(s).click(), T(long.id) + '.tl-play');
  // (and the stream it's playing settled: played on from where it was, it may be made smaller for the
  // way step 1 found, from where what's there runs out)
  await p.waitForFunction(`${PL(long.id)}.t > 1 && ${PL(long.id)}.feed.lanes.video.ahead() > 3 && !${PL(long.id)}.feed.lanes.video.next`, null, { timeout: 20000 });
  const client = await p.evaluate(`${PL(long.id)}.client`);
  sent = Date.now(); from = await now();
  // (the same page asking again: the server stops what it was sending it)
  const cut = new AbortController();
  await fetch(`${B}/api/timelines/${long.id}/live?part=video&t=30&width=320&client=${client}`, { signal: cut.signal });
  const at = await p.evaluate(`${PL(long.id)}.t`);
  for (let i = 0; i < 100 && !asked.some((a) => a.at >= sent && a.part === 'video'); i++) await wait(100);
  cut.abort();
  const there = await p.evaluate(`${PL(long.id)}.vid.currentTime + ${PL(long.id)}.feed.lanes.video.ahead()`);
  way.rate = 0;
  await p.waitForTimeout(3000);
  const to = await now();
  W = await p.evaluate(() => window.W);
  const again = asked.filter((a) => a.at >= sent && a.part === 'video'), how = played(W, from, to);
  ok('cut off part way: asked for again from where what\'s there runs out', again.length === 1 && again[0].t > at + 2 && Math.abs(again[0].t - there) < 1, { again: again.map((a) => a.t), at, there });
  ok('cut off part way: it plays on, without a pause', how.waits === 0 && how.gap < 250 && how.went > (to - from) / 1000 - 0.5, how);

  // 3. Played from somewhere new while streams can't be had (the first three asked for fail): asked
  // for again, backing off, and it plays from there once they can. (Let go of first: what's there
  // may well go on to the end, since the link fills what's between ahead of it.)
  const anew = (t) => p.evaluate(`(() => { const pl = ${PL(long.id)}; pl.pause(); pl.stop(); pl.seek(${t}); pl.play(); })()`);
  let failing = 3;
  await p.route(/\/live\?.*part=video/, (r) => (failing-- > 0 ? r.abort('connectionreset') : r.continue()));
  sent = Date.now(); from = await now();
  await anew(45);
  const back = await p.waitForFunction((id) => { const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player; return pl.playing && pl.t > 45.5 && pl.at(); }, long.id, { timeout: 15000 }).then(() => true, () => false);
  const tries = asked.filter((a) => a.at >= sent && a.part === 'video'), took = Math.round((await now()) - from);
  ok('streams failing: asked for again, backing off, till one comes; then it plays', back && tries.length === 4 && await p.evaluate(`${PL(long.id)}.playing`), { tries: tries.map((a) => a.at - sent), took });
  await p.unroute(/\/live\?/);

  // 4. The link gone for 6 s while it's slow (so there's little ahead): it plays what it has, says
  // it's waiting once that's run out (only then), and carries on once the link's back.
  way.rate = 0.6e6 / 8;
  await anew(20);
  await p.waitForFunction(`${PL(long.id)}.t > 20.5 && ${PL(long.id)}.at()`, null, { timeout: 15000 });
  way.down = true;
  for (const r of way.streams) r.destroy();
  const gone = await now(), had = await p.evaluate(`${PL(long.id)}.feed.lanes.video.ahead()`);
  await p.waitForTimeout(6000);
  from = await now();
  Object.assign(way, { down: false, rate: 0 });
  const on = await p.waitForFunction((id) => { const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player; return pl.vid.readyState >= 3 && !pl.feed.down() && pl.feed.lanes.video.ahead() > 2; }, long.id, { timeout: 20000 }).then(() => true, () => false);
  const recovered = Math.round((await now()) - from);
  await p.waitForTimeout(2000);
  W = await p.evaluate(() => window.W);
  const after = played(W, from + recovered, from + recovered + 2000), dry = W.dry.filter((x) => x >= gone).map((x) => Math.round(x - gone));
  const ran = played(W, gone, gone + had * 1000 - 300);
  ok('the link gone: it plays what it had first', ran.waits === 0 && ran.went > had - 0.8, { had, ran, offline: played(W, gone, from) });
  ok('the link gone: run dry, it says so', dry.length > 0 && dry[0] > had * 1000 - 500, dry);
  ok('the link back: it carries on (within 6 s) and plays on', on && recovered < 6000 && after.waits === 0 && after.went > 1.5 && await p.evaluate(`${PL(long.id)}.playing`), { recovered, after });

  await p.evaluate(`${PL(long.id)}.pause()`);
  ok('no errors', errs.length === 0, errs);
  proxy.close();
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
