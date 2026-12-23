// Only what's near the screen is drawn, and everything still works for what isn't.
const { api, countMissing, drag, errors, itemSelector, newPage, ok, openBoard, run, setView, upload } = require('./browser');

const COUNT = 400, START = { x: 100, y: 600, s: 1 };

async function addTexts() {
  const add = async (i) => {
    const text = `note ${i}\n` + 'some words here '.repeat(i % 9);
    return (await api('POST', '/api/texts', { text, x: (i % 10) * 500, y: Math.floor(i / 10) * 400, w: 320 })).id;
  };
  const ids = [];
  for (let i = 0; i < COUNT; i += 20) ids.push(...await Promise.all([...Array(20).keys()].map((k) => add(i + k))));
  return ids;
}

const waitForItem = (page, id, wanted) => page.waitForFunction(([id, wanted]) => {
  const item = moodboard.items.get(id);
  return item && Object.entries(wanted).every(([key, value]) => item[key] === value);
}, [id, wanted]);
const itemX = (page, id) => page.evaluate((id) => moodboard.items.get(id).x, id);
const countDrawn = (page) => page.evaluate(() => moodboard.nodes.size);

async function checkWhatIsDrawn(page) {
  const inDocument = await page.evaluate(() => document.querySelectorAll('.item').length);
  const wrongHeights = await page.evaluate(() => [...moodboard.nodes].filter(([id, node]) => {
    const box = moodboard.boxes.get(id);
    return Math.abs(node.offsetHeight - (box.y1 - box.y0)) > 1.5;
  }).length);
  const atRest = { drawn: await countDrawn(page), inDocument, missing: await countMissing(page), wrongHeights };
  ok('few drawn, none missing, heights right',
    atRest.drawn < 60 && atRest.drawn === inDocument && !atRest.missing && !wrongHeights, atRest);

  let missing = 0, most = 0;
  for (let i = 0; i < 40; i++) {
    await page.evaluate((i) => {
      moodboard.view.y -= 330;
      moodboard.view.x -= i % 2 ? 300 : -200;
      if (i % 8 === 7) moodboard.zoomAt(500, 350, [0.25, 1, 0.03, 1][(i >> 3) % 4]);
      else moodboard.applyView();
      return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    }, i);
    missing += await countMissing(page);
    most = Math.max(most, await countDrawn(page));
  }
  ok('never a gap while moving and zooming', !missing, { most });
}

async function checkChangesFarAway(page, updates, ids) {
  await setView(page, { x: 0, y: -7000, s: 1 });
  await page.waitForTimeout(300);
  ok('first one not drawn', await page.evaluate((id) => !moodboard.nodes.has(id), ids[0]));

  updates.length = 0;
  await api('PATCH', '/api/items/' + ids[0], { text: 'changed far away' });
  await waitForItem(page, ids[0], { text: 'changed far away' });
  await page.waitForTimeout(100);
  const update = JSON.parse(updates.at(-1));
  ok('only the change is sent', update.items.length === 1 && update.removed.length === 0, updates.at(-1).length + ' bytes');
  updates.length = 0;
  await api('DELETE', '/api/items/' + ids[5]);
  await page.waitForFunction((id) => !moodboard.items.has(id), ids[5]);
  for (let i = 0; i < 40 && !updates.length; i++) await page.waitForTimeout(50);
  ok('removal too', JSON.parse(updates.at(-1)).removed.join() === ids[5]);
  const near = await api('POST', '/api/texts', { text: 'new here', x: 100, y: 7100, w: 320 });
  await page.waitForSelector(itemSelector(near.id));
  ok('new one on screen shows at once', true);
  return near.id;
}

async function checkEditingWhileItChanges(page, updates, near, far) {
  const nearItem = itemSelector(near);
  await page.dblclick(nearItem + ' .text');
  await page.keyboard.type('mine');
  await api('PATCH', '/api/items/' + near, { x: 160 });
  await api('PATCH', '/api/items/' + far, { text: 'other' });
  await waitForItem(page, far, { text: 'other' });
  updates.length = 0;
  await page.waitForTimeout(900);
  const polls = updates.length;
  ok('typing not disturbed', await page.textContent(nearItem + ' .text') === 'mine' && await itemX(page, near) === 100, { polls });
  ok('no hammering while busy', polls < 3);
  await page.keyboard.press('Escape');
  await waitForItem(page, near, { x: 160, text: 'mine' });
  ok('then both changes are there', true);
}

async function checkSelection(page, near, last) {
  const nearItem = itemSelector(near);
  await page.click(nearItem);
  ok('toolbar made when selected',
    await page.$eval(nearItem, (node) => !!node.querySelector('.tools') && document.querySelectorAll('.tools').length < 4));
  const box = await (await page.$(nearItem)).boundingBox();
  await drag(page, [box.x + 20, box.y + 8], [box.x + 120, box.y + 60], 4);
  await page.waitForTimeout(300);
  const draggedTo = await itemX(page, near);
  ok('drag', draggedTo === 260, draggedTo);
  await setView(page, START);
  await page.waitForTimeout(250);
  ok('selected stays drawn', await page.evaluate((id) => moodboard.nodes.has(id) && moodboard.selectedId === id, near));
  await page.click('.undo-btn >> nth=0');
  await waitForItem(page, near, { x: 160 });
  ok('undo out of view', true);

  await page.evaluate((id) => moodboard.focusItem(id), last);
  await page.waitForTimeout(600);
  ok('go to a far item', await page.evaluate((id) => {
    const box = moodboard.nodes.get(id).getBoundingClientRect();
    return box.x > 0 && box.right < 1000 && box.y > 0 && box.bottom < 700 && moodboard.selectedId === id;
  }, last));
  await page.evaluate(() => moodboard.fit());
  await page.waitForTimeout(700);
  ok('fit', await page.evaluate(() => moodboard.view.s <= 0.26));
  await page.evaluate(() => moodboard.select(null));
  await setView(page, START);
  await page.waitForTimeout(400);
}

async function checkVideo(page, clip) {
  const video = itemSelector(clip.id) + ' ', videoTime = () => page.$eval(video + 'video', (player) => player.currentTime);
  await page.waitForSelector(video + '.vid');
  await page.hover(video + '.vid');
  await page.click(video + '.vid-play');
  await page.waitForTimeout(900);
  await page.click(video + '.vid-toggle');
  const stoppedAt = await videoTime();
  await page.mouse.move(900, 650);
  await setView(page, { y: -9000 });
  await page.waitForTimeout(200);
  const gone = !await page.$(video + 'video');
  await setView(page, { y: 600 });
  await page.waitForSelector(video + 'video');
  ok('video is where it was after scrolling away', gone && stoppedAt > 0.3 && Math.abs(await videoTime() - stoppedAt) < 0.01, stoppedAt);
}

async function checkOrderAtEqualHeight(page) {
  const under = await api('POST', '/api/texts', { text: 'under', x: 8000, y: 0, w: 300 });
  const over = await api('POST', '/api/texts', { text: 'over', x: 8000, y: 0, w: 300 });
  for (const { id } of [under, over]) await api('PATCH', '/api/items/' + id, { z: 7 });
  await waitForItem(page, over.id, { z: 7 });
  await setView(page, { x: -7800, y: 200 });
  await page.waitForTimeout(300);
  ok('order kept', await page.evaluate(([under, over]) => {
    const { nodes } = moodboard;
    return !!(nodes.get(under).compareDocumentPosition(nodes.get(over)) & Node.DOCUMENT_POSITION_FOLLOWING);
  }, [under.id, over.id]));
}

run(async () => {
  await api('POST', '/api/create', { name: 'v' });
  const ids = await addTexts();
  const clip = await upload('clip.mp4', { x: 0, y: -500 });

  const page = await newPage({ viewport: { width: 1000, height: 700 } });
  const updates = [];
  page.on('response', async (response) => {
    if (/api\/board\?since/.test(response.url())) updates.push(await response.text().catch(() => ''));
  });
  await openBoard(page);
  await page.waitForFunction((count) => moodboard.items.size === count, COUNT + 1);
  await setView(page, START);
  await page.waitForTimeout(500);

  await checkWhatIsDrawn(page);
  const near = await checkChangesFarAway(page, updates, ids);
  await checkEditingWhileItChanges(page, updates, near, ids[1]);
  await checkSelection(page, near, ids[399]);
  await checkVideo(page, clip);
  await checkOrderAtEqualHeight(page);
  const everything = await api('GET', '/api/board?since=1');
  ok('too old: everything', everything.items.length === 403 && everything.removed === undefined, everything.items.length);
  ok('no errors', !errors.length, errors);
});
