// The browser all tests use: headless, with WebGPU done by the processor, so that they
// also run where there's no graphics card.
const { chromium } = require('playwright-core'); const fs = require('fs'), os = require('os'), path = require('path');

const ARGS = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-webgpu-adapter=swiftshader', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'];

// $CHROME, or else the headless one this Playwright was made for, which it downloads to its own
// folder (see setup.js).
const PW = path.join(__dirname, 'node_modules/playwright-core');
function find() {
  if (process.env.CHROME) return process.env.CHROME;
  const { revision } = JSON.parse(fs.readFileSync(path.join(PW, 'browsers.json'))).browsers.find((b) => b.name === 'chromium-headless-shell');
  const at = path.join(process.env.PLAYWRIGHT_BROWSERS_PATH || path.join(os.homedir(), { darwin: 'Library/Caches', win32: 'AppData/Local' }[process.platform] || '.cache', 'ms-playwright'), 'chromium_headless_shell-' + revision);
  for (const sub of fs.existsSync(at) ? fs.readdirSync(at) : []) for (const name of ['chrome-headless-shell', 'headless_shell', 'chrome-headless-shell.exe', 'headless_shell.exe']) {
    const f = path.join(at, sub, name);
    if (fs.existsSync(f)) return f;
  }
}
exports.installed = () => !!find();

// With ELEMENTS=1: the board only has elements for items in use. Most tests look at items
// through their elements, so give all items near the screen one.
const elements = () => document.addEventListener('DOMContentLoaded', () => {
  const was = keptDrawn;
  window.keptDrawn = () => [...new Set([...was(), ...[...items.keys()].filter((i) => inside(boxes.get(i), drawnArea))])];
  const lay = layZone;
  window.layZone = (n) => { const k = zonePointed; zonePointed = n.dataset.zone; lay(n); zonePointed = k; };
  const wait = setInterval(() => {
    if (!scene) return;
    clearInterval(wait);
    const changed = scene.changed;
    scene.changed = () => { changed(); queueDraw(); };
  }, 5);
});

// Taking a picture sometimes hangs with this kind of WebGPU, though the page goes on.
// Pictures are for people to look at: go on without.
function patient(page) {
  const shot = page.screenshot.bind(page);
  page.screenshot = (o) => shot({ ...o, timeout: 4000 }).catch(() => { console.log('note no picture', path.basename(o?.path || '')); return Buffer.alloc(0); });
  return page;
}

exports.chromium = { async launch() {
  const b = await chromium.launch({ executablePath: find(), args: ARGS });
  const context = b.newContext.bind(b);
  b.newContext = async (o) => {
    const c = await context(o), page = c.newPage.bind(c);
    if (process.env.ELEMENTS) await c.addInitScript(elements);
    c.newPage = async () => patient(await page());
    return c;
  };
  return b;
} };
