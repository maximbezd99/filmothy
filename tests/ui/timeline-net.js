// The preview played over a slow, cut or failing link.
const http = require('http');
const { BASE, api, boardUrl, errors, ok, on: onBoard, run, wait } = require('./browser'), { video } = require('../lib/media');
const { uploadAll, open, focus, timeline, watchFrames, played, streamsAsked } = require('./timeline-kit');

// The link between the page and the server. `rate`: bytes a second, for streams. `down`: streams are cut
// off and none let through.
const way = { rate: 0, down: false, streams: new Set() };
const proxy = http.createServer((req, res) => {
  const stream = /\/live\?/.test(req.url);
  if (stream && way.down) return req.socket.destroy();
  const up = http.request(BASE + req.url, { method: req.method, headers: req.headers }, (r) => {
    res.writeHead(r.statusCode, r.headers);
    if (!stream) return r.pipe(res);
    way.streams.add(res);
    r.on('data', (d) => {
      res.write(d);
      if (way.rate) { r.pause(); setTimeout(() => r.resume(), (d.length / way.rate) * 1000); }
    });
    r.on('end', () => res.end());
  });
  up.on('error', () => res.destroy());
  res.on('close', () => { way.streams.delete(res); up.destroy(); });
  req.pipe(up);
});

const made = (noise) => video('testsrc=size=640x360:rate=25:duration=20', 'sine=f=440:duration=20:sample_rate=48000',
  [...(noise ? ['-vf', `noise=alls=${noise}:allf=t`] : []), '-crf', '23']);

run(async () => {
  await api('POST', '/api/boards', { name: 'net' });
  const [plain, grainy] = await uploadAll([['plain.mp4', made(0)], ['grainy.mp4', made(6)]]);
  const long = await api('POST', '/timelines', { name: 'Long', size: '640x360', fps: 25, x: 0, y: 0,
    ops: [0, 20, 40].map((start) => ({ op: 'add_clip', item: plain.id, track: 'V1', start, duration: 20 })) });
  const big = await api('POST', '/timelines', { name: 'Big', size: '640x360', fps: 25, x: 0, y: 1100,
    ops: [{ op: 'add_clip', item: grainy.id, track: 'V1', start: 0, duration: 20 }] });
  await new Promise((r) => proxy.listen(0, '127.0.0.1', r));
  const p = await open({ ignore: /Failed to load resource|ERR_/, url: boardUrl().replace(/:\d+/, ':' + proxy.address().port) });
  const asked = streamsAsked(p);
  const cdp = await p.context().newCDPSession(p);
  await cdp.send('Network.enable');
  const link = (o) => cdp.send('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1, ...o });
  const now = () => p.evaluate(() => performance.now());
  const L = timeline(p, long.id), G = timeline(p, big.id);
  // Not a trusted click, so it may play muted: sound isn't looked at here.
  const play = (tl) => p.evaluate((s) => document.querySelector(s).click(), tl.sel + '.tl-play');

  // The server sends only a little faster than playback, which mustn't count as a slow link.
  await focus(p, long.id);
  let sent = Date.now();
  await play(L);
  await p.waitForTimeout(14000);
  const kept = asked.filter((a) => a.at >= sent && a.part === 'video' && a.tl === long.id).map((a) => a.width);
  ok('a fast link: the picture stays as large as it\'s shown, playing paced', kept.length >= 1 && kept.every((w) => w === kept[0]), kept);
  await L.pause();

  // 1.5 Mbit/s, less than the grainy picture needs at 640 px.
  await focus(p, big.id);
  await p.evaluate(watchFrames, big.id);
  await link({ latency: 80, downloadThroughput: 1.5e6 / 8, uploadThroughput: 1e6 / 8 });
  sent = Date.now();
  let from = await now();
  await play(G);
  await p.waitForTimeout(16000);
  let W = await p.evaluate(() => window.W);
  const widths = asked.filter((a) => a.at >= sent && a.part === 'video').map((a) => a.width);
  const last = played(W, from + 11000, from + 16000), all = played(W, from, from + 16000);
  ok('a slow link: the picture\'s made smaller', widths.length >= 2 && widths.at(-1) < widths[0], widths);
  ok('a slow link: once it is, it plays on without waiting (its last 5 s)', last.waits === 0 && last.gap < 250 && last.went > 4.5, { last, all });
  await G.pause();
  await link({});

  await focus(p, long.id);
  await p.evaluate(watchFrames, long.id);
  way.rate = 2e6 / 8;   // slow enough to be cut off part way
  await play(L);
  // Waits for the stream to settle: after the slow link above, it may be made smaller first.
  await L.until((s) => s.t > 1 && s.stream?.lanes.video.ahead > 3 && !s.stream.lanes.video.replacing, { timeout: 20000 });
  const { client } = await p.evaluate((id) => ({ client: filmothy.timeline(id).client }), long.id);
  sent = Date.now();
  from = await now();
  // Asking as the same page makes the server stop the stream it was sending.
  const cut = new AbortController();
  await fetch(`${BASE}${onBoard(`/timelines/${long.id}`)}/live?part=video&t=30&width=320&client=${client}`, { signal: cut.signal });
  const at = (await L.status()).t;
  for (let i = 0; i < 100 && !asked.some((a) => a.at >= sent && a.part === 'video'); i++) await wait(100);
  cut.abort();
  const there = (await L.status()).stream.lanes.video.until;
  way.rate = 0;
  await p.waitForTimeout(3000);
  const to = await now();
  W = await p.evaluate(() => window.W);
  const again = asked.filter((a) => a.at >= sent && a.part === 'video'), how = played(W, from, to);
  ok('cut off part way: asked for again from where what\'s there runs out', again.length === 1 && again[0].t > at + 2 && Math.abs(again[0].t - there) < 1,
    { again: again.map((a) => a.t), at, there });
  ok('cut off part way: it plays on, without a pause', how.waits === 0 && how.gap < 250 && how.went > (to - from) / 1000 - 0.5, how);

  // Stops first, as what's buffered may reach the end already.
  const anew = (t) => p.evaluate(([id, t]) => { const h = filmothy.timeline(id); h.pause(); h.stop(); h.seek(t); h.play(); }, [long.id, t]);
  let failing = 3;
  await p.route(/\/live\?.*part=video/, (r) => (failing-- > 0 ? r.abort('connectionreset') : r.continue()));
  sent = Date.now();
  from = await now();
  await anew(45);
  const back = await L.until((s) => s.playing && s.t > 45.5 && s.screen.live, { timeout: 15000 }).then(() => true, () => false);
  const tries = asked.filter((a) => a.at >= sent && a.part === 'video'), took = Math.round((await now()) - from);
  ok('streams failing: asked for again, backing off, till one comes; then it plays', back && tries.length === 4 && (await L.status()).playing,
    { tries: tries.map((a) => a.at - sent), took });
  await p.unroute(/\/live\?/);

  // Slow, so that there's little buffered when the link goes.
  way.rate = 0.6e6 / 8;
  await anew(20);
  await L.until((s) => s.t > 20.5 && s.screen.live, { timeout: 15000 });
  way.down = true;
  for (const r of way.streams) r.destroy();
  const gone = await now(), had = (await L.status()).stream.lanes.video.ahead;
  await p.waitForTimeout(6000);
  from = await now();
  Object.assign(way, { down: false, rate: 0 });
  const steady = (s) => s.stream && Object.values(s.stream.lanes).every((l) => !l.fails) && s.stream.lanes.video.ahead > 2;
  const on = await p.waitForFunction(([id, steady]) => {
    const h = filmothy.timeline(id);
    return h.video.readyState >= 3 && (0, eval)(steady)(h.status());
  }, [long.id, String(steady)], { timeout: 20000, polling: 100 }).then(() => true, () => false);
  const recovered = Math.round((await now()) - from);
  await p.waitForTimeout(2000);
  W = await p.evaluate(() => window.W);
  const after = played(W, from + recovered, from + recovered + 2000), dry = W.dry.filter((x) => x >= gone).map((x) => Math.round(x - gone));
  const ran = played(W, gone, gone + had * 1000 - 300);
  ok('the link gone: it plays what it had first', ran.waits === 0 && ran.went > had - 0.8, { had, ran, offline: played(W, gone, from) });
  ok('the link gone: run dry, it says so', dry.length > 0 && dry[0] > had * 1000 - 500, dry);
  ok('the link back: it carries on (within 6 s) and plays on', on && recovered < 6000 && after.waits === 0 && after.went > 1.5 && (await L.status()).playing,
    { recovered, after });

  await L.pause();
  ok('no errors', !errors.length, errors);
  proxy.close();
});
