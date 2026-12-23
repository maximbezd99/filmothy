// What's being generated acts like any item: it's selected, moved, resized, undone, there after a
// reload and in other windows; and what's made takes its place, even in mid-drag.
const { api, errors, newPage, ok, openBoard, run, shot } = require('./browser');

const DESKTOP = { viewport: { width: 1200, height: 800 } };
const IMAGES = '**/api/images/generate';

async function make(page, prompt) {
  await page.evaluate(() => moodboard.openGen({ mode: 'image', refs: [] }));
  await page.fill('#gen-prompt', prompt);
  await page.waitForFunction(() => moodboard.gen.model);
  await page.keyboard.press('Enter');
}

const itemsOf = (page, kind) => page.evaluate((kind) => (
  [...moodboard.items.values()].filter((it) => it.kind === kind)
    .map(({ id, x, y, w }) => ({ id, x, y, w, selected: moodboard.selectedId === id }))
), kind);

const count = (page, kind, n) => page.waitForFunction(([kind, n]) => (
  [...moodboard.items.values()].filter((it) => it.kind === kind).length === n
), [kind, n]);

const waitTillServerHas = (page) => page.waitForFunction(() => {
  const all = [...moodboard.items.values()].filter((it) => it.kind === 'making');
  return all.length && all.every((it) => !it.id.startsWith('job:here-'));
});

// Press on an item and drag it, without letting go.
async function grab(page, id, dx, dy) {
  const [x, y] = await pointOn(page, id);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx / 2, y + dy / 2, { steps: 4 });
  await page.mouse.move(x + dx, y + dy, { steps: 4 });
}

const pointOn = (page, id) => page.evaluate((id) => {
  const { x, y, w } = moodboard.items.get(id), { view, vpRect } = moodboard;
  return [vpRect.left + view.x + (x + w / 2) * view.s, vpRect.top + view.y + y * view.s + 60];
}, id);

async function checkMoving(page, other) {
  await make(page, 'SLOW6000 a pier at dawn');
  await waitTillServerHas(page);
  const [first] = await itemsOf(page, 'making');
  ok('it’s selected', first.selected);
  await grab(page, first.id, 180, -90);
  await page.mouse.up();
  const [moved] = await itemsOf(page, 'making');
  ok('it’s dragged', moved.x === first.x + 180 && moved.y === first.y - 90, [first, moved]);
  await other.waitForFunction((x) => [...moodboard.items.values()].some((it) => it.kind === 'making' && it.x === x), moved.x);
  ok('other windows see it move', true);
  await checkResizing(page, moved);
  await count(page, 'image', 1);
  const [image] = await itemsOf(page, 'image'), same = ['x', 'y', 'w'].every((k) => image[k] === moved[k]);
  ok('the image takes its place, selected', same && image.selected && !(await itemsOf(page, 'making')).length, [moved, image]);
  return image.id;
}

async function checkResizing(page, before) {
  const handle = await page.locator('.item.making .handle').boundingBox();
  await page.mouse.move(handle.x + 6, handle.y + 6);
  await page.mouse.down();
  await page.mouse.move(handle.x + 66, handle.y + 40, { steps: 5 });
  await page.mouse.up();
  const [resized] = await itemsOf(page, 'making'), shape = await page.$eval('.generating', (box) => box.offsetWidth / box.offsetHeight);
  ok('it’s resized, in its shape', resized.w > before.w + 40 && Math.abs(shape - 1) < 0.02, [resized.w, shape]);
  await shot(page, 'selected');
  await page.keyboard.press('Delete');
  await page.waitForFunction(() => /can’t be cancelled/.test(document.querySelector('#toast').textContent));
  ok('it can’t be deleted, and says so', (await itemsOf(page, 'making')).length === 1);
  await page.keyboard.press('Enter');
  await page.dblclick('.generating');
  ok('nothing to edit on it', !(await page.evaluate(() => moodboard.editing)));
  await page.keyboard.press('Control+z');
  await page.waitForFunction((w) => [...moodboard.items.values()].some((it) => it.kind === 'making' && it.w === w), before.w);
  ok('resizing is undone', true);
}

async function checkArrivingInHand(page, firstId) {
  await make(page, 'SLOW2500 a heron');
  await waitTillServerHas(page);
  const [making] = await itemsOf(page, 'making'), arrived = async () => (await itemsOf(page, 'image')).find((it) => it.id !== firstId);
  await grab(page, making.id, -200, 60);
  await count(page, 'image', 2);
  const [x, y] = await pointOn(page, (await arrived()).id);
  await page.mouse.move(x - 40, y + 20, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const image = await arrived(), saved = await api('GET', '/api/items/' + image.id);
  const followed = Math.abs(image.x - (making.x - 240)) < 3 && Math.abs(image.y - (making.y + 80)) < 3;
  ok('it arrives in mid-drag, and the drag goes on', followed && saved.x === image.x && saved.y === image.y, [making, image, saved.x, saved.y]);
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(400);
  ok('and that’s undone too', (await arrived())?.x !== image.x);
}

async function checkMovedAtOnce(page, other) {
  await page.route(IMAGES, async (route) => { await new Promise((go) => setTimeout(go, 1500)); await route.continue(); });
  await make(page, 'SLOW800 a lamp');
  await count(page, 'making', 1);
  const before = (await itemsOf(page, 'image')).length, [making] = await itemsOf(page, 'making');
  await grab(page, making.id, 100, 100);
  await page.mouse.up();
  await count(page, 'image', before + 1);
  await page.waitForTimeout(500);
  const seen = await itemsOf(other, 'image');
  ok('moved before the server knew of it: it lands there', seen.some((it) => it.x === making.x + 100 && it.y === making.y + 100), [making, seen]);
  await page.unroute(IMAGES);
}

async function checkFailing(page, other) {
  await make(page, 'SLOW3000 a REFUSE thing');
  await waitTillServerHas(page);
  await openBoard(page);
  await count(page, 'making', 1);
  ok('it’s there after a reload', true);
  await page.waitForSelector('.generating.failed');
  const [failed] = await itemsOf(page, 'making');
  await grab(page, failed.id, 60, 40);
  await page.mouse.up();
  await page.waitForTimeout(400);
  const [moved] = await itemsOf(page, 'making');
  ok('a failed one is moved too', moved.x === failed.x + 60, [failed.x, moved.x]);
  await shot(page, 'failed');
  await page.click('.generating.failed button:has-text("Edit prompt")');
  await page.waitForSelector('#gen:not([hidden])');
  const prompt = await page.inputValue('#gen-prompt');
  ok('edit prompt: it’s back in the panel', prompt === 'SLOW3000 a REFUSE thing' && !(await itemsOf(page, 'making')).length, prompt);
  await page.click('#gen-close');
  await make(page, 'REFUSE it');
  await page.waitForSelector('.generating.failed');
  await waitTillServerHas(page);
  await page.click('.generating.failed .g-prompt');
  await page.keyboard.press('Delete');
  await Promise.all([page, other].map((p) => count(p, 'making', 0)));
  ok('a failed one is deleted', true);
}

run(async () => {
  await api('POST', '/api/create', { name: 'making' });
  const page = await newPage(DESKTOP), other = await newPage(DESKTOP);
  await Promise.all([openBoard(page), openBoard(other)]);
  const first = await checkMoving(page, other);
  await checkArrivingInHand(page, first);
  await checkMovedAtOnce(page, other);
  await checkFailing(page, other);
  ok('no errors', !errors.length, errors.join());
});
