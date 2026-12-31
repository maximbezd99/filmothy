// How evenly a large board moves under a finger, on a phone four times slower than this computer.
const { PHONE, newPage, ok, openBoard, run, setView, touchWith } = require('../../tests/ui/browser');

const MOST = 100;   // ms, for the median frame: drawn by the processor here, not by a graphics card

async function measureFrames(page, act) {
  await page.evaluate(() => {
    window.frameTimes = [];
    window.measuring = true;
    let last = performance.now();
    const note = (now) => {
      frameTimes.push(now - last);
      last = now;
      if (measuring) requestAnimationFrame(note);
    };
    requestAnimationFrame(note);
  });
  await act();
  return page.evaluate(() => {
    measuring = false;
    const times = frameTimes.slice(2).sort((a, b) => a - b);
    return {
      median: Math.round(times[times.length >> 1]), p95: Math.round(times[Math.floor(times.length * .95)]), worst: Math.round(times.at(-1)),
    };
  });
}

run(async () => {
  const page = await newPage({ ...PHONE, deviceScaleFactor: 3 });
  await openBoard(page);
  await page.waitForTimeout(1900);
  await setView(page, { s: .5, x: 20, y: 90 });
  await page.waitForTimeout(900);
  const session = await page.context().newCDPSession(page), touch = touchWith(session);
  await session.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  const panning = await measureFrames(page, async () => {
    for (let k = 0; k < 4; k++) {
      await touch('touchStart', [[200, 650]]);
      for (let i = 1; i <= 20; i++) await touch('touchMove', [[200, 650 - i * 25]]);
      await touch('touchEnd', []);
    }
  });
  ok('panning, ms a frame', panning.median <= MOST, panning);
  const pinching = await measureFrames(page, async () => {
    for (const [from, step] of [[120, -3.2], [40, 3.2]]) {
      const fingers = (i) => [[195 - from - i * step, 400], [195 + from + i * step, 400]];
      await touch('touchStart', fingers(0));
      for (let i = 1; i <= 25; i++) await touch('touchMove', fingers(i));
      await touch('touchEnd', []);
    }
  });
  ok('pinching, ms a frame', pinching.median <= MOST, pinching);
});
