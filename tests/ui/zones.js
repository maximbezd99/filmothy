// Zones: MCP, API and the page.
const {
  PHONE, api, drag, edit, errors, itemSelector, mcp, newPage, ok, openBoard, run, setView, shot,
} = require('./browser');

const HOME_VIEW = { s: .5, x: 100, y: 120 };

// 160 texts, 16 a row, 400 apart and 200 down.
async function addTexts() {
  const add = async (i) => (await api('POST', '/texts', { text: `note ${i}`, x: (i % 16) * 400, y: Math.floor(i / 16) * 200, w: 300 })).id;
  const ids = [];
  for (let i = 0; i < 160; i += 20) ids.push(...await Promise.all([...Array(20).keys()].map((k) => add(i + k))));
  return ids;
}

async function checkApi(ids) {
  const countOf = async (args) => { const said = await mcp('get_items', args); return +(/^(\d+) texts?/.exec(said) || [said, said])[1]; };
  const getItem = (id) => api('GET', '/items/' + id), zoneOf = async (tag) => {
    const { tags, zones } = await api('GET', '');
    return zones.find((z) => z.tag === tags.find((t) => t.name === tag)?.id);
  };

  ok('no zones: every item', await countOf({ page: 'Default' }) === 160);
  const made = await edit({ op: 'add_zone', tag: 'Main film', x: -50, y: -50, width: 1700, height: 1000 },
    { op: 'add_zone', tag: 'Old takes', x: 3150, y: -50, width: 1700, height: 1000 }, { op: 'update_tag', tag: 'Old takes', skip: true });
  ok('add_zone', /1\. .*Main film.* 20 items.*\n2\. .*Old takes.* 20 items/.test(made), made);
  const overview = await mcp('get_board');
  ok('get_board: the zones', /Main film \(20, 1 zone\), Old takes \(20, 1 zone, skip/.test(overview), overview);
  ok('by tag', await countOf({ tag: 'main FILM' }) === 20);
  ok('skip: asked for', await countOf({ tag: 'Old takes' }) === 20);
  ok('untagged', await countOf({ page: 'Default', untagged: true }) === 120);
  ok('all', await countOf({ page: 'Default', all: true }) === 160);
  ok('unknown tag', /tags: Main film/.test((await mcp('get_items', { tag: 'x' })).error));
  const inFilm = await api('GET', '/items?tag=Main%20film'), listed = await api('GET', '/items');
  ok('API list', inFilm.items.length === 20 && listed.items.length === 140 && listed.left_out === 20);
  ok('API: bad flag tolerated', (await api('GET', '/items?untagged=true')).items.length === 120);

  const itemMade = async (said) => getItem(/#(\d+)/.exec(said)[1]);
  const placed = await itemMade(await edit({ op: 'add_text', text: 'placed', width: 60, to: { zone: 'Main film' } }));
  ok('add into a zone', placed.zone_tags?.[0] === (await zoneOf('Main film')).tag, placed);
  ok('no room', /no free spot|smaller `width`/.test((await edit({ op: 'add_text', text: 'x', width: 1699, to: { zone: 'Main film' } })).error));
  await edit({ op: 'arrange', items: [ids[159]], width: 50, to: { zone: 'Old takes' } });
  ok('move into a zone', (await getItem(ids[159])).zone_tags?.[0] === (await zoneOf('Old takes')).tag);
  const first = await getItem(ids[0]);
  ok('own tags not touched', first.tags === undefined && first.zone_tags.length === 1);
  const movedZone = await edit({ op: 'update_zone', zone: 'Old takes', y: 5000, move_items: true });
  ok('move with items', (await getItem(ids[8])).y === 5050 && (await zoneOf('Old takes')).y === 5000, movedZone);
  await edit({ op: 'update_zone', zone: 'Old takes', y: -50, move_items: true });
  const { paths } = await api('GET', '/openapi.json'), one = paths['/api/boards/{board}/zones/{id}'];
  ok('in the API docs', paths['/api/boards/{board}/zones'] && one && paths['/api/boards/{board}/items'].get && JSON.stringify(one).includes('ZonePatch'));
}

const savedZones = async () => (await api('GET', '')).zones;
const drawnZone = async () => (await savedZones())[2];
const savedX = async (id) => (await api('GET', '/items/' + id)).x;
const zoneSelector = (id) => `.zone[data-zone="${id}"] `, labelSelector = (id) => zoneSelector(id) + '.zone-label';
const waitForZones = (page, count) => page.waitForFunction((count) => filmothy.boardZones().length === count, count);
const deselect = (page) => page.evaluate(() => filmothy.selectZone(null));

async function goTo(page, view) {
  await setView(page, view);
  await page.waitForTimeout(350);
}

async function checkDrawing(page) {
  const countCaught = () => page.evaluate(() => filmothy.scene.stats().caught);
  await goTo(page, HOME_VIEW);
  ok('zones shown', await page.evaluate(() =>
    filmothy.zoneViews.size === 2 && document.querySelector('.zone.skip .zone-label').textContent === 'Old takes'));
  await shot(page, 'z1');
  ok('page and server agree', await page.evaluate(() => filmothy.boardZones().every((zone) => {
    const byServer = [...filmothy.items.values()].filter((item) => item.zone_tags?.includes(zone.tag)).map((item) => item.id);
    return filmothy.itemsIn(zone).sort().join() === byServer.sort().join();
  })));

  await page.click('#add-zone');
  await page.mouse.move(960, 80);
  await page.mouse.down();
  await page.mouse.move(1200, 300, { steps: 5 });
  const caught = await countCaught();
  ok('caught ones outlined', caught === 4, caught);
  await page.mouse.move(1280, 620, { steps: 3 });
  await page.mouse.up();
  await page.waitForSelector('.zone-new input');
  await page.waitForTimeout(150);
  await page.keyboard.type('Alternates');
  await shot(page, 'z2');
  await page.keyboard.press('Enter');
  await waitForZones(page, 3);
  await page.waitForFunction(() => filmothy.selectedZone && filmothy.selectedZone !== 'new');
  const zone = await drawnZone();
  ok('drawn and saved', zone.x === 1720 && zone.y === -80 && zone.w === 640 && zone.h === 1080, zone);
  ok('outline gone', await countCaught() === 0);
}

async function checkMoving(page, id, inZone) {
  ok('knobs at the corners', await page.evaluate(() => {
    const frame = document.querySelector('.zone.selected').getBoundingClientRect();
    return ['nw', 'ne', 'sw', 'se'].every((corner) => {
      const knob = document.querySelector(`.zone.selected [data-e=${corner}]`).getBoundingClientRect();
      const x = corner[1] === 'w' ? frame.left : frame.right, y = corner[0] === 'n' ? frame.top : frame.bottom;
      return Math.abs(knob.x + knob.width / 2 - x) < 2 && Math.abs(knob.y + knob.height / 2 - y) < 2;
    });
  }));
  const dragPart = async (selector, dx, dy, key) => {
    const box = await (await page.$(selector)).boundingBox();
    const x = box.x + Math.min(box.width / 2, 400), y = box.y + box.height / 2;
    if (key) await page.keyboard.down(key);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx / 2, y + dy / 2, { steps: 3 });
    await page.mouse.move(x + dx, y + dy);
    await page.mouse.up();
    if (key) await page.keyboard.up(key);
    await page.waitForTimeout(350);
    return drawnZone();
  };
  let zone = await dragPart(zoneSelector(id) + '[data-e="se"]', -50, -100);
  ok('resize', zone.w === 540 && zone.h === 880 && zone.x === 1720, zone);
  zone = await dragPart(zoneSelector(id) + '[data-e="w"]', 20, 0);
  ok('resize from the left', zone.x === 1760 && zone.w === 500, zone);
  const itemX = await savedX(inZone);
  zone = await dragPart(labelSelector(id), 10, 20);
  ok('move: the frame only', zone.x === 1780 && zone.y === -40 && await savedX(inZone) === itemX, zone);
  zone = await dragPart(labelSelector(id), 10, 0, 'Shift');
  ok('with Shift: what is in it too', zone.x === 1800 && await savedX(inZone) === itemX + 20
    && await page.evaluate((id) => filmothy.items.get(id).x, inZone) === itemX + 20);
  for (let i = 0; i < 2; i++) {
    await page.keyboard.press('Control+z');
    await page.waitForTimeout(400);
  }
  zone = await drawnZone();
  ok('undo both', zone.x === 1760 && zone.y === -80 && await savedX(inZone) === itemX, zone);
  await page.keyboard.press('Control+Shift+Z');
  await page.waitForTimeout(400);
  zone = await drawnZone();
  ok('redo', zone.x === 1780, zone);
}

async function checkMenu(page, id) {
  await page.click(labelSelector(id));
  await page.waitForSelector('.zone-menu');
  await page.waitForTimeout(150);
  await shot(page, 'z3');
  await page.click('.zone-menu .lb-switch >> nth=0');
  await page.waitForFunction(() => document.querySelector('.zone-menu .lb-switch').getAttribute('aria-checked') === 'true');
  ok('skip set', (await api('GET', '')).tags[2].skip === true);
  await page.fill('.zone-menu .lb-name', 'Spare');
  await page.keyboard.press('Enter');
  await page.waitForFunction((label) => document.querySelector(label).textContent === 'Spare', labelSelector(id));
  ok('renamed', true);
  await page.keyboard.press('Escape');
}

async function checkTags(page, ids) {
  await edit({ op: 'add_zone', tag: 'Agent', x: 0, y: 1500, width: 400, height: 300 });
  const agents = (await savedZones()).at(-1);
  await page.waitForFunction((id) => filmothy.zoneViews.has(id), agents.id);
  await edit({ op: 'delete_zone', zone: 'Agent' });
  await page.waitForFunction((id) => !filmothy.zoneViews.has(id), agents.id);
  ok('agent: shows and goes at once', true);
  const chipOf = (id, chip) => page.evaluate(([id, chip]) => filmothy.nodes.get(id).querySelector(chip)?.textContent, [id, chip]);
  ok('no unseen chips', !await page.$('.lb-chip'));
  const text = itemSelector(ids[0]) + ' .text';
  await page.hover(text);
  ok('chip from zone', await chipOf(ids[0], '.lb-chip.from-zone') === 'Main film');

  await deselect(page);
  await goTo(page, HOME_VIEW);
  const box = await (await page.$(text)).boundingBox();
  await drag(page, [box.x + 8, box.y + 8], [box.x + 8, box.y + 560], 4);
  await page.waitForFunction((id) => !filmothy.items.get(id).zone_tags, ids[0]);
  ok('dragged out: tag gone', await chipOf(ids[0], '.lb-chip') === undefined);
  await page.hover(itemSelector(ids[1]));
}

async function checkSelecting(page, id) {
  const viewY = () => page.evaluate(() => filmothy.view.y);
  const startY = await viewY();
  await drag(page, [280, 590], [280, 560], 3);
  ok('empty space in a zone pans', await viewY() === startY - 30);
  await deselect(page);
  const frame = await page.$eval(zoneSelector(id), (node) => {
    const { x, y } = node.getBoundingClientRect();
    return { x, y };
  });
  await page.mouse.click(frame.x, frame.y + 200);
  await page.waitForSelector('.zone-menu');
  ok('a click on the edge selects it', await page.evaluate(() => filmothy.selectedZone) === id);
  await page.keyboard.press('Escape');
  await deselect(page);

  await goTo(page, HOME_VIEW);
  await page.click(labelSelector(id));
  await page.keyboard.press('Escape');
  await page.keyboard.press('Delete');
  await waitForZones(page, 2);
  await page.keyboard.press('Control+z');
  await waitForZones(page, 3);
  ok('delete and undo: the same zone', (await drawnZone()).id === id);
}

async function checkLeavingItUnfinished(page) {
  const draw = async () => {
    await page.click('#add-zone');
    await drag(page, [400, 640], [500, 700], 3);
    await page.waitForSelector('.zone-new input');
    await page.waitForTimeout(80);
  };
  const clickAway = () => page.mouse.click(30, 700);
  await draw();
  await clickAway();
  await page.waitForTimeout(200);
  await draw();
  await page.keyboard.type('nope');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(250);
  ok('dropped', (await savedZones()).length === 3 && !await page.$('.zone[data-zone=new]'));
  await draw();
  await page.keyboard.type('kept');
  await clickAway();
  await page.waitForTimeout(400);
  ok('kept', (await savedZones()).length === 4);
  await page.click('#add-zone');
  await page.keyboard.press('Escape');
  ok('Escape leaves drawing', !await page.$('#zone-sheet'));
}

async function checkNames(page, id) {
  await page.evaluate(() => filmothy.setLocked(true));
  const pointerEvents = await page.$eval(labelSelector(id), (label) => getComputedStyle(label).pointerEvents);
  ok('locked: name not in the way', pointerEvents === 'none');
  await page.evaluate(() => filmothy.setLocked(false));

  const zonesShown = () => page.evaluate(() => [...document.querySelectorAll('.zone.on')].map((zone) => ({
    width: zone.getBoundingClientRect().width, narrow: zone.hasAttribute('data-narrow'),
    named: getComputedStyle(zone.querySelector('.zone-label')).display !== 'none',
  })));
  const isNarrowRight = ({ width, narrow }) => (width < 60) === narrow;
  await goTo(page, { s: .25, x: 40, y: 100 });
  await page.waitForTimeout(300);
  await shot(page, 'z4');
  await goTo(page, { s: .03, x: 40, y: 100 });
  await page.waitForTimeout(400);
  const far = await zonesShown();
  ok('far out: narrow zones have no name', far.length && far.every((zone) => isNarrowRight(zone) && zone.named === !zone.narrow), far);
  await goTo(page, { s: .25, x: 40, y: 100 });
  await page.waitForTimeout(400);
  const near = await zonesShown();
  ok('closer: their names are back', near.every(isNarrowRight) && near.some((zone) => !zone.narrow), near);
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.waitForTimeout(200);
  await shot(page, 'z5');
}

async function checkPhone() {
  const phone = await newPage(PHONE, 30000);
  await openBoard(phone);
  await phone.waitForFunction(() => filmothy.items.size > 100);
  await phone.waitForTimeout(600);
  await phone.evaluate(() => filmothy.setLocked(false));
  await setView(phone, { s: .4, x: 30, y: 160 });
  await phone.waitForTimeout(400);
  await phone.touchscreen.tap(...await phone.$eval('.zone-label', (label) => {
    const box = label.getBoundingClientRect();
    return [box.x + 30, box.y + 12];
  }));
  await phone.waitForSelector('.zone-menu');
  await phone.waitForTimeout(400);
  await shot(phone, 'z6');
  ok('phone: bars do not overlap', await phone.evaluate(() => {
    const dock = filmothy.$('#dock').getBoundingClientRect(), zoom = filmothy.$('.zoom').getBoundingClientRect();
    return (zoom.bottom <= dock.top || zoom.left >= dock.right) && dock.right <= innerWidth;
  }));
}

run(async () => {
  await api('POST', '/api/boards', { name: 'z' });
  const ids = await addTexts();
  await checkApi(ids);

  const page = await newPage({ viewport: { width: 1300, height: 800 } }, 6000);
  await openBoard(page);
  await page.waitForFunction(() => filmothy.items.size === 161);
  await page.waitForTimeout(500);
  await checkDrawing(page);
  const { id } = await drawnZone();
  await checkMoving(page, id, ids[5]);
  await checkMenu(page, id);
  await checkTags(page, ids);
  await checkSelecting(page, id);
  await checkLeavingItUnfinished(page);
  await checkNames(page, id);
  await checkPhone();
  ok('no errors', !errors.length, errors);
});
