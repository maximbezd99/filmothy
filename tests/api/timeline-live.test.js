const { test } = require('node:test'), fs = require('fs');
const { setup, wait, assert } = require('./helpers'), { video } = require('../lib/media');
const t = setup({ name: 'Live' });
const LINUX = process.platform === 'linux';
let tl;

function running() {
  const pid = t.server.process.pid;
  const kids = fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).filter((d) => {
    try { const s = fs.readFileSync(`/proc/${d}/stat`, 'utf8'); return +s.slice(s.lastIndexOf(')') + 2).split(' ')[1] === pid; } catch { return false; }
  });
  return { ffmpeg: kids.length, threads: fs.readdirSync(`/proc/${pid}/task`).length };
}

async function glimpse(url) {
  const cut = new AbortController(), r = await fetch(t.base + url, { signal: cut.signal });
  assert.equal(r.status, 200);
  await r.body.getReader().read();
  cut.abort();
}

// Each frame is a fragment of its own.
async function frames(r) {
  const parts = [];
  for (const rd = r.body.getReader(); ;) { const { done, value } = await rd.read(); if (done) break; parts.push(value); }
  const all = Buffer.concat(parts);
  let n = 0;
  for (let i = all.indexOf('moof'); i >= 0; i = all.indexOf('moof', i + 4)) n++;
  return n;
}

test('a long timeline, of a clip at its start and its end', async () => {
  const made = video('testsrc=size=320x180:rate=25:duration=4', 'sine=f=440:duration=4:sample_rate=48000');
  const clip = (await t.upload(made, 'name=clip.mp4')).id;
  await t.looked(clip);
  tl = (await t.post('/api/timelines', { name: 'Long', size: '320x180', fps: 25, ops: [
    { op: 'add_clip', item: clip, track: 'V1', start: 0, duration: 4 },
    { op: 'add_clip', item: clip, track: 'V1', start: 596, duration: 4 },
  ] })).id;
});

test('50 quick jumps, each stream let go of: nothing is left running', { skip: !LINUX && 'reads /proc' }, async () => {
  await glimpse(`/api/timelines/${tl}/live?part=video&t=0&width=320`);
  await wait(11000);   // until the runtime's idle threads are gone
  const before = running();
  for (let i = 0; i < 50; i++) {
    const at = (i * 7.3) % 590;
    await Promise.all(['video', 'audio'].map((part) => glimpse(`/api/timelines/${tl}/live?part=${part}&t=${at}&width=320&client=jumpy`)));
  }
  let now = running();
  for (let i = 0; i < 50 && now.ffmpeg > before.ffmpeg; i++) { await wait(100); now = running(); }
  assert.equal(now.ffmpeg, before.ffmpeg, `ffmpegs still running 5 s after: ${now.ffmpeg} (${before.ffmpeg} before)`);
  await wait(11000);
  now = running();
  assert.ok(now.threads <= before.threads + 2, `threads: ${now.threads}, ${before.threads} before`);
});

test('asked again by the same page, the stream it had ends', async () => {
  const url = `/api/timelines/${tl}/live?part=video&t=0&width=320&client=`;
  const first = await fetch(t.base + url + 'one');
  await wait(300);
  const again = new AbortController();
  await fetch(t.base + url + 'one', { signal: again.signal });
  const n = await frames(first);
  assert.ok(n < 600 * 25, `${n} frames: it went on`);
  again.abort();
});

test('past a few at once, the oldest ends', async () => {
  const url = (who) => `/api/timelines/${tl}/live?part=video&t=0&width=320&client=${who}`;
  const cuts = [], open = [];
  for (const who of ['a', 'b', 'c', 'd', 'e']) {
    const c = new AbortController();
    cuts.push(c);
    open.push(await fetch(t.base + url(who), { signal: c.signal }));
    await wait(100);
  }
  const n = await frames(open[0]);   // at most four of one timeline: the fifth ends the first
  assert.ok(n < 600 * 25, `${n} frames: the oldest went on`);
  for (const c of cuts) c.abort();
});

test('as a preview, as wide as asked; as the export (quality=full), the timeline\'s own size; and said so', async () => {
  const { item } = (await t.get(`/api/timelines/${tl}`)).timeline.tracks[0].clips[0];
  const ops = [{ op: 'add_clip', item, track: 'V1', start: 0, duration: 4 }];
  const big = async (size) => (await t.post('/api/timelines', { name: size, size, fps: 25, ops })).id;
  const hd = await big('1280x720'), qhd = await big('2560x1440');
  const head = async (url) => {
    const cut = new AbortController(), r = await fetch(t.base + url, { signal: cut.signal });
    assert.equal(r.status, 200, url);
    cut.abort();
    return { size: r.headers.get('x-size'), type: r.headers.get('content-type') };
  };
  assert.deepEqual(await head(`/api/timelines/${hd}/live?part=video&width=640`), { size: '640x360', type: 'video/mp4; codecs="avc1.640028"' });
  assert.deepEqual(await head(`/api/timelines/${hd}/live?part=video&width=640&quality=full`), { size: '1280x720', type: 'video/mp4; codecs="avc1.640028"' });
  // Larger than 1080p needs a higher level of H.264, and the browser told so.
  assert.deepEqual(await head(`/api/timelines/${qhd}/live?part=video&quality=full`), { size: '2560x1440', type: 'video/mp4; codecs="avc1.640033"' });
  assert.deepEqual(await head(`/api/timelines/${hd}/live?part=audio&quality=full`), { size: null, type: 'audio/mp4; codecs="mp4a.40.2"' });
  await t.refused(400, /quality is `preview` or `full`/, 'GET', `/api/timelines/${hd}/live?part=video&quality=best`);
});
