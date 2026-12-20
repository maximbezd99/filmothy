// The browser all tests use: headless, with WebGPU done by the processor, so that they
// also run where there's no graphics card.
const { chromium } = require('playwright-core'); const fs = require('fs'), os = require('os'), path = require('path');

const ARGS = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-webgpu-adapter=swiftshader', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'];

// $CHROME, or else the newest one Playwright has downloaded.
function find() {
  if (process.env.CHROME) return process.env.CHROME;
  const at = process.env.PLAYWRIGHT_BROWSERS_PATH || path.join(os.homedir(), process.platform === 'darwin' ? 'Library/Caches/ms-playwright' : '.cache/ms-playwright');
  const all = fs.existsSync(at) ? fs.readdirSync(at).filter((d) => /^chromium_headless_shell-\d+$/.test(d)) : [];
  for (const d of all.sort((a, b) => b.split('-')[1] - a.split('-')[1])) for (const sub of fs.readdirSync(path.join(at, d))) for (const name of ['chrome-headless-shell', 'headless_shell']) {
    const f = path.join(at, d, sub, name);
    if (fs.existsSync(f)) return f;
  }
  return undefined;   // (Playwright's own choice, or its advice on what to install)
}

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
