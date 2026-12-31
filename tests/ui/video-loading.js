// A video played over a slow, cut or silent link, and one whose file is gone or no video: what it says.
const http = require('http');
const { BASE, api, boardUrl, errors, itemSelector, itemWithStill, newPage, ok, openBoard, run, shot, upload, wait } = require('./browser');
const { video } = require('../lib/media');

// The link between the page and the server. `rate`: bytes a second, for videos. `silent`: no more of them come.
// `down`: nothing gets through. `gone`: videos aren't there. `garbled`: so many
// answers aren't what was asked for.
const way = { rate: 0, silent: false, down: false, gone: false, garbled: 0, videos: new Set() };
async function pass(chunk, res) {
  for (let i = 0; i < chunk.length && !res.destroyed; i += 8192) {
    while (way.silent && !res.destroyed) await wait(50);
    const part = chunk.subarray(i, i + 8192);
    res.write(part);
    if (way.rate) await wait(part.length / way.rate * 1000);
  }
}
const proxy = http.createServer((req, res) => {
  if (way.down) return req.socket.destroy();
  const film = /\.mp4/.test(req.url), slow = film && req.headers.range !== 'bytes=0-0';
  if (film && way.gone) return res.writeHead(404).end();
  if (slow && way.garbled && way.garbled--) {
    res.writeHead(206, { 'content-type': 'video/mp4', 'content-range': 'bytes 0-999/1000' });
    return res.end(Buffer.alloc(1000, 7));
  }
  const up = http.request(BASE + req.url, { method: req.method, headers: req.headers }, async (r) => {
    res.writeHead(r.statusCode, r.headers);
    if (!slow) return r.pipe(res);
    way.videos.add(res);
    try {
      for await (const chunk of r) await pass(chunk, res);
      res.end();
    } catch { res.destroy(); }
  });
  up.on('error', () => res.destroy());
  res.on('close', () => { way.videos.delete(res); up.destroy(); });
  req.pipe(up);
});
const hangUp = () => { for (const res of way.videos) res.destroy(); };

// About 2.5 Mbit/s, so 600 kB/s is plenty and 150 kB/s is half of what it needs.
const heavy = () => video('testsrc=size=640x360:rate=25:duration=20', 'sine=f=440:duration=20:sample_rate=48000',
  ['-vf', 'noise=alls=20:allf=t', '-b:v', '2400k', '-maxrate', '2400k', '-bufsize', '1200k', '-movflags', '+faststart']);

run(async () => {
  await api('POST', '/api/boards', { name: 'loading' });
  await new Promise((ready) => proxy.listen(0, '127.0.0.1', ready));
  const added = [], bytes = heavy();
  for (const [i, name] of ['slow', 'cut', 'silent', 'missing', 'broken', 'garbled'].entries()) {
    const different = Buffer.concat([bytes, Buffer.from([0, 0, 0, 9, ...Buffer.from('free'), i])]);
    const { id } = await upload(name + '.mp4', { x: (i % 3) * 440, y: Math.floor(i / 3) * 300 }, different);
    added.push({ id });
  }
  // Without one, the page would fetch the video to make it.
  for (const [i, { id }] of added.entries()) {
    for (let tries = 0; tries < 8 && !added[i].poster; tries++) added[i] = await itemWithStill(id);
  }
  ok('stills made', added.every((item) => item.poster), added.map((item) => !!item.poster));
  const [slow, dropped, silent, missing, broken, garbled] = added;
  const page = await newPage({ viewport: { width: 1400, height: 800 } });
  await openBoard(page, boardUrl().replace(/:\d+/, ':' + proxy.address().port));
  await page.waitForFunction(() => document.querySelectorAll('.vid').length === 6);
  const part = (item, name) => itemSelector(item.id) + ' ' + name;
  const play = (item) => page.click(part(item, '.vid-play'));
  const stateOf = (item) => page.evaluate((sel) => {
    const box = document.querySelector(sel), v = box.querySelector('video');
    return {
      load: box.dataset.load || '', says: box.querySelector('.vid-note')?.textContent, broken: box.classList.contains('broken'),
      shown: +getComputedStyle(box.querySelector('.vid-load')).opacity, loaded: parseFloat(box.querySelector('.vid-bar b')?.style.width),
      time: v?.currentTime, paused: v?.paused,
    };
  }, part(item, '.vid'));
  const until = async (item, passes, limit = 15000) => {
    const end = Date.now() + limit;
    let state;
    do {
      state = await stateOf(item);
      if (passes(state)) return { ...state, passed: true };
      await page.waitForTimeout(60);
    } while (Date.now() < end);
    return state;
  };
  const check = (name, state) => ok(name, state.passed, state);

  way.rate = 150e3;
  await play(slow);
  check('a ring soon after it\'s played', await until(slow, (s) => s.load === 'wait' && s.shown === 1, 1500));
  check('it says the connection is slow, and how slow', await until(slow, (s) => /^Slow connection: loading at 0\.\d× playing speed$/.test(s.says)));
  await shot(page, '1-slow');
  const some = await until(slow, (s) => s.loaded > 5 && s.loaded < 95);
  check('the bar shows how much is there', some);
  way.rate = 0;
  check('it goes away once it plays', await until(slow, (s) => !s.load && s.time > some.time + 1));
  await page.click(part(slow, '.vid-toggle'));

  way.rate = 330e3;
  await play(dropped);
  check('no ring while it plays', await until(dropped, (s) => !s.load && s.time > 1));
  way.down = true;
  hangUp();
  check('a lost connection is called that', await until(dropped, (s) => s.load === 'cut' && /^Connection lost/.test(s.says), 40000));
  await shot(page, '2-cut');
  const lost = await stateOf(dropped);
  Object.assign(way, { down: false, rate: 0 });
  check('it goes on by itself where it was', await until(dropped, (s) => !s.load && !s.paused && s.time > lost.time + 0.3));
  await page.click(part(dropped, '.vid-toggle'));

  way.rate = 330e3;
  await play(garbled);
  const before = await until(garbled, (s) => !s.load && s.time > 1);
  Object.assign(way, { garbled: 1, rate: 0 });
  hangUp();
  check('stopped by an error on the way, it goes on too', await until(garbled, (s) => !s.load && !s.paused && s.time > before.time + 3));
  await page.click(part(garbled, '.vid-toggle'));

  way.silent = true;
  await play(silent);
  check('nothing comes: it says so', await until(silent, (s) => s.says === 'No data is coming. Check your connection'));
  await shot(page, '3-silent');
  way.silent = false;
  check('and plays when it does', await until(silent, (s) => !s.load && s.time > 0.5));
  await page.click(part(silent, '.vid-toggle'));

  way.down = true;
  await page.click(part(silent, '.vid-toggle'));
  check('what has come plays without a connection', await until(silent, (s) => !s.load && !s.paused, 3000));
  way.down = false;

  way.garbled = Infinity;
  await play(broken);
  check('a file that can\'t be played is called that', await until(broken, (s) => s.broken && !s.load));
  Object.assign(way, { garbled: 0, gone: true });
  await play(missing);
  check('and a missing one that', await until(missing, (s) => s.says === 'This video’s file is missing'));
  await shot(page, '4-files');
  ok('no errors', !errors.length, errors);
});
