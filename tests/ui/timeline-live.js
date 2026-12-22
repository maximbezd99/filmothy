// A timeline's preview changed while it plays (web/timeline/player.js, feed.js): a track muted is
// heard a moment later, a track hidden seen a moment later, while it plays on: never waiting,
// never a frame held long, never veiled, and only the part that changed is made again. Dragging
// the playhead while it plays asks for a stream once it rests, not one each move. And playing
// does little on the page: nothing's laid out again each frame the screen shows.
const { chromium } = require('./browser'); const path = require('path'), { execFileSync } = require('child_process'), os = require('os'), fs = require('fs');
const B = process.env.BASE, ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const FF = path.join(process.env.MOODBOARD_FFMPEG_DIR || '/usr/bin', 'ffmpeg');
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.json();
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const SECS = 20, LOW = 440, HIGH = 1000;

// A video of `src` (an ffmpeg test source) with a tone of `hz`.
function made(src, hz) {
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'tl-live-')), 'v.mp4');
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', `${src}${src.includes('=') ? ':' : '='}size=640x360:rate=25:duration=${SECS}`, '-f', 'lavfi', '-i', `sine=f=${hz}:duration=${SECS}:sample_rate=48000`,
    '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', out]);
  return fs.readFileSync(out);
}

// Watches the preview as it plays: each frame shown (when, its moment, how red it is), each
// wait, each time it's veiled, and how loud each tone is.
function watching(id) {
  const pl = moodboard.nodes.get(id).querySelector('.tl')._ctl.player, v = pl.vid, W = window.W = { frames: [], waits: [], veiled: [], tones: [] };
  const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
  const frame = (now, md) => {
    if (W.off) { v.requestVideoFrameCallback(frame); return; }   // (not while the page's own work is measured)
    // (light: the frame's time only. Its pixels read back make the page wait for the GPU, which,
    // emulated as it is here, takes a while after the board's drawn again: that isn't the preview's)
    if (W.light) { W.frames.push({ at: now, t: md.mediaTime, n: md.presentedFrames }); v.requestVideoFrameCallback(frame); return; }
    cx.drawImage(v, 0, 0, 32, 18);
    const d = cx.getImageData(0, 0, 32, 18).data;
    let red = 0;
    for (let i = 0; i < d.length; i += 4) red += d[i] - d[i + 1];
    W.frames.push({ at: now, t: md.mediaTime, n: md.presentedFrames, red: red / (d.length / 4) });
    v.requestVideoFrameCallback(frame);
  };
  v.requestVideoFrameCallback(frame);
  v.addEventListener('waiting', () => W.waits.push(performance.now()));
  v.addEventListener('pause', () => { (W.pauses ||= []).push([performance.now(), v.currentTime]); });
  v.addEventListener('play', () => { (W.plays ||= []).push(performance.now()); });
  new MutationObserver(() => { if (pl.stage.classList.contains('stale')) W.veiled.push(performance.now()); }).observe(pl.stage, { attributes: true, attributeFilter: ['class'] });
  pl.stage.closest('.tl').querySelector('.tl-play').addEventListener('click', () => {
    // (what's heard: the video's sound)
    const ac = new AudioContext(), an = Object.assign(ac.createAnalyser(), { fftSize: 8192, smoothingTimeConstant: 0 });
    ac.createMediaElementSource(v).connect(an); an.connect(ac.destination);
    const bins = new Float32Array(an.frequencyBinCount), at = (hz) => { const k = Math.round(hz / (ac.sampleRate / an.fftSize)); return Math.max(bins[k - 1], bins[k], bins[k + 1]); };
    const ear = () => { if (W.off) { requestAnimationFrame(ear); return; } an.getFloatFrequencyData(bins); W.tones.push({ at: performance.now(), low: at(440), high: at(1000) }); requestAnimationFrame(ear); };
    requestAnimationFrame(ear);
  }, { once: true, capture: true });
}

// Held for a change clicked at `from` (ms, the page's clock), its playhead then at `t`: how soon it
// stopped (ms after the click), how far on what was shown had gone by then (s: the browser may have
// shown a frame or so more than its clock had), when it went on (ms after the click), the first
// frame shown then, and whether it ever went back.
function held(W, from, t) {
  const stop = (W.pauses || []).find((x) => x[0] > from), play = stop && (W.plays || []).find((x) => x > stop[0]);
  const first = play && W.frames.find((f) => f.at > play);
  const shown = W.frames.filter((f) => f.at > from && (!play || f.at < play)), after = W.frames.filter((f) => f.at > from);
  return {
    stopped: stop ? Math.round(stop[0] - from) : null, ranOn: +Math.max(stop ? stop[1] - t : 0, ...shown.map((f) => f.t - t)).toFixed(3),
    on: play ? Math.round(play - from) : null, first, back: after.slice(1).some((f, i) => f.t < after[i].t - 1e-3),
  };
}

// How it played from `a` to `b` (ms, the page's clock).
function played(W, a, b) {
  const fs = W.frames.filter((f) => f.at >= a && f.at <= b);
  // (how long each frame was on screen: frames shown while this page was busy are counted, though
  // it wasn't told of each)
  const gaps = fs.slice(1).map((f, i) => (f.at - fs[i].at) / Math.max(1, f.n - fs[i].n));
  return {
    frames: fs.length, gap: Math.round(Math.max(0, ...gaps)), back: fs.slice(1).some((f, i) => f.t < fs[i].t - 1e-3),
    waits: W.waits.filter((x) => x >= a && x <= b).length, veiled: W.veiled.filter((x) => x >= a && x <= b).length,
    went: fs.length ? +(fs.at(-1).t - fs[0].t).toFixed(2) : 0,
  };
}

(async () => {
  await api('POST', '/api/create', { name: 'live' });
  const up = (name, x, body) => api('POST', `/api/images?name=${name}&x=${x}&y=0`, body);
  const pattern = await up('pattern.mp4', 1400, made('testsrc', LOW)), red = await up('red.mp4', 1800, made('color=c=0xd02020', HIGH));
  for (let i = 0; i < 200 && !((await api('GET', '/api/items/' + pattern.id)).seconds && (await api('GET', '/api/items/' + red.id)).seconds); i++) await wait(100);
  // The pattern (a low tone) under all red (a high tone), all along.
  const tl = await api('POST', '/api/timelines', { name: 'Two', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: pattern.id, track: 'V1', start: 0, duration: SECS },
    { op: 'add_clip', item: red.id, track: 'new', start: 0, duration: SECS }] });
  const top = tl.timeline.tracks[0], T = `.item[data-id="${tl.id}"] `;
  const br = await chromium.launch(), p = await (await br.newContext({ viewport: { width: 1300, height: 900 } })).newPage(), errs = [];
  p.on('pageerror', (e) => errs.push(e.message)); p.on('console', (m) => m.type() === 'error' && errs.push(m.text()));
  const asked = [];
  p.on('request', (r) => { const m = /\/live\?.*part=(\w+)/.exec(r.url()); if (m) asked.push({ at: Date.now(), part: m[1] }); });
  const askedSince = (at) => ({ video: asked.filter((a) => a.at >= at && a.part === 'video').length, audio: asked.filter((a) => a.at >= at && a.part === 'audio').length });
  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady); await p.waitForSelector(T + '.tl-clip');
  await p.evaluate((id) => moodboard.focusItem(id), tl.id); await p.waitForTimeout(1500);
  await p.evaluate(watching, tl.id);
  const PL = `moodboard.nodes.get(${JSON.stringify(tl.id)}).querySelector('.tl')._ctl.player`;
  const now = () => p.evaluate(() => performance.now()), t = () => p.evaluate(`${PL}.t`);

  await p.click(T + '.tl-play');
  await p.waitForFunction(`${PL}.t > 2.5`, null, { timeout: 15000 });

  // (from the click itself, as the page has it: when, and where its playhead was)
  const clicking = () => p.evaluate((pl) => document.addEventListener('click', () => { window.W.clicked = performance.now(); window.W.clickedT = eval(pl).vid.currentTime; }, { capture: true, once: true }), PL);

  // 1. The top track muted while it plays: it waits where it was till its sound's made again
  // without it, then goes on, the tone gone; never heard again after the click.
  await p.evaluate(() => { window.W.light = true; });
  let from = await now(), sent = Date.now();
  await clicking();
  await p.click(`${T}.tl-head[data-track="${top.id}"] .tl-muted`);
  await p.waitForTimeout(3000);
  from = (await p.evaluate(() => window.W.clicked)) || from;
  let W = await p.evaluate(() => window.W), h = held(W, from, W.clickedT), how = played(W, h.first ? h.first.at : from, from + 3000);
  const before = W.tones.filter((x) => x.at < from && x.at > from - 1000), loud = Math.min(...before.map((x) => x.high));
  // (the ear hears the last 0.17 s at once: what it heard of before the click's out of it by then)
  const after = W.tones.filter((x) => x.at > from + (h.on || 0) + 200), heard = Math.max(...after.map((x) => x.high));
  const kept = after.every((x) => x.low > Math.min(...before.map((y) => y.low)) - 12);
  ok('muted while playing: it stops where it was at once (within 0.1 s of the click, two frames at most), never going back, and goes on soon (within 0.8 s)', h.stopped !== null && h.stopped < 100 && h.ranOn < 0.09 && h.on !== null && h.on < 800 && !h.back, { stopped: h.stopped, ranOn: h.ranOn, on: h.on, back: h.back });
  ok('muted while playing: then its tone\'s never heard again; the other\'s goes on', after.length > 30 && heard < loud - 30 && kept, { loud: Math.round(loud), heard: Math.round(heard), kept });
  ok('muted while playing: then it plays on, never waiting or held (no 250 ms without a frame) or veiled', how.waits === 0 && how.gap < 250 && how.veiled === 0 && !how.back && how.went > 1.8, how);
  ok('muted while playing: only its sound is made again', JSON.stringify(askedSince(sent)) === '{"video":0,"audio":1}', askedSince(sent));

  await p.evaluate(() => { window.W.light = false; });
  // 2. The top track hidden while it plays: it waits where it was till its picture's made again
  // without it, then goes on, the pattern under it shown from its first frame on.
  from = await now(); sent = Date.now();
  await clicking();
  await p.click(`${T}.tl-head[data-track="${top.id}"] .tl-hidden`);
  await p.waitForTimeout(3000);
  from = (await p.evaluate(() => window.W.clicked)) || from;
  W = await p.evaluate(() => window.W); h = held(W, from, W.clickedT); how = played(W, h.first ? h.first.at : from, from + 3000);
  const reds = W.frames.filter((f) => h.first && f.at >= h.first.at).map((f) => Math.round(f.red));
  ok('hidden while playing: it stops where it was at once (within 0.1 s of the click, two frames at most), never going back, and goes on soon (within 1.5 s)', h.stopped !== null && h.stopped < 100 && h.ranOn < 0.09 && h.on !== null && h.on < 1500 && !h.back, { stopped: h.stopped, ranOn: h.ranOn, on: h.on, back: h.back });
  ok('hidden while playing: from its first frame on, what\'s under it shows (never the red again)', reds.length > 20 && reds.every((r) => r < 60), { first: reds.slice(0, 5), most: Math.max(...reds), before: Math.round(W.frames.filter((f) => f.at < from).at(-1)?.red) });
  ok('hidden while playing: then it plays on, never waiting or held or veiled', how.waits === 0 && how.gap < 250 && how.veiled === 0 && !how.back && how.went > 1.4, how);
  ok('hidden while playing: only its picture is made again', JSON.stringify(askedSince(sent)) === '{"video":1,"audio":0}', askedSince(sent));

  // 3. Playing lays nothing out again each frame (the playhead's moved without it).
  const cdp = await p.context().newCDPSession(p);
  await cdp.send('Performance.enable');
  const metric = async () => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));
  await p.evaluate(() => { window.W.off = true; });
  const m0 = await metric(); await p.waitForTimeout(3000); const m1 = await metric();
  await p.evaluate(() => { window.W.off = false; });
  const layouts = m1.LayoutCount - m0.LayoutCount, styles = m1.RecalcStyleCount - m0.RecalcStyleCount;
  // (its clock's figures change with each of the timeline's frames (25 a second); nothing else is laid out again)
  ok('playing: laid out again only as its clock changes, not each frame the screen shows (3 s)', layouts <= 3 * 25 + 10 && styles <= 3 * 25 + 30, { layouts, styles, script: Math.round((m1.ScriptDuration - m0.ScriptDuration) * 1000) + ' ms', task: Math.round((m1.TaskDuration - m0.TaskDuration) * 1000) + ' ms' });

  // 4. The playhead dragged while it plays: a stream (of each part) once it rests, not one each move.
  // (where moment s is on screen: as the panel lays it out, see panel.js)
  const ruler = await p.locator(T + '.tl-ruler').boundingBox(), y = ruler.y + ruler.height / 2;
  const px = await p.evaluate((id) => {
    const ctl = moodboard.nodes.get(id).querySelector('.tl')._ctl, tl = ctl.it.timeline, r = ctl.panel.querySelector('.tl-inner').getBoundingClientRect();
    const end = tl.tracks.reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.start + c.duration), m), 0);
    return { left: r.left, k: (ctl.panel.getBoundingClientRect().width / ctl.panel.offsetWidth) * (ctl.panel.clientWidth - 164) * ctl.zoom / Math.max(10, end * 1.15 + 1) };
  }, tl.id);
  const at = (s) => px.left + s * px.k;
  sent = Date.now();
  await p.mouse.move(at(14), y); await p.mouse.down();
  for (let i = 1; i <= 30; i++) { await p.mouse.move(at(14 - i * 0.3), y); await wait(15); }
  await p.mouse.up();
  const rest = await t();
  await p.waitForTimeout(1500);
  const drag = askedSince(sent), on = await t();
  ok('dragged while playing: a stream once it rests, not one each move (30 moves)', drag.video <= 2 && drag.audio <= 2, drag);
  ok('dragged while playing: then on from where it was left', Math.abs(rest - 5) < 0.6 && on > rest + 0.5, { rest, on });

  await p.evaluate(`${PL}.pause()`);
  ok('no errors', errs.length === 0, errs);
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
