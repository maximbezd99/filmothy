// A timeline's preview played (the server makes it as it plays, see web/timeline/player.js): it
// starts at once, from the start or the middle, with nothing to load first; it plays at the
// clock's pace without stalling or going back; every frame shown is the one the server renders
// for its moment (compared, small, with GET /frame), through the cuts; the sound is heard when
// there is some and only then; pausing and playing on goes on from there; and an edit while it
// plays is seen from where the playhead is, without starting over. A jump keeps what's on screen,
// veiled, till the new frame's come; zoomed in on, the frame's made sharper; and a video of
// nearly the frame's shape fills it.
const { chromium } = require('./browser'); const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.json();
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
function wav(secs) {
  const n = secs * 8000, b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(8000, 24); b.writeUInt32LE(16000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(i / 3) * 12000), 44 + i * 2);
  return b;
}

// What's seen and heard while it plays (from where the playhead is) till it ends, or `stopAt` s.
// `during(t)`: called once, at 1 s in.
async function watch(p, id, { stopAt = Infinity, during } = {}) {
  await p.evaluate(([id, stopAt]) => {
    const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player, v = pl.vid, view = pl.stage, out = window.seen = { frames: [], level: [], streams: new Set(), clicked: null, done: false, waits: 0 };
    const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
    view.closest('.tl').querySelector('.tl-play').addEventListener('click', () => {
      out.clicked = performance.now();
      if (!window.ear) { const ac = new AudioContext(), an = ac.createAnalyser(); ac.createMediaElementSource(v).connect(an); an.connect(ac.destination); window.ear = an; }
    }, { once: true, capture: true });
    const frame = (now, md) => {
      if (out.done) return;
      cx.drawImage(v, 0, 0, 32, 18);
      out.frames.push({ at: now, t: md.mediaTime, live: view.classList.contains('live'), px: Array.from(cx.getImageData(0, 0, 32, 18).data) });
      v.requestVideoFrameCallback(frame);
    };
    v.requestVideoFrameCallback(frame);
    v.addEventListener('waiting', () => { if (out.frames.length && !out.done) out.waits++; });
    const buf = new Float32Array(2048);
    const tick = () => {
      if (pl.stream) out.streams.add(pl.stream);
      if (window.ear && pl.playing && pl.began()) { window.ear.getFloatTimeDomainData(buf); out.level.push([pl.t, Math.sqrt(buf.reduce((s, x) => s + x * x, 0) / buf.length)]); }
      if (out.clicked && (!pl.playing || pl.t >= stopAt)) { out.done = true; out.streams = out.streams.size; return; }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }, [id, stopAt]);
  await p.click(`.item[data-id="${id}"] .tl-play`);
  if (during) { await p.waitForFunction(() => window.seen.frames.length > 0 && performance.now() - window.seen.frames[0].at > 1000); await during(); }
  await p.waitForFunction(() => window.seen.done, null, { timeout: 30000 });
  return p.evaluate(() => window.seen);
}

// How far each frame seen is from the server's frame for its moment (mean difference, 0-255).
async function against(p, id, frames) {
  return p.evaluate(async ([id, frames]) => {
    const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
    const out = [];
    for (const f of frames) {
      const img = await createImageBitmap(await (await fetch(`/api/timelines/${id}/frame?t=${(f.t + 0.01).toFixed(4)}&width=320`)).blob());
      cx.drawImage(img, 0, 0, 32, 18);
      const want = cx.getImageData(0, 0, 32, 18).data;
      let d = 0;
      for (let i = 0; i < want.length; i++) if (i % 4 !== 3) d += Math.abs(want[i] - f.px[i]);
      out.push([+f.t.toFixed(3), Math.round(d / (want.length * 0.75) * 10) / 10]);
    }
    return out;
  }, [id, frames]);
}

(async () => {
  await api('POST', '/api/create', { name: 'play' });
  const up = async (name, x, body) => api('POST', `/api/images?name=${name}&x=${x}&y=0`, body || fs.readFileSync(S + '/' + name));
  const a = await up('clip.mp4', 1400), b = await up('shots.mp4', 1800), tone = await up('tone.wav', 2200, wav(2));
  for (let i = 0; i < 100 && !((await api('GET', '/api/items/' + a.id)).seconds && (await api('GET', '/api/items/' + b.id)).seconds && (await api('GET', '/api/items/' + tone.id)).wave); i++) await wait(100);
  // Three clips, two cuts (the last two start part way into their videos); a tone from 2 s to 4 s.
  const tl = await api('POST', '/api/timelines', { name: 'Cuts', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: a.id, track: 'V1', start: 0, duration: 2.5 },
    { op: 'add_clip', item: b.id, track: 'V1', start: 2.5, from: 1, duration: 2 },
    { op: 'add_clip', item: a.id, track: 'V1', start: 4.5, from: 0.5, duration: 2 },
    { op: 'add_clip', item: tone.id, track: 'A1', start: 2, duration: 2 }] });
  const br = await chromium.launch(), p = await (await br.newContext({ viewport: { width: 1300, height: 900 } })).newPage(), errs = [];
  p.on('pageerror', (e) => errs.push(e.message)); p.on('console', (m) => m.type() === 'error' && errs.push(m.text()));
  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady); await p.waitForSelector(`.item[data-id="${tl.id}"] .tl-clip`);
  await p.evaluate((id) => moodboard.focusItem(id), tl.id); await p.waitForTimeout(1500);

  // 1. From the start, to the end.
  let s = await watch(p, tl.id);
  const shown = s.frames.filter((f) => f.live), first = s.frames[0];
  ok('it starts at once (the first frame within 1.5 s of the click)', first && first.at - s.clicked < 1500, first && Math.round(first.at - s.clicked) + ' ms');
  const gaps = s.frames.slice(1).map((f, i) => f.at - s.frames[i].at), most = Math.max(...gaps);
  ok('once begun, it never waits for the server', s.waits === 0, s.waits + ' times');
  // (a frame held a little longer is this machine, busy with other tests (it's never the stream: that's
  // the check above); half a second would be the page itself)
  ok('it doesn\'t stall (no 0.5 s without a new frame)', most < 500, Math.round(most) + ' ms at most');
  ok('nearly every frame is shown (90% of them)', s.frames.length >= 0.9 * 6.5 * 25, s.frames.length + ' of ' + 6.5 * 25);
  const back = s.frames.slice(1).filter((f, i) => f.t < s.frames[i].t - 1e-3);
  ok('it never goes back (no start shown again)', back.length === 0, back.map((f) => f.t));
  const took = (s.frames.at(-1).at - first.at) / 1000, went = s.frames.at(-1).t - first.t;
  ok('at the clock\'s pace (within 5%)', Math.abs(took / went - 1) < 0.05, { took, went });
  ok('once begun, the video is what shows', shown.length >= s.frames.length - 2, [shown.length, s.frames.length]);
  const near = s.frames.filter((f, i) => i % 4 === 0 || [2.5, 4.5].some((c) => f.t >= c && f.t < c + 0.12));
  const diff = await against(p, tl.id, near), off = diff.filter(([, d]) => d > 12);
  ok('every frame is the server\'s for its moment, through the cuts (difference at most 12 of 255)', off.length === 0, off.length ? off : 'worst ' + Math.max(...diff.map(([, d]) => d)));
  const loud = s.level.filter(([t]) => t > 2.15 && t < 3.85), quiet = s.level.filter(([t]) => t < 1.85 || t > 4.15);
  const rms = (xs) => xs.length ? Math.max(...xs.map(([, l]) => l)) : -1, low = (xs) => xs.length ? Math.min(...xs.map(([, l]) => l)) : -1;
  ok('the sound is heard while there\'s some (2-4 s), and only then', loud.length > 20 && low(loud) > 0.05 && rms(quiet) < 0.01, { while: low(loud), else: rms(quiet), n: loud.length });

  // 2. From the middle: begins there, not at the start.
  await p.evaluate((id) => moodboard.nodes.get(id).querySelector('.tl')._ctl.player.seek(3), tl.id);
  await p.waitForTimeout(500);
  s = await watch(p, tl.id, { stopAt: 4.4 });
  ok('from the middle: starts at once, there', s.frames[0] && s.frames[0].at - s.clicked < 1500 && Math.abs(s.frames[0].t - 3) < 0.05, s.frames[0] && [Math.round(s.frames[0].at - s.clicked), s.frames[0].t]);

  // 3. Paused, then played on: on from there, the same stream.
  await p.click(`.item[data-id="${tl.id}"] .tl-play`);
  const paused = await p.evaluate((id) => { const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player; return { t: pl.t, stream: (window.was = pl.stream) !== null }; }, tl.id);
  await p.waitForTimeout(600);
  s = await watch(p, tl.id, { stopAt: paused.t + 1 });
  const same = await p.evaluate((id) => moodboard.nodes.get(id).querySelector('.tl')._ctl.player.stream === window.was, tl.id);
  ok('paused and played on: on from there, without starting over', same && s.frames.length && Math.abs(s.frames[0].t - paused.t) < 0.1 && s.frames[0].at - s.clicked < 500, [same, paused.t, s.frames[0]?.t]);
  await p.click(`.item[data-id="${tl.id}"] .tl-play`);

  // 4. An edit while it plays (an assistant's): seen from the playhead on, not from the start.
  await p.evaluate((id) => moodboard.nodes.get(id).querySelector('.tl')._ctl.player.seek(0.5), tl.id);
  let at = 0;
  s = await watch(p, tl.id, { stopAt: 4, during: async () => {
    at = await p.evaluate((id) => moodboard.nodes.get(id).querySelector('.tl')._ctl.player.t, tl.id);
    const clip = (await api('GET', `/api/timelines/${tl.id}`)).timeline.tracks[0].clips[1].id;
    await api('POST', `/api/timelines/${tl.id}/edit`, { ops: [{ op: 'update_clip', clip, from: 0 }] });
  } });
  const after = s.frames.filter((f) => f.at > s.frames[0].at + 1000), jumped = after.slice(1).filter((f, i) => f.t < after[i].t - 1e-3 && f.t < at - 0.2);
  ok('an edit while playing: on from the playhead, with it', s.streams >= 2 && jumped.length === 0 && s.frames.at(-1).t > 3.5, { streams: s.streams, at, jumped: jumped.map((f) => f.t) });
  // 5. A jump while it plays, its frame slow to come: what was on screen at the click stays (not the
  // frame it started playing from), veiled, till the new one's there.
  const PL = (id) => moodboard.nodes.get(id).querySelector('.tl')._ctl.player;
  const thumb = (src) => { const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(src, 0, 0, 32, 18); return x.getImageData(0, 0, 32, 18).data; };
  await p.route(/\/frame\?/, async (r) => { await wait(900); r.continue().catch(() => {}); });
  await p.evaluate(`window.PL = ${PL}; window.thumb = ${thumb};`);
  await p.evaluate((id) => { PL(id).pause(); PL(id).seek(2.6); }, tl.id);   // (from the second clip; the jump's made in the third)
  await p.click(`.item[data-id="${tl.id}"] .tl-play`);
  await p.waitForFunction((id) => PL(id).t > 4.8, tl.id);
  const jump = await p.evaluate(async (id) => {
    const pl = PL(id), was = pl.t, onScreen = thumb(pl.vid);
    pl.seek(1);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));   // (the next frame on screen: the stream's not begun)
    const view = [...pl.stage.classList], held = thumb(pl.hold);   // (as it is now: the stream's soon begun)
    const d = (a, b) => { let s = 0; for (let i = 0; i < a.length; i++) if (i % 4 !== 3) s += Math.abs(a[i] - b[i]); return Math.round(s / (a.length * 0.75) * 10) / 10; };
    const first = await createImageBitmap(await (await fetch(`/api/timelines/${id}/frame?t=2.61&width=320`)).blob());
    return { was, held: view.includes('held'), veiled: view.includes('stale'), same: d(held, onScreen), started: d(held, thumb(first)) };
  }, tl.id);
  ok('a jump while playing: what was on screen stays, veiled, till the new frame comes', jump.held && jump.veiled && jump.same < 4 && jump.started > 12, jump);
  await p.waitForFunction((id) => !PL(id).stage.classList.contains('stale') && PL(id).began(), tl.id, { timeout: 10000 });
  ok('then it plays on from there', await p.evaluate((id) => PL(id).t > 0.9 && !PL(id).stage.classList.contains('held'), tl.id));
  await p.evaluate((id) => PL(id).pause(), tl.id);

  // 6. Stopped, a jump: veiled till its frame's come; then not.
  await p.evaluate((id) => PL(id).seek(2), tl.id); await p.waitForTimeout(400);
  const veiled = await p.evaluate((id) => PL(id).stage.classList.contains('stale') && getComputedStyle(PL(id).stage, '::before').opacity > 0.5, tl.id);
  const clear = await p.waitForFunction((id) => !PL(id).stage.classList.contains('stale'), tl.id, { timeout: 5000 }).then(() => true, () => false);
  ok('stopped, a jump: veiled while its frame comes, then clear', veiled && clear, [veiled, clear]);
  await p.unroute(/\/frame\?/);

  // 7. Zoomed in on, its frame's made again, sharper.
  const asked = [];
  p.on('request', (r) => { const m = /\/frame\?.*width=(\d+)/.exec(r.url()); if (m) asked.push(+m[1]); });
  const zoom = (k) => p.evaluate(([id, k]) => { const r = PL(id).stage.getBoundingClientRect(); moodboard.zoomAt(r.x + r.width / 2, r.y + r.height / 2, moodboard.view.s * k); }, [tl.id, k]);
  await zoom(1 / 4); await p.waitForTimeout(500);
  await p.evaluate((id) => PL(id).seek(1), tl.id); await p.waitForTimeout(1000);   // (asked for small, zoomed out)
  const w0 = await p.evaluate((id) => PL(id).frame.shown.w, tl.id);
  await zoom(4);
  await p.waitForFunction(([id, w0]) => PL(id).frame.shown.w > w0, [tl.id, w0], { timeout: 5000 }).catch(() => {});
  const w1 = await p.evaluate((id) => PL(id).frame.shown.w, tl.id);
  ok('zoomed in on: its frame again, sharper', w1 > w0 && asked.some((w) => w > w0), { before: w0, after: w1, asked });
  await p.evaluate(() => moodboard.fit && moodboard.fit());

  // 8. A video of nearly the frame's shape (16:9 in 848×480) fills it: no sliver of letterbox.
  const shaped = await api('POST', '/api/timelines', { name: 'Near', size: '848x480', fps: 25, x: 0, y: 1200, ops: [{ op: 'add_clip', item: a.id, track: 'V1', start: 0, duration: 1 }] });
  const edges = await p.evaluate(async (id) => {
    const img = await createImageBitmap(await (await fetch(`/api/timelines/${id}/frame?t=0.5&width=848`)).blob());
    const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }), x = c.getContext('2d');
    x.drawImage(img, 0, 0);
    const row = (y) => { const d = x.getImageData(0, y, img.width, 1).data; let s = 0; for (let i = 0; i < d.length; i += 4) s += d[i] + d[i + 1] + d[i + 2]; return Math.round(s / (img.width * 3)); };
    return { top: [row(0), row(4)], bottom: [row(img.height - 1), row(img.height - 5)] };
  }, shaped.id);
  ok('nearly the frame\'s shape: it fills it, edge to edge', Math.abs(edges.top[0] - edges.top[1]) < 30 && Math.abs(edges.bottom[0] - edges.bottom[1]) < 30, edges);
  ok('no errors', errs.length === 0, errs);
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
