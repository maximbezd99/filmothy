// Timelines on the board: the preview shows what the server renders, and what's done on the
// tracks (dropping items on them, moving, trimming, splitting, muting, undoing) becomes edits;
// an assistant's edits show at once. And sounds, with their shape and a play button.
const { chromium } = require('./browser'); const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.headers.get('content-type')?.includes('json') ? r.json() : Buffer.from(await r.arrayBuffer());
};
function wav(secs) {
  const n = secs * 8000, b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(8000, 24); b.writeUInt32LE(16000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(i / 3) * 9000 * (1 + Math.sin(i / 4000))), 44 + i * 2);
  return b;
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  await api('POST', '/api/create', { name: 'edit' });
  const v = await api('POST', '/api/images?name=clip.mp4&x=1400&y=450', fs.readFileSync(S + '/clip.mp4'));
  const words = await api('POST', '/api/texts', { text: 'Hello', x: 1400, y: 100 });
  const tone = await api('POST', '/api/images?name=tone.wav&x=1400&y=300', wav(2));
  for (let i = 0; i < 100 && !(await api('GET', '/api/items/' + v.id)).seconds; i++) await wait(100);
  for (let i = 0; i < 100 && !(await api('GET', '/api/items/' + tone.id)).wave; i++) await wait(100);
  const tl = await api('POST', '/api/timelines', { name: 'Cut', size: undefined, aspect: '16:9', x: 500, y: 0, ops: [{ op: 'add_clip', item: v.id }, { op: 'add_clip', item: tone.id }] });
  const get = () => api('GET', '/api/timelines/' + tl.id);
  const T = `.item[data-id="${tl.id}"] `;

  const br = await chromium.launch(), errs = [];
  const p = await (await br.newContext({ viewport: { width: 1400, height: 900 } })).newPage(); p.setDefaultTimeout(8000);
  p.on('pageerror', (e) => errs.push(e.message));

  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady); await p.waitForSelector(T + '.tl-lane');
  await p.evaluate(() => moodboard.fit()); await p.waitForTimeout(1200);
  ok('tracks drawn', (await p.locator(T + '.tl-head').count()) === 2 && (await p.locator(T + '.tl-clip').count()) === 2);
  const bars = await p.locator(`.item[data-id="${tone.id}"] .aud-wave i`).count();
  ok('a sound shows its shape', bars === 96, bars);

  // The preview, paused, is the frame the server renders (as near as a browser's decoder and a JPEG allow).
  const ruler = await p.locator(T + '.tl-ruler').boundingBox(), clipBox = await p.locator(T + '.tl-clip').first().boundingBox();
  const k = clipBox.width / 3;   // px a second (the video is 3 s)
  const at = (s) => ruler.x + s * k;
  // (compared after a linear colour fit: a browser may decode an untagged video with another colour
  // matrix than the server, which isn't what's checked here; it is the frame, where it is, its size)
  const found = [];
  for (const s of [0.5, 1.5, 2.5]) {
    await p.mouse.click(at(s), ruler.y + 8); await p.waitForTimeout(900);
    const n = await p.evaluate((sel) => document.querySelector(sel + '.tl')._ctl.player.t, T);   // (where the click put the playhead)
    const shot = (await p.locator(T + '.tl-view').screenshot()).toString('base64');
    found.push(await p.evaluate(async ([shot, id, n]) => {
      const mine0 = await createImageBitmap(await (await fetch('data:image/png;base64,' + shot)).blob()), w = mine0.width, h = mine0.height;
      const read = (img) => { const g = new OffscreenCanvas(w, h).getContext('2d'); g.drawImage(img, 0, 0, w, h); return g.getImageData(0, 0, w, h).data; };
      const frame = async (t) => { const img = new Image(); img.src = `/api/timelines/${id}/frame?t=${t}&width=${w}`; await img.decode(); return read(img); };
      const mine = read(mine0);
      // PSNR of mine against `theirs` mapped by the best affine colour map (least squares, per channel)
      const fitted = (theirs) => {
        const A = Array.from({ length: 4 }, () => new Float64Array(4)), Bv = Array.from({ length: 3 }, () => new Float64Array(4));
        for (let i = 0; i < mine.length; i += 4) {
          const x = [theirs[i], theirs[i + 1], theirs[i + 2], 1];
          for (let r = 0; r < 4; r++) { for (let c = 0; c < 4; c++) A[r][c] += x[r] * x[c]; for (let ch = 0; ch < 3; ch++) Bv[ch][r] += x[r] * mine[i + ch]; }
        }
        const solve = (M, b) => { const m = M.map((row, r) => [...row, b[r]]); for (let c = 0; c < 4; c++) { let p = c; for (let r = c + 1; r < 4; r++) if (Math.abs(m[r][c]) > Math.abs(m[p][c])) p = r; [m[c], m[p]] = [m[p], m[c]]; for (let r = 0; r < 4; r++) if (r !== c) { const f = m[r][c] / m[c][c]; for (let k = c; k < 5; k++) m[r][k] -= f * m[c][k]; } } return m.map((row, r) => row[4] / row[r]); };
        const W = Bv.map((b) => solve(A, b));
        let se = 0;
        for (let i = 0; i < mine.length; i += 4) for (let ch = 0; ch < 3; ch++) { const v = W[ch][0] * theirs[i] + W[ch][1] * theirs[i + 1] + W[ch][2] * theirs[i + 2] + W[ch][3]; se += (mine[i + ch] - v) ** 2; }
        return Math.round(10 * Math.log10(255 * 255 / (se / (mine.length * 0.75))) * 10) / 10;
      };
      return { at: fitted(await frame(n)), before: fitted(await frame(Math.max(0, n - 0.1))), after: fitted(await frame(n + 0.1)) };
    }, [shot, tl.id, n]));
  }
  ok('the preview is the server\'s frame at the playhead (PSNR, dB: at least 25, and 6 better than 0.1 s either side)', found.every((f) => f.at >= 25 && f.at > Math.max(f.before, f.after) + 6), found);
  const clock = await p.locator(T + '.tl-clock').textContent();
  ok('the clock says where', /^0:02\.15 \//.test(clock), clock);

  // Drop a text onto V1 after the video: a clip.
  const tn = await p.evaluate((id) => { const r = moodboard.nodes.get(id).getBoundingClientRect(); return [r.x + 15, r.y + 10]; }, words.id);
  const lane = await p.locator(T + '.tl-lane').first().boundingBox();
  await p.mouse.move(...tn); await p.mouse.down();
  for (let i = 1; i <= 15; i++) await p.mouse.move(tn[0] + (at(3.2) - tn[0]) * i / 15, tn[1] + (lane.y + 12 - tn[1]) * i / 15);
  ok('a track lights up under what\'s dragged', await p.locator(T + '.tl-lane.drop').count() === 1);
  await p.mouse.up(); await p.waitForTimeout(800);
  let now = await get();
  const added = now.clips.find((c) => c.item === words.id);
  ok('dropped onto the track: a clip', added && added.track_name === 'V1' && Math.abs(added.start - 3.2) < 0.15, added);
  const back = await p.evaluate((id) => { const it = moodboard.all.get(id); return [it.x, it.y]; }, words.id);
  ok('the text stays where it was', back[0] === 1400 && back[1] === 100, back);

  // Move it later, then trim its end.
  const box = async (id) => p.locator(`${T}.tl-clip[data-clip="${id}"]`).boundingBox();
  let b = await box(added.id);
  await p.mouse.move(b.x + b.width / 2, b.y + b.height / 2); await p.mouse.down(); await p.mouse.move(b.x + b.width / 2 + k, b.y + b.height / 2, { steps: 6 }); await p.mouse.up(); await p.waitForTimeout(700);
  now = await get(); let c = now.clips.find((x) => x.id === added.id);
  ok('moved a second later', Math.abs(c.start - added.start - 1) < 0.1, [added.start, c.start]);
  b = await box(added.id);
  await p.mouse.move(b.x + b.width - 2, b.y + b.height / 2); await p.mouse.down(); await p.mouse.move(b.x + b.width - 2 - k, b.y + b.height / 2, { steps: 6 }); await p.mouse.up(); await p.waitForTimeout(700);
  now = await get(); const c2 = now.clips.find((x) => x.id === added.id);
  ok('trimmed a second off its end', Math.abs(c2.end - c2.start - 2) < 0.1, c2);
  // (a title can be made longer at its start too)
  b = await box(added.id);
  await p.mouse.move(b.x + 2, b.y + b.height / 2); await p.mouse.down(); await p.mouse.move(b.x + 2 - k / 2, b.y + b.height / 2, { steps: 6 }); await p.mouse.up(); await p.waitForTimeout(700);
  const c3 = (await get()).clips.find((x) => x.id === added.id);
  ok('and half a second added at its start', Math.abs(c3.start - (c2.start - 0.5)) < 0.1 && Math.abs(c3.end - c2.end) < 0.01, c3);

  // Split the video at the playhead (S), remove a part (Delete), undo that.
  await p.mouse.click(at(1), ruler.y + 8);
  b = await box(now.clips.find((x) => x.item === v.id).id);
  await p.mouse.click(b.x + 5, b.y + b.height / 2); await p.keyboard.press('s'); await p.waitForTimeout(700);
  now = await get();
  ok('split in two at the playhead', now.clips.filter((x) => x.item === v.id).map((x) => [x.start, x.end]).join() === '0,1,1,3', now.clips.map((x) => [x.name, x.start, x.end]));
  await p.keyboard.press('Delete'); await p.waitForTimeout(700);
  ok('the selected part removed', (await get()).clips.filter((x) => x.item === v.id).length === 1);
  await p.keyboard.press('Control+z'); await p.waitForTimeout(900);
  ok('and back again (undo)', (await get()).clips.filter((x) => x.item === v.id).length === 2);

  // Mute the sound's track.
  await p.locator(`${T}.tl-head:has-text("A1") .tl-muted`).click(); await p.waitForTimeout(700);
  ok('muted', (await get()).timeline.tracks.find((t) => t.name === 'A1').muted === true);

  // An assistant's edit shows at once, without a reload.
  await api('POST', `/api/timelines/${tl.id}/edit`, { ops: [{ op: 'add_track', kind: 'video', name: 'Titles' }] });
  await p.waitForTimeout(1500);
  ok('an edit from elsewhere shows', await p.locator(`${T}.tl-head:has-text("Titles")`).count() === 1);

  // Play: the playhead moves.
  await p.mouse.click(at(0), ruler.y + 8); await p.locator(T + '.tl-play').click(); await p.waitForTimeout(1000);
  const t1 = await p.locator(T + '.tl-clock').textContent();
  ok('it plays', !/^0:00\.00/.test(t1), t1);
  const how = await p.evaluate((sel) => { const pl = document.querySelector(sel + '.tl')._ctl.player; return { stream: !!pl.feed, near: Math.abs(pl.vid.currentTime - pl.t) < 0.1, sound: !pl.vid.muted, shown: pl.stage.classList.contains('live') }; }, T);
  ok('it plays the video the server makes as it plays, with its sound; the playhead goes by it', how.stream && how.near && how.sound && how.shown, how);
  await p.screenshot({ path: process.env.OUT + '/edit.png' });

  // The wheel over the tracks: up and down is the board's; sideways scrolls them (if they're longer
  // than they show), the whole gesture, the board staying put even at their end. Nothing to select first.
  const view = () => p.evaluate(() => ({ ...moodboard.view })), pause = () => p.waitForTimeout(400);   // (a new gesture)
  const left = () => p.evaluate((sel) => document.querySelector(sel + '.tl-scroll').scrollLeft, T);
  await p.evaluate(() => moodboard.select(null));
  let rl = await p.locator(T + '.tl-ruler').boundingBox(); await p.mouse.click(rl.x + 20, rl.y + 8);
  ok('a click on the tracks doesn\'t select the timeline', await p.evaluate(() => !moodboard.selectedId));
  // (over the first track, where it's in view: zooming keeps the playhead where it is, so the tracks may be scrolled along)
  const overLane = async () => { const l = await p.locator(T + '.tl-lane').first().boundingBox(), sc = await p.locator(T + '.tl-scroll').boundingBox(); await p.mouse.move(Math.max(l.x, sc.x) + 40, l.y + 10); };
  await overLane();
  let v0 = await view(); await p.mouse.wheel(0, 120); await pause(); let v1 = await view();
  ok('up and down over the tracks pans the board', Math.abs(v0.y - v1.y - 120) < 2 && v0.s === v1.s, [v0, v1]);
  v0 = await view(); await p.mouse.wheel(120, 0); await pause(); v1 = await view();
  ok('sideways, with all of them in view: the board\'s too', Math.abs(v0.x - v1.x - 120) < 2, [v0.x, v1.x]);
  // (zoomed in, the lanes are wider than the panel: they scroll across)
  for (let i = 0; i < 2; i++) await p.locator(T + '.tl-zoom').nth(1).click();
  await overLane();
  let lz = await left(); v0 = await view(); await p.mouse.wheel(120, 0); await pause(); v1 = await view();
  ok('sideways scrolls the tracks, not the board', await left() > lz && v0.x === v1.x && v0.y === v1.y, [lz, await left(), v0, v1]);
  let l0 = await left(); v0 = await view(); await p.mouse.wheel(0, 150); await pause(); v1 = await view();
  ok('up and down still pans the board, the tracks stay', await left() === l0 && Math.abs(v0.y - v1.y - 150) < 2, [l0, await left(), v0.y, v1.y]);
  await overLane();
  l0 = await left(); await p.keyboard.down('Shift'); await p.mouse.wheel(0, 150); await p.keyboard.up('Shift'); await pause();
  ok('Shift and a mouse wheel scroll them', await left() > l0, [l0, await left()]);
  v0 = await view(); for (let i = 0; i < 30; i++) { await p.mouse.wheel(300, 0); await p.waitForTimeout(30); } await pause(); v1 = await view();
  const end = await p.evaluate((sel) => { const n = document.querySelector(sel + '.tl-scroll'); return n.scrollWidth - n.clientWidth - n.scrollLeft; }, T);
  ok('to their end and on, one gesture: the board stays put', end < 2 && v0.x === v1.x && v0.y === v1.y, [end, v0, v1]);
  ok('no errors', errs.length === 0, errs);
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
