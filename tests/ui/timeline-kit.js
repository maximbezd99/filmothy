// What the timeline browser tests share.
const { api, boardUrl, errors, itemSelector, newPage, openBoard, upload } = require('./browser');

const median = (xs) => { const s = [...xs].sort((a, b) => a - b); return s[s.length >> 1]; };

// `files`: [name, bytes, place?] each; -> their items, once the server has looked at them.
async function uploadAll(files, looked = (it) => it.seconds) {
  const items = [];
  for (const [i, [name, bytes, place]] of files.entries()) items.push(await upload(name, place || { x: 1400 + i * 400, y: 0 }, bytes));
  for (let i = 0; i < 300; i++) {
    const now = await Promise.all(items.map((it) => api('GET', '/items/' + it.id)));
    if (now.every(looked)) return now;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw Error(`not looked at: ${files.map(([name]) => name).join()}`);
}

// `ignore`: what the console may say.
async function open({ ignore, url = boardUrl(), width = 1300 } = {}) {
  const p = await newPage({ viewport: { width, height: 900 } }, 30000);
  p.on('console', (m) => m.type() === 'error' && !ignore?.test(m.text()) && errors.push(m.text()));
  await openBoard(p, url);
  return p;
}

async function focus(p, id) {
  await p.waitForSelector(itemSelector(id) + ' .tl-clip');
  await p.evaluate((id) => filmothy.focusItem(id), id);
  await p.waitForTimeout(1500);
}

function timeline(p, id) {
  const call = (what, ...args) => p.evaluate(([id, what, args]) => filmothy.timeline(id)[what](...args), [id, what, args]);
  return {
    sel: itemSelector(id) + ' ',
    status: () => call('status'),
    view: () => call('view'),
    seek: (t) => call('seek', t), play: () => call('play'), pause: () => call('pause'), stop: () => call('stop'),
    forgetFrames: () => call('forgetFrames'),
    // `test` runs in the page, so it sees nothing but its arguments.
    until: (test, { arg, timeout = 30000, polling = 100 } = {}) => p.waitForFunction(([id, test, arg]) => {
      const h = filmothy.timeline(id);
      return h && (0, eval)(test)(h.status(), arg);
    }, [id, String(test), arg], { timeout, polling }),
  };
}

// Runs in the page and records into window.W. W.look adds to each frame unless W.light; W.off pauses it.
function watchFrames(id) {
  const h = filmothy.timeline(id), v = h.video, W = window.W = { frames: [], waits: [], veiled: [], dry: [], pauses: [], plays: [] };
  const frame = (now, md) => {
    v.requestVideoFrameCallback(frame);
    if (W.off) return;
    W.frames.push({ at: now, t: md.mediaTime, n: md.presentedFrames, ...(W.look && !W.light ? W.look(v) : {}) });
  };
  v.requestVideoFrameCallback(frame);
  v.addEventListener('waiting', () => W.waits.push(performance.now()));
  v.addEventListener('pause', () => W.pauses.push([performance.now(), v.currentTime]));
  v.addEventListener('play', () => W.plays.push(performance.now()));
  new MutationObserver(() => {
    if (h.stage.classList.contains('stale')) W.veiled.push(performance.now());
    if (h.stage.classList.contains('dry')) W.dry.push(performance.now());
  }).observe(h.stage, { attributes: true, attributeFilter: ['class'] });
}

function played(W, a, b) {
  const fs = W.frames.filter((f) => f.at >= a && f.at <= b);
  // A busy page isn't told of every frame shown: `n` counts them.
  const gaps = fs.slice(1).map((f, i) => (f.at - fs[i].at) / Math.max(1, f.n - fs[i].n));
  const within = (xs) => xs.filter((x) => x >= a && x <= b).length;
  return {
    frames: fs.length, gap: Math.round(Math.max(0, ...gaps)), back: fs.slice(1).some((f, i) => f.t < fs[i].t - 1e-3),
    waits: within(W.waits), veiled: within(W.veiled), went: fs.length ? +(fs.at(-1).t - fs[0].t).toFixed(2) : 0,
  };
}

function streamsAsked(p) {
  const asked = [];
  p.on('request', (r) => {
    const u = new URL(r.url());
    if (!u.pathname.endsWith('/live')) return;
    const q = u.searchParams;
    asked.push({ at: Date.now(), part: q.get('part'), t: +q.get('t'), width: +q.get('width'), quality: q.get('quality'), tl: u.pathname.split('/').at(-2) });
  });
  return asked;
}

module.exports = { median, uploadAll, open, focus, timeline, watchFrames, played, streamsAsked };
