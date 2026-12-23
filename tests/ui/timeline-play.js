// The preview as it plays: its pace, its frames against the server's, sound, edits, jumps, scrubbing,
// zoom and quality.
const { api, errors, ok, openBoard, readFile, run, wait } = require('./browser'), { wav } = require('../lib/media');
const { uploadAll, open, focus, timeline, streamsAsked } = require('./timeline-kit');

async function watch(p, id, { stopAt = Infinity, during } = {}) {
  await p.evaluate(([id, stopAt]) => {
    const h = filmothy.timeline(id), v = h.video;
    const out = window.seen = { frames: [], level: [], streams: new Set(), clicked: null, done: false, waits: 0 };
    const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
    h.stage.closest('.tl').querySelector('.tl-play').addEventListener('click', () => {
      out.clicked = performance.now();
      if (!window.ear) {
        const ac = new AudioContext(), an = ac.createAnalyser();
        ac.createMediaElementSource(v).connect(an);
        an.connect(ac.destination);
        window.ear = an;
      }
    }, { once: true, capture: true });
    const frame = (now, md) => {
      if (out.done) return;
      cx.drawImage(v, 0, 0, 32, 18);
      const px = Array.from(cx.getImageData(0, 0, 32, 18).data);
      out.frames.push({ at: md.expectedDisplayTime || now, t: md.mediaTime, n: md.presentedFrames, live: h.stage.classList.contains('live'), px });
      v.requestVideoFrameCallback(frame);
    };
    v.requestVideoFrameCallback(frame);
    v.addEventListener('waiting', () => { if (out.frames.length && !out.done) out.waits++; });
    let buf = new Float32Array(2048);
    const tick = () => {
      const s = h.status(), feeding = s.stream?.lanes.video.feeding;
      if (feeding) out.streams.add(feeding);
      if (window.ear && s.playing && s.began) {
        // A shorter buffer would get the analyser's oldest samples, not its newest.
        if (buf.length !== window.ear.fftSize) buf = new Float32Array(window.ear.fftSize);
        window.ear.getFloatTimeDomainData(buf);
        out.level.push([s.t, Math.sqrt(buf.reduce((sum, x) => sum + x * x, 0) / buf.length)]);
      }
      if (out.clicked && (!s.playing || s.t >= stopAt)) { out.done = true; out.streams = out.streams.size; return; }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }, [id, stopAt]);
  await p.click(`.item[data-id="${id}"] .tl-play`);
  if (during) {
    await p.waitForFunction(() => window.seen.frames.length > 0 && performance.now() - window.seen.frames[0].at > 1000);
    await during();
  }
  await p.waitForFunction(() => window.seen.done, null, { timeout: 30000 });
  return p.evaluate(() => window.seen);
}

async function against(p, id, frames) {
  return p.evaluate(async ([id, frames]) => {
    const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
    const out = [];
    for (const f of frames) {
      const url = `/api/boards/${filmothy.board.id}/timelines/${id}/frame?t=${(f.t + 0.01).toFixed(4)}&width=320`;
      const img = await createImageBitmap(await (await fetch(url)).blob());
      cx.drawImage(img, 0, 0, 32, 18);
      const want = cx.getImageData(0, 0, 32, 18).data;
      let d = 0;
      for (let i = 0; i < want.length; i++) if (i % 4 !== 3) d += Math.abs(want[i] - f.px[i]);
      out.push([+f.t.toFixed(3), Math.round(d / (want.length * 0.75) * 10) / 10]);
    }
    return out;
  }, [id, frames]);
}

function thumbs() {
  window.thumb = (src) => {
    const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), x = c.getContext('2d', { willReadFrequently: true });
    x.drawImage(src, 0, 0, 32, 18);
    return x.getImageData(0, 0, 32, 18).data;
  };
  window.apart = (a, b) => {
    let s = 0;
    for (let i = 0; i < a.length; i++) if (i % 4 !== 3) s += Math.abs(a[i] - b[i]);
    return Math.round(s / (a.length * 0.75) * 10) / 10;
  };
}

run(async () => {
  await api('POST', '/api/boards', { name: 'play' });
  const [a, b, tone] = await uploadAll([['clip.mp4', readFile('clip.mp4')], ['shots.mp4', readFile('shots.mp4')], ['tone.wav', wav(2)]],
    (it) => (it.kind === 'audio' ? it.wave : it.seconds));
  const tl = await api('POST', '/timelines', { name: 'Cuts', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: a.id, track: 'V1', start: 0, duration: 2.5 },
    { op: 'add_clip', item: b.id, track: 'V1', start: 2.5, from: 1, duration: 2 },
    { op: 'add_clip', item: a.id, track: 'V1', start: 4.5, from: 0.5, duration: 2 },
    { op: 'add_clip', item: tone.id, track: 'A1', start: 2, duration: 2 }] });
  const p = await open();
  await focus(p, tl.id);
  const H = timeline(p, tl.id), PLAY = H.sel + '.tl-play';
  await p.evaluate(thumbs);

  let s = await watch(p, tl.id);
  const shown = s.frames.filter((f) => f.live), first = s.frames[0];
  ok('it starts at once (the first frame within 1.5 s of the click)', first && first.at - s.clicked < 1500, first && Math.round(first.at - s.clicked) + ' ms');
  // A busy page isn't told of every frame shown: `n` counts them.
  const gaps = s.frames.slice(1).map((f, i) => (f.at - s.frames[i].at) / Math.max(1, f.n - s.frames[i].n));
  const most = Math.max(...gaps), seen = s.frames.at(-1).n - first.n + 1;
  ok('once begun, it never waits for the server', s.waits === 0, s.waits + ' times');
  // 0.5 s allows for a machine busy with other tests; the stream running dry is the check above.
  ok('it doesn\'t stall (no 0.5 s without a new frame)', most < 500, Math.round(most) + ' ms at most');
  ok('nearly every frame is shown (90% of them)', seen >= 0.9 * 6.5 * 25, seen + ' of ' + 6.5 * 25);
  const back = s.frames.slice(1).filter((f, i) => f.t < s.frames[i].t - 1e-3);
  ok('it never goes back (no start shown again)', back.length === 0, back.map((f) => f.t));
  const took = (s.frames.at(-1).at - first.at) / 1000, went = s.frames.at(-1).t - first.t;
  ok('at the clock\'s pace (within 5%)', Math.abs(took / went - 1) < 0.05, { took, went });
  ok('once begun, the video is what shows', shown.length >= s.frames.length - 2, [shown.length, s.frames.length]);
  const near = s.frames.filter((f, i) => i % 4 === 0 || [2.5, 4.5].some((c) => f.t >= c && f.t < c + 0.12));
  const diff = await against(p, tl.id, near), off = diff.filter(([, d]) => d > 12);
  ok('every frame is the server\'s for its moment, through the cuts (difference at most 12 of 255)', off.length === 0,
    off.length ? off : 'worst ' + Math.max(...diff.map(([, d]) => d)));
  const loud = s.level.filter(([t]) => t > 2.15 && t < 3.85), quiet = s.level.filter(([t]) => t < 1.85 || t > 4.15);
  const highest = (xs) => (xs.length ? Math.max(...xs.map(([, l]) => l)) : -1), lowest = (xs) => (xs.length ? Math.min(...xs.map(([, l]) => l)) : -1);
  ok('the sound is heard while there\'s some (2-4 s), and only then', loud.length > 20 && lowest(loud) > 0.05 && highest(quiet) < 0.01,
    { while: lowest(loud), else: highest(quiet), n: loud.length });

  await H.seek(3);
  await p.waitForTimeout(500);
  s = await watch(p, tl.id, { stopAt: 4.4 });
  const f0 = s.frames[0];
  ok('from the middle: starts at once, there', f0 && f0.at - s.clicked < 1500 && Math.abs(f0.t - 3) < 0.05, f0 && [Math.round(f0.at - s.clicked), f0.t]);

  await p.click(PLAY);
  const paused = await H.status();
  await p.waitForTimeout(600);
  s = await watch(p, tl.id, { stopAt: paused.t + 1 });
  const same = (await H.status()).stream?.n === paused.stream?.n;
  ok('paused and played on: on from there, without starting over',
    same && s.frames.length && Math.abs(s.frames[0].t - paused.t) < 0.1 && s.frames[0].at - s.clicked < 500, [same, paused.t, s.frames[0]?.t]);
  await p.click(PLAY);

  await H.seek(0.5);
  let at = 0;
  s = await watch(p, tl.id, { stopAt: 4, during: async () => {
    at = (await H.status()).t;
    const clip = (await api('GET', `/timelines/${tl.id}`)).timeline.tracks[0].clips[1].id;
    await api('POST', `/timelines/${tl.id}/edit`, { ops: [{ op: 'update_clip', clip, from: 0 }] });
  } });
  const after = s.frames.filter((f) => f.at > s.frames[0].at + 1000), jumped = after.slice(1).filter((f, i) => f.t < after[i].t - 1e-3 && f.t < at - 0.2);
  ok('an edit while playing: on from the playhead, with it', s.streams >= 2 && jumped.length === 0 && s.frames.at(-1).t > 3.5,
    { streams: s.streams, at, jumped: jumped.map((f) => f.t) });

  await p.route(/\/frame\?/, async (r) => { await wait(900); r.continue().catch(() => {}); });
  await p.evaluate((id) => { const h = filmothy.timeline(id); h.pause(); h.seek(2.6); }, tl.id);
  await p.click(PLAY);
  await H.until((s) => s.t > 4.8);
  const jump = await p.evaluate(async (id) => {
    const h = filmothy.timeline(id), was = h.status().t, onScreen = thumb(h.video);
    h.forgetFrames();   // nothing kept to show at once
    await h.dropBuffered(0, 4);
    h.seek(1);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    const { screen } = h.status(), frozen = thumb(h.frozenPicture);
    const first = await createImageBitmap(await (await fetch(`/api/boards/${filmothy.board.id}/timelines/${id}/frame?t=2.61&width=320`)).blob());
    return { was, frozen: screen.frozen, veiled: screen.stale, same: apart(frozen, onScreen), started: apart(frozen, thumb(first)) };
  }, tl.id);
  // Under load the video may move on a frame between the two looks, about 4 apart; where it started is
  // over 100 away.
  ok('a jump while playing: what was on screen stays, veiled, till the new frame comes',
    jump.frozen && jump.veiled && jump.same < 8 && jump.started > 12, jump);
  await H.until((s) => !s.screen.stale && s.began);
  const on = await H.status();
  ok('then it plays on from there', on.t > 0.9 && !on.screen.frozen, { t: on.t, screen: on.screen });
  await H.pause();

  // Far from where it was paused, so that nothing on screen can stand in for it.
  await p.evaluate((id) => { const h = filmothy.timeline(id); h.stop(); h.forgetFrames(); h.seek(5.6); }, tl.id);
  await p.waitForTimeout(400);
  const veiled = await p.evaluate((id) => {
    const h = filmothy.timeline(id);
    return h.status().screen.stale && getComputedStyle(h.stage, '::before').opacity > 0.5;
  }, tl.id);
  const clear = await H.until((s) => !s.screen.stale, { timeout: 5000 }).then(() => true, () => false);
  ok('stopped, a jump: veiled while its frame comes, then clear', veiled && clear, [veiled, clear]);
  await p.unroute(/\/frame\?/);

  const scrub = await p.evaluate(async (id) => {
    const h = filmothy.timeline(id), out = { veiled: [], at: [] }, next = () => new Promise((r) => requestAnimationFrame(r));
    const look = async (t) => { h.seek(t); await next(); await next(); return h.status(); };
    h.seek(0.5);
    h.play();
    for (let s = h.status(); !(s.began && s.t > 1.6); s = h.status()) await next();
    h.pause();
    await new Promise((r) => setTimeout(r, 300));
    for (const t of [1.2, 1.24, 0.9, 1.5]) {
      const s = await look(t);
      out.veiled.push(s.screen.stale || !s.screen.live);
      out.at.push(+h.video.currentTime.toFixed(2));
    }
    h.stop();
    h.forgetFrames();
    h.seek(3);
    const t0 = performance.now(), fetching = ({ still }) => still.kept < 25 || still.queued || still.fetching;
    while (fetching(h.status()) && performance.now() - t0 < 20000) await new Promise((r) => setTimeout(r, 100));
    out.kept = h.status().still.kept;
    const fps = h.view().timeline.fps;
    out.steps = [];
    for (const t of [3 + 1 / fps, 3 + 2 / fps, 3 - 1 / fps, 3 + 5 / fps]) {
      const s = await look(t);
      out.steps.push(!s.screen.stale && s.still.shown === s.still.wanted);
    }
    out.far = [];
    for (const t of [0.4, 1.3, 4.6, 5.5]) out.far.push(!(await look(t)).screen.stale);
    return out;
  }, tl.id);
  ok('paused, moved within what the stream has: its own frames at once, unveiled',
    scrub.veiled.every((v) => !v) && String(scrub.at) === '1.2,1.24,0.9,1.5', { veiled: scrub.veiled, at: scrub.at });
  ok('stopped: a frame either side of the playhead is there at once, unveiled',
    scrub.kept >= 25 && scrub.steps.every(Boolean), { kept: scrub.kept, steps: scrub.steps });
  ok('stopped: dragged far, a frame near it is there at once, unveiled', scrub.far.every(Boolean), scrub.far);

  const asked = [];
  p.on('request', (r) => { const m = /\/frame\?.*width=(\d+)/.exec(r.url()); if (m) asked.push(+m[1]); });
  const zoom = (k) => p.evaluate(([id, k]) => {
    const r = filmothy.timeline(id).stage.getBoundingClientRect();
    filmothy.zoomAt(r.x + r.width / 2, r.y + r.height / 2, filmothy.view.s * k);
  }, [tl.id, k]);
  await zoom(1 / 4);
  await p.waitForTimeout(500);
  await p.evaluate((id) => { const h = filmothy.timeline(id); h.forgetFrames(); h.seek(1); }, tl.id);
  await p.waitForTimeout(1000);
  const w0 = (await H.status()).still.width;
  await zoom(4);
  await H.until((s, w0) => s.still.width > w0, { arg: w0, timeout: 5000 }).catch(() => {});
  const w1 = (await H.status()).still.width;
  ok('zoomed in on: its frame again, sharper', w1 > w0 && asked.some((w) => w > w0), { before: w0, after: w1, asked });
  await p.evaluate(() => filmothy.fit && filmothy.fit());

  // Within 2.5 s, not at the next try at a larger size, 20 s on.
  const streams = streamsAsked(p), videoAsked = (since) => streams.filter((a) => a.at >= since && a.part === 'video');
  await zoom(1 / 4);
  await p.waitForTimeout(600);
  // Not a seek's own waits: the browser reports one whenever it's told to play while seeking.
  const waits = () => p.evaluate((id) => {
    const h = filmothy.timeline(id);
    window.waits = 0;
    h.video.addEventListener('waiting', () => { if (h.status().began && !h.video.seeking) window.waits++; });
  }, tl.id);
  await waits();
  const from9 = Date.now();
  await H.seek(0);
  await H.play();
  await H.until((s) => s.began && s.t > 0.6);
  const small = (await H.status()).stream.width;
  await zoom(4);
  const grew = await H.until((s, w) => s.stream?.width > w && !s.stream.lanes.video.replacing, { arg: small, timeout: 2500 }).then(() => true, () => false);
  const large = await H.status();
  const kept9 = large.stream.lanes.video.until, from9b = Date.now();
  await zoom(1 / 4);
  const shrank = await H.until((s, w) => s.stream?.width < w && !s.stream.lanes.video.replacing,
    { arg: large.stream.width, timeout: 2500 }).then(() => true, () => false);
  const out9 = await H.status(), waited9 = await p.evaluate(() => window.waits);
  await H.pause();
  ok('zoomed in while it plays: made as large as it\'s shown, within 2.5 s', grew && large.stream.width === large.most && large.stream.width > 1.5 * small,
    { small, large: large.stream.width, shown: large.most, made: videoAsked(from9).map((a) => a.width) });
  ok('zoomed out while it plays: smaller again; it played on, never waiting', shrank && out9.stream.width < large.stream.width && waited9 === 0 && out9.playing,
    { width: out9.stream.width, waits: waited9, playing: out9.playing });
  const asks = videoAsked(from9b).map((a) => a.t);
  ok('zoomed out: made smaller from where what\'s there runs out', asks.length === 1 && asks[0] >= kept9 - 0.1, { asks, there: kept9 });
  await p.evaluate(() => filmothy.fit && filmothy.fit());

  const Q = H.sel + '.tl-qual', choose = async (name) => { await p.click(Q); await p.click(`.tl-menu-item:has-text("${name}")`); };
  const said = () => p.$eval(Q, (b) => [b.textContent, b.title]);
  const auto = await said();
  await p.click(Q);
  await p.waitForSelector('.tl-menu');
  const pinched = await p.evaluate((q) => ['.tl-menu', '.topbar', q].map((sel) => {
    const e = document.querySelector(sel);
    return [sel, !!e && !e.dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: -20, bubbles: true, cancelable: true }))];
  }), Q);
  await p.evaluate(() => dispatchEvent(new PointerEvent('pointerdown')));   // closes the menu
  ok('a pinch over its menu (or a bar) never zooms the page itself', pinched.every(([, kept]) => kept), pinched);
  ok('its quality said: Auto, how large, and why', /^Auto · \d+p$/.test(auto[0]) && /^Preview at \d+×\d+: .+\. Click to choose\.$/.test(auto[1]), auto);
  await H.seek(0.5);
  await H.play();
  await H.until((s) => s.began && s.t > 1);
  await p.evaluate(() => { window.waits = 0; });
  const from10 = Date.now();
  await choose('Full quality');
  const madeFull = (s) => s.stream?.size?.[0] === 640 && !s.stream.lanes.video.replacing && !s.stream.lanes.audio.replacing && s.phase === 'playing';
  await H.until(madeFull, { timeout: 4000 }).catch(() => {});
  await p.waitForTimeout(500);
  const s10 = await H.status(), fulls = streams.filter((a) => a.at >= from10 && a.quality === 'full').map((a) => a.part);
  const full = {
    said: await said(), size: s10.stream?.size, waits: await p.evaluate(() => window.waits), playing: s10.playing,
    kept: await p.evaluate(() => localStorage.getItem('filmothy:preview-quality')),
  };
  await H.pause();
  ok('chosen Full while it plays: its pictures and sound made as exported, then on without waiting',
    fulls.includes('video') && fulls.includes('audio') && String(full.size) === '640,360' && full.waits === 0 && full.playing, { fulls, ...full });
  ok('then said so: Full, at the timeline\'s own size, as exported', full.said[0] === 'Full · 360p' && full.said[1].includes('as exported'), full.said);
  const again = await (await p.context().newPage());
  await openBoard(again);
  await again.waitForSelector(Q);
  const kept = await again.$eval(Q, (b) => b.textContent);
  await again.close();
  ok('kept for next time (this browser)', full.kept === 'full' && kept.startsWith('Full'), { stored: full.kept, said: kept });
  await choose('Auto');
  ok('and Auto again', (await said())[0].startsWith('Auto'), await said());

  const shaped = await api('POST', '/timelines', {
    name: 'Near', size: '848x480', fps: 25, x: 0, y: 1200,
    ops: [{ op: 'add_clip', item: a.id, track: 'V1', start: 0, duration: 1 }]
  });
  const edges = await p.evaluate(async (id) => {
    const img = await createImageBitmap(await (await fetch(`/api/boards/${filmothy.board.id}/timelines/${id}/frame?t=0.5&width=848`)).blob());
    const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }), x = c.getContext('2d');
    x.drawImage(img, 0, 0);
    const row = (y) => {
      const d = x.getImageData(0, y, img.width, 1).data;
      let s = 0;
      for (let i = 0; i < d.length; i += 4) s += d[i] + d[i + 1] + d[i + 2];
      return Math.round(s / (img.width * 3));
    };
    return { top: [row(0), row(4)], bottom: [row(img.height - 1), row(img.height - 5)] };
  }, shaped.id);
  ok('nearly the frame\'s shape: it fills it, edge to edge',
    Math.abs(edges.top[0] - edges.top[1]) < 30 && Math.abs(edges.bottom[0] - edges.bottom[1]) < 30,
    edges);
  ok('no errors', !errors.length, errors);
});
