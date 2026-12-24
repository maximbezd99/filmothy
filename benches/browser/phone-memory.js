// Pinching on a phone must not use much memory: iPhones close a page that does.
const { newPage, ok, openBoard, PHONE, run, setView, touchWith, waitTillStill } = require('../../tests/ui/browser');

// Counts the page's textures and the pictures its workers sent that wait to become one, in MB (window.memory).
function watchMemory() {
  const memory = window.memory = { textures: 0, mostTextures: 0, texturesMade: 0, madeMB: 0, waiting: 0, mostWaiting: 0 };
  const createTexture = GPUDevice.prototype.createTexture;
  GPUDevice.prototype.createTexture = function (options) {
    const texture = createTexture.call(this, options), size = options.size[0] * options.size[1] * 4 / 1e6;
    memory.textures += size;
    memory.texturesMade++;
    memory.madeMB += size;
    memory.mostTextures = Math.max(memory.mostTextures, memory.textures);
    const destroy = texture.destroy.bind(texture);
    texture.destroy = () => {
      memory.textures -= size;
      destroy();
    };
    return texture;
  };
  window.Worker = class extends Worker {
    constructor(...args) {
      super(...args);
      this.addEventListener('message', ({ data }) => {
        if (!data.bmp) return;
        const size = data.w * data.h * 4 / 1e6, close = data.bmp.close.bind(data.bmp);
        memory.waiting += size;
        memory.mostWaiting = Math.max(memory.mostWaiting, memory.waiting);
        data.bmp.close = () => {
          memory.waiting -= size;
          close();
        };
      });
    }
  };
}

run(async () => {
  const page = await newPage({ ...PHONE, viewport: { width: 390, height: 800 }, deviceScaleFactor: 3 }, 30000);
  page.on('pageerror', (e) => ok('no errors', false, e.message));
  await page.addInitScript(watchMemory);
  await openBoard(page);
  await page.waitForTimeout(700);
  await setView(page, { s: 1, x: -600, y: -2500 });
  await page.waitForTimeout(2500);
  await waitTillStill(page);

  const touch = touchWith(await page.context().newCDPSession(page));
  const stateNow = () => page.evaluate(() => ({ ...memory, zoom: filmothy.view.s }));
  const pinch = async (from, step) => {
    const fingers = (i) => [[195 - from - i * step, 400], [195 + from + i * step, 400]];
    await touch('touchStart', fingers(0));
    for (let i = 1; i <= 30; i++) {
      await touch('touchMove', fingers(i));
      await page.waitForTimeout(20);
    }
    await touch('touchEnd', []);
    await page.waitForTimeout(1200);
  };
  for (const out of [true, false, true, false, true]) {
    const before = await stateNow();
    if (out) await pinch(170, -4.3);
    else await pinch(40, 4.3);
    const after = await stateNow();
    const made = after.texturesMade - before.texturesMade, mb = Math.round(after.madeMB - before.madeMB);
    if (out) ok('pinched out: few new pictures', after.zoom < before.zoom && made < 200 && mb < 50, { made, mb, zoom: after.zoom });
  }
  const end = await stateNow();
  ok('never much graphics memory', end.mostTextures < 70, Math.round(end.mostTextures) + ' MB');
  ok('few pictures waiting', end.mostWaiting < 30, Math.round(end.mostWaiting) + ' MB');
});
