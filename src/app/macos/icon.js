// Makes the Mac app's icon from src/web/icon.svg, with the margins and shadow macOS wants: node src/app/macos/icon.js
const fs = require('fs'), path = require('path');
const { chromium } = require('../../../tests/ui/browser.js');

const svg = fs.readFileSync(path.join(__dirname, '../../web/icon.svg')).toString('base64');

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1024, height: 1024 } });
  await page.setContent(`<style>body { margin: 100px } img { display: block; width: 824px; filter: drop-shadow(0 12px 14px rgb(0 0 0 / .3)) }</style>
    <img src="data:image/svg+xml;base64,${svg}">`);
  await page.locator('img').evaluate((img) => img.decode());
  await page.screenshot({ path: path.join(__dirname, 'icon.png'), omitBackground: true });
  await browser.close();
})();
