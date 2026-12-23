// Everything drawn with WebGPU, on a large board (see seed.js): node webgpu.js <mouse|look|touch|zones|http>
const {
  api, centerOf, drag, errors, newPage, ok, openBoard, run, setView, shot, touchWith, waitTillStill,
} = require('./browser');

const DESKTOP = { viewport: { width: 1200, height: 750 }, deviceScaleFactor: 2 };
const phoneOf = (width, height) => ({ viewport: { width, height }, deviceScaleFactor: 3, hasTouch: true, isMobile: true });

async function open(options) {
  const page = await newPage(options);
  await openBoard(page);
  await page.waitForFunction(() => moodboard.scene.stats().cards > 5);
  return page;
}

const showFirstPage = (page) => page.evaluate(() => moodboard.showPage(moodboard.board.pages[0].id));
const pointAway = (page) => page.mouse.move(20, 400);
const countElements = (page) => page.evaluate(() => moodboard.nodes.size);
const isDrawnAsCard = (page, id) => page.evaluate((id) => moodboard.scene.drawn.has(id), id);
const savedItem = async (id) => (await api('GET', '/api/board')).items.find((item) => item.id === id);

// Where an item is on the screen: the middle of its width, `down` board px from its top.
const placeOf = (page, id, down = 20) => page.evaluate(([id, down]) => {
  const { boxes, view, vpRect } = moodboard, box = boxes.get(id);
  return [(box.x0 + box.x1) / 2 * view.s + view.x + vpRect.left, (box.y0 + down) * view.s + view.y + vpRect.top];
}, [id, down]);

// Puts an item's top at (x, 330) on the screen.
const bringTo = (page, id, s, x = 600) => page.evaluate(([id, s, x]) => {
  const box = moodboard.boxes.get(id);
  Object.assign(moodboard.view, { s, x: x - (box.x0 + box.x1) / 2 * s, y: 330 - box.y0 * s });
  moodboard.applyView();
}, [id, s, x]);

// How much two pictures differ, of 255, per pixel and color.
const difference = (page, one, two) => page.evaluate(async (pictures) => {
  const [a, b] = await Promise.all(pictures.map(async (base64) => {
    const picture = await createImageBitmap(await (await fetch('data:image/png;base64,' + base64)).blob());
    const context = new OffscreenCanvas(picture.width, picture.height).getContext('2d');
    context.drawImage(picture, 0, 0);
    return context.getImageData(0, 0, picture.width, picture.height).data;
  }));
  let sum = 0;
  for (let i = 0; i < a.length; i++) sum += Math.abs(a[i] - b[i]);
  return +(sum / (a.length * .75)).toFixed(2);
}, [one.toString('base64'), two.toString('base64')]);

async function checkEditing(page, id) {
  ok('nothing at rest has an element', await countElements(page) === 0,
    await page.evaluate(() => [moodboard.scene.stats(), moodboard.drawnArea]));
  ok('drawn as a card', await isDrawnAsCard(page, id));
  let place = await placeOf(page, id);
  await page.mouse.move(...place);
  ok('pointed at: an element over its card', await page.evaluate((id) => {
    const { nodes, scene } = moodboard;
    return nodes.has(id) && nodes.size === 1 && nodes.get(id).classList.contains('card') && scene.drawn.has(id);
  }, id));
  await pointAway(page);
  ok('and gone again', await countElements(page) === 0);
  await drag(page, place, [place[0] + 40, place[1] + 24], 4);
  await page.waitForTimeout(300);
  const moved = await savedItem(id);
  ok('dragged and saved', moved.x === 90050 && moved.y === 90030, [moved.x, moved.y]);
  await pointAway(page);
  ok('selected keeps it', await countElements(page) === 1);

  place = await placeOf(page, id);
  await page.waitForTimeout(400);
  await page.mouse.dblclick(...place);
  ok('editing: the element itself', await page.evaluate((id) => {
    const { editing, nodes, scene } = moodboard;
    return !!editing && !nodes.get(id).classList.contains('card') && !scene.drawn.has(id);
  }, id));
  await page.keyboard.type('changed words');
  const swap = await page.evaluate(async (id) => {
    moodboard.editing.blur();
    let missing = 0, double = 0, swappedAfter = -1;
    for (let frame = 0; frame < 40; frame++) {
      await new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
      const node = moodboard.nodes.get(id), asElement = node && !node.classList.contains('card'), asCard = moodboard.scene.drawn.has(id);
      if (!asElement && !asCard) missing++;
      if (asElement && asCard) double++;
      if (asCard && swappedAfter < 0) swappedAfter = frame;
    }
    return { missing, double, swappedAfter };
  }, id);
  ok('after editing: never missing, never double', !swap.missing && !swap.double && swap.swappedAfter >= 0, swap);

  const handle = await (await page.$('.item.selected .handle')).boundingBox();
  await drag(page, [handle.x + handle.width / 2, handle.y + handle.height / 2], [handle.x - 80, handle.y], 5);
  await page.waitForTimeout(400);
  const resized = await savedItem(id);
  ok('resized by its handle', resized.w < 260 && resized.text === 'changed words', [resized.w, resized.text]);
  await page.keyboard.press('Escape');
  await pointAway(page);
  await page.waitForTimeout(400);
  ok('let go: no elements', await countElements(page) === 0);
}

async function checkAgentsChanges(page, id) {
  await page.evaluate((id) => {
    window.shown = false;
    const look = () => {
      const item = moodboard.items.get(id);
      if (item?.text === 'by an agent' && moodboard.scene.fresh(item)) shown = true;
      else setTimeout(look, 4);
    };
    look();
  }, id);
  const changedAt = Date.now();
  await api('PATCH', '/api/items/' + id, { text: 'by an agent' });
  await page.waitForFunction(() => shown);
  const took = Date.now() - changedAt;
  ok('an agent’s change shows', took < 400, took + ' ms');
  ok('without elements', await countElements(page) === 0);

  const { x, y } = await savedItem(id);
  const upper = await api('POST', '/api/texts', { text: 'on top of it', x: x + 10, y: y + 5, w: 200 });
  await page.waitForFunction((id) => moodboard.scene.drawn.has(id), upper.id);
  await page.mouse.move(...await placeOf(page, upper.id));
  ok('the upper one is pointed at', await page.evaluate(() => moodboard.hovered) === upper.id);
  await pointAway(page);
  await api('DELETE', '/api/items/' + upper.id);
  await page.waitForFunction((id) => !moodboard.items.has(id), upper.id);
  await page.waitForTimeout(100);
  ok('removed at once', !(await isDrawnAsCard(page, upper.id)));
}

async function checkRedraws(page) {
  await bringTo(page, await page.evaluate(() => [...moodboard.items.keys()][300]), .33);
  await waitTillStill(page);
  const scrolled = await page.evaluate(async () => {
    let draws = 0, frames = 0, changes = 0;
    const queue = GPUQueue.prototype, submit = queue.submit;
    queue.submit = function (...args) {
      draws++;
      return submit.apply(this, args);
    };
    const observer = new MutationObserver((list) => { changes += list.length; });
    observer.observe(moodboard.world, { childList: true, subtree: true });
    const wheel = { deltaY: 12, clientX: 600, clientY: 400, bubbles: true, cancelable: true };
    for (let i = 0; i < 40; i++) {
      for (let k = 0; k < 4; k++) moodboard.viewport.dispatchEvent(new WheelEvent('wheel', wheel));
      await new Promise(requestAnimationFrame);
      frames++;
    }
    queue.submit = submit;
    return { draws, frames, changes, y: moodboard.view.y };
  });
  ok('four events a frame, one redraw', scrolled.draws <= scrolled.frames * 1.2 && scrolled.changes === 0, scrolled);
}

async function checkVideo(page) {
  const id = await page.evaluate(() =>
    [...moodboard.items.values()].find((item) => item.kind === 'video' && item.poster && item.w > 300).id);
  const hasElement = (selector) => page.evaluate(([id, selector]) => !!moodboard.nodes.get(id)?.querySelector(selector), [id, selector]);
  await bringTo(page, id, .6);
  await page.waitForTimeout(300);
  await page.mouse.move(...await placeOf(page, id, 90));
  await page.waitForTimeout(250);
  const isItself = () => page.evaluate((id) => !moodboard.nodes.get(id).classList.contains('card'), id);
  ok('a video that’s pointed at has its player', await hasElement('video') && await isItself());
  await page.mouse.wheel(0, 10);
  await page.waitForTimeout(400);
  ok('also after scrolling under the pointer', await hasElement('video'));
  await page.mouse.click(...await centerOf(page, `.item[data-id="${id}"] .vid-play`));
  await page.waitForTimeout(500);
  ok('plays', await hasElement('.vid.started'));
  await pointAway(page);
  await page.waitForTimeout(200);
  ok('a started one stays', await page.evaluate((id) => moodboard.nodes.has(id), id));
}

async function mouse() {
  const page = await open(DESKTOP);
  await showFirstPage(page);
  await page.mouse.move(5, 400);
  const { id } = await api('POST', '/api/texts', { text: 'hello there', x: 90000, y: 90000, w: 300 });
  await page.waitForFunction((id) => moodboard.items.has(id), id);
  await bringTo(page, id, .8);
  await waitTillStill(page);

  await checkEditing(page, id);
  await checkAgentsChanges(page, id);
  await checkRedraws(page);
  await checkVideo(page);

  await page.evaluate(() => moodboard.scene.lose());
  await page.waitForTimeout(1500);
  const drawnAgain = await page.waitForFunction(() => !moodboard.scene.stats().lost && moodboard.scene.drawn.size > 0, null, { timeout: 8000 })
    .then(() => true, () => false);
  ok('the graphics card lost: drawn again', drawnAgain);
}

async function look() {
  const page = await open(DESKTOP);
  await showFirstPage(page);
  for (const s of [.25, .6, 1]) {
    await setView(page, { s, x: 100.3, y: s === 1 ? -1500.5 : 60.7 });
    await page.waitForTimeout(400);
    await waitTillStill(page);
    await page.waitForTimeout(200);
    const cards = await shot(page, s + '-cards');
    await page.evaluate(() => {
      window.needs = moodboard.scene.needs;
      moodboard.scene.needs = () => true;
      moodboard.draw(true);
    });
    await page.waitForTimeout(2500);
    const shown = await page.evaluate(() => ({ elements: moodboard.nodes.size, cards: [...moodboard.scene.drawn].length }));
    const elements = await shot(page, s + '-elements');
    ok('all shown as elements, at ' + s, shown.elements > 0 && !shown.cards, shown);
    if (cards.length && elements.length) {
      const differs = await difference(page, cards, elements);
      ok('cards look like the elements, at ' + s, differs < 4, differs);
    } else console.log('note no pictures to compare, at', s);
    const wrong = await page.evaluate(() => [...moodboard.nodes].map(([id, node]) => {
      const item = moodboard.items.get(id);
      return { element: node.offsetHeight, card: moodboard.scene.heightOfCard(item), words: moodboard.words(item).slice(0, 40) };
    }).filter(({ element, card }) => Math.abs(element - card) > 2));
    ok('heights as the page has them', !wrong.length, wrong.slice(0, 3));
    await page.evaluate(() => {
      moodboard.scene.needs = needs;
      moodboard.draw(true);
    });
  }
}

async function touch() {
  const page = await open(phoneOf(390, 800)), middle = 195;
  const video = await page.evaluate(() => {
    const item = [...moodboard.all.values()].find((item) => item.kind === 'video' && item.poster && item.w > 300);
    moodboard.showPage(item.page || moodboard.board.pages[0].id);
    return item.id;
  });
  await page.waitForTimeout(1500);
  await bringTo(page, video, .5, middle);
  await page.waitForTimeout(300);
  await waitTillStill(page);
  ok('no elements', await countElements(page) === 0);
  const center = await page.evaluate((id) => {
    const { items, pictureHeight, view } = moodboard, item = items.get(id);
    return [(item.x + item.w / 2) * view.s + view.x, (item.y + pictureHeight(item) / 2) * view.s + view.y];
  }, video);
  await page.touchscreen.tap(...center);
  await page.waitForTimeout(700);
  ok('a tap on ▶ plays', await page.evaluate((id) => !!moodboard.nodes.get(id)?.querySelector('.vid.started'), video), center);

  for (const locked of [true, false]) {
    await page.evaluate((locked) => {
      moodboard.select(null);
      moodboard.setLocked(locked);
    }, locked);
    const id = await page.evaluate(() => {
      const items = [...moodboard.items.values()];
      const image = items.find((item) => item.kind === 'image' && item.id !== moodboard.selectedId && item.w > 200);
      return (image || items.find((item) => item.kind === 'text')).id;
    });
    await bringTo(page, id, .5, middle);
    await page.waitForTimeout(400);
    await page.touchscreen.tap(...await placeOf(page, id, 30));
    await page.waitForTimeout(300);
    ok('a tap selects, locked ' + locked, await page.evaluate(() => moodboard.selectedId) === id);
  }
}

// The largest element over the board, in screens.
const largestElement = (page) => page.evaluate(() => {
  const { viewport, vpRect } = moodboard;
  let largest = { screens: 0 };
  for (const element of viewport.querySelectorAll('*')) {
    const box = element.getBoundingClientRect(), screens = +(box.width * box.height / (vpRect.width * vpRect.height)).toFixed(1);
    if (screens > largest.screens) largest = { screens, name: element.id || element.className };
  }
  return largest;
});

async function largestAt(page, zooms, view) {
  const found = [];
  for (const s of zooms) {
    await setView(page, { ...view, s });
    found.push(await largestElement(page));
  }
  return found;
}

// A zone whose name is on the screen with no item over it, and where to press that.
const findZoneName = (page) => page.evaluate(() => {
  const { view, vpRect, itemAt, toWorld } = moodboard;
  for (const zone of moodboard.pageZones()) {
    const x = zone.x * view.s + view.x + 20, y = zone.y * view.s + view.y - 18, place = [x + vpRect.left, y + vpRect.top];
    const isInside = x > 60 && x < vpRect.width - 60 && y > 90 && y < vpRect.height - 120;
    if (isInside && !itemAt(toWorld(...place))) return { id: zone.id, place, zoneX: zone.x };
  }
});

const findEmptyPlace = (page) => page.evaluate(() => {
  for (let x = 30; x < 900; x += 7) {
    for (const y of [300, 400, 500]) if (!moodboard.zoneAt(x, y) && !moodboard.itemAt(moodboard.toWorld(x, y))) return [x, y];
  }
});

async function dragWithFinger(page, touch, [x, y], dx) {
  await touch('touchStart', [[x, y]]);
  for (let i = 1; i <= 5; i++) {
    await touch('touchMove', [[x + i * dx / 5, y]]);
    await page.waitForTimeout(30);
  }
  await touch('touchEnd', []);
}

async function checkPinch(page, touch, name) {
  await page.evaluate(() => moodboard.selectZone(null));
  await setView(page, { s: .51, x: -108, y: -4005 });
  await page.waitForTimeout(500);
  const fingers = (apart) => [[220 - apart, 400], [220 + apart, 400]];
  let most = 0;
  await touch('touchStart', fingers(180));
  for (let apart = 180; apart > 60; apart -= 8) {
    await touch('touchMove', fingers(apart));
    most = Math.max(most, (await largestElement(page)).screens);
  }
  await touch('touchEnd', []);
  await page.waitForTimeout(700);
  ok(name + 'the pinch that crashed: nothing large', most <= 1.3 && await page.evaluate(() => moodboard.view.s) < .4, most);
}

async function checkZones(withTouch) {
  const page = await open(withTouch ? phoneOf(440, 736) : DESKTOP), name = withTouch ? 'touch: ' : 'mouse: ';
  const touch = touchWith(await page.context().newCDPSession(page));
  const overview = { s: .33, x: 100, y: 150 };
  const countShown = () => page.evaluate(() => document.querySelectorAll('.zone.on').length);
  await showFirstPage(page);
  await page.waitForTimeout(1500);
  await page.evaluate(() => moodboard.setLocked(false));
  await setView(page, overview);
  await waitTillStill(page);
  ok(name + 'no zone in the page at rest', await countShown() === 0);
  const atRest = await largestAt(page, [.25, .5, 1, 3], { x: 100, y: -300 });
  ok(name + 'nothing larger than the screen, at any zoom', atRest.every(({ screens }) => screens <= 1.3), atRest);

  await setView(page, overview);
  await page.waitForTimeout(400);
  let zone = await findZoneName(page);
  if (withTouch) await page.touchscreen.tap(...zone.place);
  else {
    await page.mouse.move(...zone.place);
    ok(name + 'pointed at: its name is there', await page.evaluate(() => document.querySelector('.zone.on')?.dataset.zone) === zone.id);
    const empty = await findEmptyPlace(page);
    await page.mouse.move(...empty);
    ok(name + 'and gone again', await countShown() === 0, empty);
    await page.mouse.click(...zone.place);
  }
  await page.waitForTimeout(400);
  const selected = await page.evaluate(() => ({ zone: moodboard.selectedZone, menu: !!moodboard.popover }));
  ok(name + 'its name opens its menu', selected.zone === zone.id && selected.menu, selected);
  const whileSelected = await largestAt(page, [.25, 1, 3]);
  ok(name + 'also selected never much larger', whileSelected.every(({ screens }) => screens <= 8), whileSelected);

  await page.evaluate(() => {
    moodboard.closePopover();
    moodboard.selectZone(null);
  });
  await setView(page, overview);
  await page.waitForTimeout(400);
  zone = await findZoneName(page);
  const [x, y] = zone.place;
  if (withTouch) await dragWithFinger(page, touch, zone.place, 33);
  else await drag(page, zone.place, [x + 33, y], 5);
  await page.waitForTimeout(600);
  const saved = (await api('GET', '/api/board')).zones.find(({ id }) => id === zone.id), moved = saved.x - zone.zoneX;
  ok(name + 'dragged by its name', Math.abs(moved - 100) <= 2, moved);
  await api('PATCH', '/api/zones/' + zone.id, { x: zone.zoneX });
  await page.waitForTimeout(400);
  if (withTouch) await checkPinch(page, touch, name);
  await page.context().close();
}

async function checkNamesFreed() {
  const page = await open(DESKTOP), countNames = () => page.evaluate(() => moodboard.scene.stats().names);
  const [{ x, y, page: on }] = (await api('GET', '/api/board')).items;
  await page.evaluate((id) => moodboard.showPage(id), on);
  await bringTo(page, (await api('GET', '/api/board')).items[0].id, .5);
  await waitTillStill(page);
  const before = await countNames(), zone = await api('POST', '/api/zones', { tag: 'short-lived', page: on, x, y, w: 600, h: 400 });
  const reaches = (count) => page.waitForFunction((n) => moodboard.scene.stats().names === n, count).then(() => true, () => false);
  const made = await reaches(before + 1);
  await api('DELETE', '/api/zones/' + zone.id);
  ok('a deleted zone’s name leaves the graphics card', made && await reaches(before), [before, made, await countNames()]);
  await page.context().close();
}

async function zones() {
  await checkNamesFreed();
  await checkZones(false);
  await checkZones(true);
}

async function http() {
  const page = await newPage({}, 30000);
  await page.goto(process.env.LAN);
  await page.waitForTimeout(1200);
  const text = await page.textContent('body');
  ok('says what to do', /tailscale serve --bg/.test(text), text.slice(0, 400));
  await shot(page, 'http');
}

run(async () => {
  const part = process.argv[2];
  if (part === 'http') return http();
  await { mouse, look, touch, zones }[part]();
  ok('no errors', !errors.length, errors);
});
