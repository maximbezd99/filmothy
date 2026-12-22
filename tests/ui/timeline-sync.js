// A timeline's preview keeps its sound with its picture however long it plays (web/timeline/player.js,
// feed.js): through cuts, a track muted while it plays (its sound made again and put in place), and a
// jump. A video with a white flash and a beep at each whole second, played by the browser as it is,
// is the measure: what the way of measuring adds (the sound taken off the page) is the same for both.
//
// Two clocks are looked at. The video's own (its currentTime, which goes by its sound): where on it
// each beep's heard says where the sound was put, and it must be where the video itself puts it, to
// the millisecond, all the way. And the frames shown: the browser picks which frame to show at each of
// the screen's refreshes, and how it lines them up can differ by a fraction of a frame each time a
// stream starts (the video itself, played twice, differs so too); so what's seen is held to within
// what can't be noticed (sound later than picture by up to 45 ms).
const { chromium } = require('./browser'); const path = require('path'), { execFileSync } = require('child_process'), os = require('os'), fs = require('fs');
const B = process.env.BASE, ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const FF = path.join(process.env.MOODBOARD_FFMPEG_DIR || '/usr/bin', 'ffmpeg');
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.json();
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const SECS = 64;

// A video `secs` long: black, white for 0.2 s from each whole second, and a 1 kHz beep for 0.1 s
// from each whole second. With `hum`: instead, a quiet low tone all along (and no flashes).
function made(secs, hum) {
  const out = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'tl-sync-')), 'v.mp4');
  const video = hum ? `color=c=gray:size=320x180:rate=25:duration=${secs}`
    : `color=c=black:size=320x180:rate=25:duration=${secs},drawbox=c=white:t=fill:enable='lt(mod(t\\,1)\\,0.2)'`;
  const sound = hum ? `aevalsrc='0.01*sin(2*PI*150*t)':s=48000:d=${secs}` : `aevalsrc='0.5*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d=${secs}`;
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', video, '-f', 'lavfi', '-i', sound,
    '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '25', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '128k', '-shortest', out]);
  return fs.readFileSync(out);
}

// Watches video `v` (from now): each frame shown (when, its moment), and when each beep's heard (to
// the sample, on the page's clock), into window[`key`].
function watching([key, sel]) {
  const v = sel ? document.querySelector(sel) : window.__v, out = window[key] = { frames: [], flashes: [], beeps: [], waits: [], clock: [], stops: [] };
  // (each time it stopped and went on again: held for a change, or a jump)
  for (const e of ['pause', 'seeking']) v.addEventListener(e, () => out.stops.push(performance.now()));
  const c = Object.assign(document.createElement('canvas'), { width: 8, height: 8 }), cx = c.getContext('2d', { willReadFrequently: true });
  let lit = false;
  const frame = (now, md) => {
    if (out.done) return;
    out.frames.push([md.expectedDisplayTime || now, md.mediaTime]);
    cx.drawImage(v, 0, 0, 8, 8);
    const d = cx.getImageData(0, 0, 8, 8).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += d[i];
    const on = sum / 64 > 128;
    if (on && !lit) out.flashes.push(md.mediaTime);
    lit = on;
    v.requestVideoFrameCallback(frame);
  };
  v.requestVideoFrameCallback(frame);
  v.addEventListener('waiting', () => out.waits.push(+v.currentTime.toFixed(2)));
  const ac = window.__ac ||= new AudioContext(), an = Object.assign(ac.createAnalyser(), { fftSize: 8192, smoothingTimeConstant: 0 });
  (v.__src ||= ac.createMediaElementSource(v)).connect(an); an.connect(ac.destination);
  const buf = new Float32Array(an.fftSize), rate = ac.sampleRate;
  const tick = () => {
    if (out.done) return;
    an.getFloatTimeDomainData(buf);
    if (!v.paused) out.clock.push([performance.now(), v.currentTime]);
    // (when the newest sample's heard, on the page's clock)
    const ts = ac.getOutputTimestamp(), newest = ts.performanceTime + (ac.currentTime - ts.contextTime) * 1000;
    for (let i = 480; i < buf.length; i++) {
      if (Math.abs(buf[i]) < 0.15) continue;
      let quiet = true;
      for (let j = i - 480; j < i - 24 && quiet; j++) quiet = Math.abs(buf[j]) < 0.05;   // (not its first rise)
      if (!quiet) continue;
      const at = newest - ((buf.length - i) / rate) * 1000;
      if (!out.beeps.some((b) => Math.abs(b - at) < 500)) out.beeps.push(at);
      break;
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

// Where on the video's clock each beep's heard: how long after its whole second (ms), which second
// that is: [[second, after]]. (Its clock, from the frames shown about then: each is shown at the
// screen's next refresh after its moment, so the soonest of them, against their moments, is the clock
// itself, within a little.)
// (only those of the same stretch of play as moment `b`, between the times it stopped (held for a
// change, or jumped): what's either side of one doesn't line up; and a while of it before the
// moment, since just after it starts its clock isn't yet steady)
function stretch(samples, b, stops) {
  const from = Math.max(-Infinity, ...stops.filter((x) => x <= b)), to = Math.min(Infinity, ...stops.filter((x) => x > b));
  if (from > b - 700) return [];
  return samples.filter(([at]) => Math.abs(at - b) < 1000 && at > from && at < to);
}
function byClock(w) {
  return w.beeps.map((b) => {
    const near = stretch(w.clock, b, w.stops);
    if (near.length < 20 || near.some(([, t], i) => i && t < near[i - 1][1])) return null;
    const zero = Math.min(...near.map(([at, t]) => at - t * 1000)), t = (b - zero) / 1000, k = Math.round(t);
    return [k, Math.round((t - k) * 1000)];
  }).filter(Boolean);
}
function pairs(w) {
  return w.beeps.map((b) => {
    const near = stretch(w.frames, b, w.stops);
    if (near.length < 20 || near.some(([, t], i) => i && t < near[i - 1][1])) return null;   // (few frames, or a jump in them)
    const zero = Math.min(...near.map(([at, t]) => at - t * 1000)), t = (b - zero) / 1000, k = Math.round(t);
    return w.flashes.some((f) => Math.abs(f - k) < 0.05) ? [k, Math.round((t - k) * 1000)] : null;
  }).filter(Boolean);
}
const median = (xs) => { const s = [...xs].sort((a, b) => a - b); return s[s.length >> 1]; };

(async () => {
  await api('POST', '/api/create', { name: 'sync' });
  const up = (name, x, body) => api('POST', `/api/images?name=${name}&x=${x}&y=0`, body);
  const beeps = await up('beeps.mp4', 1400, made(SECS)), hum = await up('hum.mp4', 1800, made(SECS, true));
  for (let i = 0; i < 300 && !((await api('GET', '/api/items/' + beeps.id)).seconds && (await api('GET', '/api/items/' + hum.id)).seconds); i++) await wait(100);
  const file = (await api('GET', '/api/items/' + beeps.id)).url;
  // The beeps cut into four (each from a whole second, so the flashes stay on whole seconds), a hum
  // under them on a track of its own (muted while it plays: the sound's made again).
  const tl = await api('POST', '/api/timelines', { name: 'Sync', size: '320x180', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: beeps.id, track: 'V1', start: 0, from: 0, duration: 16 },
    { op: 'add_clip', item: beeps.id, track: 'V1', start: 16, from: 30, duration: 16 },
    { op: 'add_clip', item: beeps.id, track: 'V1', start: 32, from: 5, duration: 16 },
    { op: 'add_clip', item: beeps.id, track: 'V1', start: 48, from: 40, duration: 16 },
    { op: 'add_clip', item: hum.id, track: 'A1', start: 0, duration: 64 }] });
  const hummed = tl.timeline.tracks.find((t) => t.clips.some((c) => c.item === hum.id));
  const br = await chromium.launch({ args: ['--autoplay-policy=no-user-gesture-required'] });
  const p = await (await br.newContext({ viewport: { width: 1300, height: 900 } })).newPage(), errs = [];
  p.on('pageerror', (e) => errs.push(e.message)); p.on('console', (m) => m.type() === 'error' && errs.push(m.text()));
  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady);
  await p.waitForSelector(`.item[data-id="${tl.id}"] .tl-clip`);

  // 1. The video itself, as the browser plays it: how far apart its flashes and beeps are, measured so.
  await p.evaluate((src) => { const v = window.__ref = Object.assign(document.createElement('video'), { src, muted: false, playsInline: true }); v.id = 'ref'; v.style.cssText = 'position:fixed;left:0;top:0;width:160px'; document.body.append(v); }, file);
  await p.evaluate(watching, ['ref', '#ref']);
  await p.evaluate(async () => { await window.__ac.resume(); await window.__ref.play(); });
  await wait(12500);
  const refW = await p.evaluate(() => { window.ref.done = true; window.__ref.pause(); window.__ref.remove(); return window.ref; });
  const ref = pairs(refW).filter(([t]) => t >= 1);
  ok('the video as it is: its beeps found with its flashes', ref.length >= 9 && byClock(refW).length >= 9, { n: ref.length, apart: median(ref.map(([, d]) => d)) });

  // 2. The preview, a minute: the hum muted at 22 s (its sound made again), a jump at 40 s back to 30 s.
  await p.evaluate((id) => moodboard.focusItem(id), tl.id); await p.waitForTimeout(1500);
  const PL = `moodboard.nodes.get(${JSON.stringify(tl.id)}).querySelector('.tl')._ctl.player`;
  await p.evaluate(`window.__v = ${PL}.vid`);
  await p.evaluate(watching, ['seen', null]);
  await p.click(`.item[data-id="${tl.id}"] .tl-play`);
  await p.waitForFunction(`${PL}.t > 22`, null, { timeout: 60000, polling: 100 });
  let asked = 0;
  p.on('request', (r) => { if (/\/live\?.*part=audio/.test(r.url())) asked++; });
  const mutedAt = await p.evaluate(`${PL}.vid.currentTime`);
  await p.click(`.item[data-id="${tl.id}"] .tl-head[data-track="${hummed.id}"] .tl-muted`);
  await p.waitForFunction(`${PL}.t > 40`, null, { timeout: 60000, polling: 100 });
  const remade = asked;   // (the jump after may ask again too, if 30 s is no longer kept)
  await p.evaluate(`${PL}.seek(30)`);
  await p.waitForFunction(`${PL}.t > 63 || !${PL}.playing`, null, { timeout: 60000, polling: 200 });
  const seen = await p.evaluate(() => { window.seen.done = true; return window.seen; });
  // (not the beeps about the jump: their second's cut short)
  const edge = (k) => k === 39 || k === 40;
  const heard = byClock(seen).filter(([k]) => k >= 1 && !edge(k)), sure = median(byClock(refW).filter(([k]) => k >= 1).map(([, d]) => d));
  const off = heard.map(([k, d]) => [k, d - sure]), most = Math.max(...off.map(([, d]) => Math.abs(d)));
  // (where the sound is can only change where a stream of it starts, and holds till the next: a beep
  // a little off alone, those either side of it right, is the measuring, a moment's hitch in when the
  // page heard it; a sound out of place is out for every beep after)
  const bad = (i) => Math.abs(off[i][1]) > 2, stray = off.map((_, i) => i).filter(bad);
  const placed = most <= 6 && stray.length <= 3 && stray.every((i) => i > 0 && i < off.length - 1 && !bad(i - 1) && !bad(i + 1));
  ok('its beeps heard all the way (a minute: at least 50)', heard.length >= 50, { n: heard.length, beeps: seen.beeps.length });
  ok('the sound is where the video itself has it, on its clock, all the way: through cuts, a track muted, a jump (within 2 ms, each; a few beeps, alone, to 6 ms)', placed, { most, stray: stray.map((i) => off[i]), off });
  const shown = pairs(seen).filter(([k]) => k >= 1 && !edge(k)), base = median(pairs(refW).filter(([k]) => k >= 1).map(([, d]) => d));
  const apart = shown.map(([k, d]) => [k, d - base]), far = Math.max(...apart.map(([, d]) => Math.abs(d)));
  ok('as seen: each beep with its flash as in the video itself (within 45 ms)', shown.length >= 50 && far <= 45, { far, apart });
  // (within a stream, what's seen keeps its place: the first stream's 22 s, to the millisecond or two)
  const steady = apart.filter(([k]) => k < 22).map(([, d]) => d);
  ok('as seen: no drift while a stream plays (its first 22 s within 3 ms)', Math.max(...steady) - Math.min(...steady) <= 3, steady);
  ok('the sound was made again for the track muted (once)', remade === 1, remade);
  // (the first wait is the start's, before the first frame; then, held where the track was muted
  // till its sound's made again, and the jump's)
  const waits = seen.waits.filter((t) => t > 0.5);
  ok('never waited but where the track was muted (held for it) and for the jump', waits.length <= 2 && waits.every((t) => Math.abs(t - 30) < 0.5 || Math.abs(t - mutedAt) < 0.1), { waits: seen.waits, mutedAt });
  ok('no errors', errs.length === 0, errs);
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
