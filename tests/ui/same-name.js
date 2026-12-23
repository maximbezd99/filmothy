// A picture put in place of a deleted one, with the same file name: the new one is shown.
const { api, newPage, ok, openBoard, run, upload, wait } = require('./browser');
const { png } = require('./seed');

const RED = [220, 30, 30], BLUE = [30, 60, 220];
// Large ones are shown from a smaller copy, small ones as they are.
const SIZES = [[1344, 756], [400, 300]];

// The colour in the middle of an item, once the graphics card has drawn it.
async function colorOf(page, id) {
  await page.waitForFunction((id) => moodboard.items.has(id), id);
  await page.waitForTimeout(2000);
  const at = await page.evaluate((id) => {
    const { x, y, w } = moodboard.items.get(id), { view } = moodboard;
    return { x: view.x + (x + w / 2) * view.s, y: view.y + (y + 40) * view.s };
  }, id);
  const picture = await page.screenshot({ clip: { ...at, width: 1, height: 1 } });
  return page.evaluate(async (base64) => {
    const image = new Image();
    image.src = 'data:image/png;base64,' + base64;
    await image.decode();
    const canvas = document.createElement('canvas').getContext('2d');
    canvas.drawImage(image, 0, 0);
    const [red, , blue] = canvas.getImageData(0, 0, 1, 1).data;
    return red > 150 && blue < 100 ? 'red' : blue > 150 && red < 100 ? 'blue' : 'neither';
  }, picture.toString('base64'));
}

run(async () => {
  await api('POST', '/api/create', { name: 'same' });
  const page = await newPage({ viewport: { width: 1000, height: 700 } });
  await openBoard(page);
  for (const [w, h] of SIZES) {
    const add = (rgb) => upload('pic.png', { x: 0, y: 0 }, png(w, h, (x, y, c) => rgb[c]));
    const remove = async ({ id }) => { await api('DELETE', '/api/items/' + id); await wait(1200); };
    const one = await add(RED), first = await colorOf(page, one.id);
    await remove(one);
    const two = await add(BLUE), second = await colorOf(page, two.id);
    await remove(two);
    ok(`${w} px: the new picture, not the deleted one`, two.file === one.file && first === 'red' && second === 'blue',
      `${one.file} ${first}, ${two.file} ${second}`);
  }
});
