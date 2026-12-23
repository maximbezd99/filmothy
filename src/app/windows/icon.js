// Makes the Windows app's icon from src/web/icon.svg, in every size Windows shows: node src/app/windows/icon.js
const fs = require('fs'), path = require('path');
const { chromium } = require('../../../tests/ui/browser.js');

const svg = fs.readFileSync(path.join(__dirname, '../../web/icon.svg')).toString('base64');
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];

/// An .ico: a header, an entry for each picture, then the pictures, as PNG.
function ico(pictures) {
  const head = Buffer.alloc(6 + 16 * pictures.length);
  head.writeUInt16LE(1, 2); head.writeUInt16LE(pictures.length, 4);
  let at = head.length;
  pictures.forEach(({ size, png }, i) => {
    const entry = 6 + 16 * i;
    head[entry] = head[entry + 1] = size % 256;   // 256 is written as 0
    head.writeUInt16LE(1, entry + 4); head.writeUInt16LE(32, entry + 6);
    head.writeUInt32LE(png.length, entry + 8); head.writeUInt32LE(at, entry + 12);
    at += png.length;
  });
  return Buffer.concat([head, ...pictures.map((p) => p.png)]);
}

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 256, height: 256 } });
  await page.setContent(`<style>body { margin: 0 } img { display: block; width: 100vw }</style><img src="data:image/svg+xml;base64,${svg}">`);
  await page.locator('img').evaluate((img) => img.decode());
  const pictures = [];
  for (const size of SIZES) {
    await page.setViewportSize({ width: size, height: size });
    pictures.push({ size, png: await page.screenshot({ omitBackground: true }) });
  }
  fs.writeFileSync(path.join(__dirname, 'icon.ico'), ico(pictures));
  await browser.close();
})();
