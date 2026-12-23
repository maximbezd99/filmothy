// The line and controls on a video, not the board's timelines.
const { api, errors, itemSelector, newPage, ok, openBoard, run, shot, upload } = require('./browser');

run(async () => {
  await api('POST', '/api/create', { name: 'nine' });
  const v = await upload('clip.mp4'), V = itemSelector(v.id) + ' ';
  const open = async (options) => {
    const p = await newPage({ viewport: { width: 1000, height: 700 }, ...options }, 6000);
    await openBoard(p);
    await p.waitForSelector(V + '.vid');
    await p.waitForTimeout(700);
    return p;
  };
  const p = await open();
  const st = () => p.evaluate((s) => {
    const q = (x) => document.querySelector(s + x), w = q('video') || { readyState: 0, paused: true, currentTime: 0 };
    const op = (x) => (q(x) ? getComputedStyle(q(x)).opacity : '0'), bar = q('.vid-bar'), r = bar.getBoundingClientRect();
    const lineShown = document.elementFromPoint(r.x + 9, r.bottom - 2)?.closest('.vid-bar');
    return {
      player: !!q('video'), t: w.currentTime, paused: w.paused, rs: w.readyState,
      now: q('.vid-now')?.textContent, tip: q('.vid-tip')?.textContent, tipOn: op('.vid-tip'), ctl: op('.vid-ctl'),
      badge: getComputedStyle(q('.vid-time')).display, fill: q('.vid-bar i')?.style.width,
      line: lineShown ? parseFloat(getComputedStyle(bar, '::before').height) : 0,
    };
  }, V);
  const away = async () => { await p.mouse.move(5, 690); await p.waitForTimeout(350); };
  const bar = async () => { const b = await (await p.$(V + '.vid-bar')).boundingBox(); return (k) => [b.x + b.width * k, b.y + b.height / 2]; };
  const toggle = async () => { await p.hover(V + '.vid'); await p.click(V + '.vid-toggle'); };

  await away();
  let s = await st();
  ok('untouched: line and length', s.line > 2 && s.ctl === '0' && s.badge !== 'none' && s.rs === 0 && !s.player, s);

  let at = await bar();
  await p.mouse.move(...at(0.5));
  await p.waitForTimeout(300);
  s = await st();
  ok('hover: controls and time under the pointer', s.ctl === '1' && s.tipOn === '1' && /^0:01\.\d$/.test(s.tip), s);
  await shot(p, '90-hover');

  await p.mouse.down();
  await p.mouse.move(...at(0.6));
  await p.mouse.move(...at(0.75), { steps: 6 });
  await p.waitForTimeout(600);
  s = await st();
  ok('scrub before ever playing', s.paused && Math.abs(s.t / 3 - 0.75) < 0.05, s);
  await shot(p, '91-scrub');
  await p.mouse.up();
  ok('item not moved, not selected', await p.evaluate((i) => !document.querySelector('.item.selected') && moodboard.items.get(i.id).x === i.x, v));

  await away();
  s = await st();
  ok('paused, pointer away: line without controls', s.line > 2 && s.ctl === '0' && s.fill !== '0%' && s.now === '0:02', s.now);
  await shot(p, '92-paused');

  await toggle();
  await p.waitForTimeout(400);
  await away();
  s = await st();
  ok('playing, pointer away: line only', s.line > 2 && !s.paused && s.ctl === '0', s);

  await p.mouse.move(...at(0.2));
  await p.mouse.down();
  await p.waitForTimeout(250);
  const mid = await st();
  await p.mouse.up();
  await p.waitForTimeout(300);
  s = await st();
  ok('scrub while playing goes on after', mid.paused && !s.paused && s.t > mid.t, [mid.t, s.t]);

  await toggle();
  await p.mouse.move(...at(0.1));
  await p.mouse.down();
  await p.mouse.up();
  await p.waitForTimeout(250);
  await p.focus(V + '.vid-bar');
  await p.keyboard.press('ArrowRight');
  await p.waitForTimeout(250);
  const k = await st();
  await p.keyboard.press('Shift+ArrowLeft');
  await p.waitForTimeout(250);
  s = await st();
  ok('keys', Math.abs(k.t - 1.3) < 0.15 && Math.abs(k.t - s.t - 0.1) < 0.03, [k.t, s.t]);

  for (const z of [0.3, 2]) {
    await p.evaluate(({ z, s }) => {
      const r = document.querySelector(s + '.vid').getBoundingClientRect();
      moodboard.zoomAt(r.x + r.width / 2, r.y + r.height / 2, z);
    }, { z, s: V });
    await p.waitForTimeout(700);
    at = await bar();
    const b = await (await p.$(V + '.vid-bar')).boundingBox(), scale = await p.evaluate(() => moodboard.view.s);
    ok('zoom ' + z, Math.abs(b.width - 400 * z) < 2 && b.height > 9 && scale === z && b.height < 40, [scale, b.width, b.height]);
    await shot(p, `93-zoom${z}`);
  }

  const q = await open({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
  const b = await (await q.$(V + '.vid-play')).boundingBox();
  await q.touchscreen.tap(b.x + b.width / 2, b.y + b.height / 2);
  await q.waitForTimeout(400);
  await q.evaluate((s) => document.querySelector(s + 'video').pause(), V);
  await q.waitForTimeout(300);
  ok('phone: there when paused', await q.evaluate((s) => getComputedStyle(document.querySelector(s + '.vid-ctl')).opacity, V) === '1');
  await shot(q, '94-phone');
  ok('no errors', !errors.length, errors);
});
