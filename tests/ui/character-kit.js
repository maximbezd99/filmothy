// What the tests of characters share.
const { newPage, openBoard } = require('./browser');

const model = (id, name, aspect_ratios, cost) => ({
  id, name, aspect_ratios, created: 1, description: '', max_references: 0, min_references: 0,
  price: { per_image: cost, unit: 'image', unit_cost: cost },
});
const MODELS = [
  model('google/gemini-3.1-flash-image', 'Google: Nano', ['1:1', '16:9'], 0.04),
  model('x/wide', 'X: Wide', ['16:9'], 0.11),
  model('x/square', 'X: Square', ['1:1'], 0.01),
];

async function open(options) {
  const page = await newPage({ viewport: { width: 1280, height: 860 }, ...options });
  await page.route('**/api/images/models', (route) => route.fulfill({ json: MODELS }));
  await openBoard(page);
  return page;
}

const itemsOf = (page, kind) => page.evaluate((kind) => [...moodboard.items.values()].filter((it) => it.kind === kind), kind);
const characterOn = async (page) => (await itemsOf(page, 'character'))[0];

// The character, once `fits(it)`; null if that takes over 2 s.
async function until(page, fits) {
  for (let n = 0; n < 40; n++) {
    const it = await characterOn(page);
    if (it && fits(it.character)) return it;
    await page.waitForTimeout(50);
  }
  return null;
}

const waitForWindow = (page) => page.waitForSelector('.chr-modal .chr-style, .chr-modal .chr-tile');

const waitForImages = async (page, n) => {
  await page.waitForFunction((n) => [...moodboard.items.values()].filter((it) => it.kind === 'image').length >= n, n);
  return itemsOf(page, 'image');
};

module.exports = { characterOn, itemsOf, open, until, waitForImages, waitForWindow };
