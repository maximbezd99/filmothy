// Characters: what's chosen from the asset pack, styles and formats, the prompt it comes to, and the tools for them.
const { test } = require('node:test'), fs = require('fs'), path = require('path');
const { setup, assert } = require('./helpers');
const t = setup({ name: 'cast' });
const PACK = path.join(__dirname, '../../packs/characters/');

const make = (body = {}) => t.post('/api/characters', body);
const view = (id) => t.get('/api/characters/' + id);
const change = (id, body) => t.patch('/api/characters/' + id, body);
const choose = (id, traits) => change(id, { traits });

test('the pack, as served: every item has a picture, and says what it is', async () => {
  const [p] = await t.get('/api/packs'), pack = await t.get('/api/packs/' + p.id);
  assert.ok(p.items > 600);
  assert.equal(pack.categories.length, 59);
  const items = pack.categories.flatMap((c) => c.items), ids = [...new Set(items.map((i) => i.id))];
  for (const i of items) assert.ok(i.prompt && i.label, i.id);
  const look = async (id) => {
    const r = await t.call('GET', `/api/packs/${p.id}/thumbs/${id}`);
    assert.deepEqual([r.status, r.headers.get('content-type')], [200, 'image/webp'], id);
  };
  for (let n = 0; n < ids.length; n += 50) await Promise.all(ids.slice(n, n + 50).map(look));
  await t.refused(404, /no such picture/, 'GET', `/api/packs/${p.id}/thumbs/nope`);
  await t.refused(404, /no asset pack/, 'GET', '/api/packs/nope');
});

test('the pack is whole: nothing in it points at something that isn’t there', () => {
  const pack = JSON.parse(fs.readFileSync(PACK + 'pack.json')), ids = (list) => new Set(list.map((x) => x.id));
  const categories = ids(pack.categories), groups = ids(pack.groups);
  const items = ids(pack.categories.flatMap((c) => c.items)), colors = new Set(['auto', ...pack.colors.map((c) => c.name)]);
  assert.equal(categories.size, pack.categories.length, 'each category once');
  for (const c of pack.categories) {
    assert.ok(groups.has(c.group), `${c.id}: no group ${c.group}`);
    assert.ok(c.items.length, `${c.id} is empty`);
    assert.equal(ids(c.items).size, c.items.length, `${c.id}: each item once`);
    for (const i of c.items) {
      for (const no of i.conflicts || []) assert.ok(categories.has(no), `${i.id}: no category ${no}`);
      if (i.color) assert.ok(i.color.target && colors.has(i.color.default), `${i.id}: what is coloured, and how?`);
    }
  }
  for (const list of [pack.styles, pack.formats]) assert.equal(ids(list).size, list.length, 'each style and format once');
  for (const f of pack.formats) {
    assert.match(f.aspect_ratio, /^\d+:\d+$/, f.id);
    assert.equal(!!f.separator, f.views.length > 1, `${f.id}: what is between its views?`);
    assert.equal(ids(f.views).size, f.views.length, f.id);
    for (const { at: [x, y, w, h] } of f.views) assert.ok(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w < 1.001 && y + h < 1.001, f.id);
    const area = f.views.reduce((sum, { at }) => sum + at[2] * at[3], 0);
    assert.ok(Math.abs(area - 1) < 0.001, `${f.id}: its views fill it`);
  }
  for (const c of pack.colors) assert.match(c.hex, /^#[0-9a-f]{6}$/i, c.name);
  const pictures = fs.readdirSync(PACK + 'thumbs').map((f) => f.replace(/\.webp$/, ''));
  assert.deepEqual(pictures.filter((p) => !items.has(p)), [], 'pictures of nothing');
  assert.deepEqual([...items].filter((i) => !pictures.includes(i)), [], 'items without a picture');
});

test('a new one has the basics, in photorealism; its file is in the board folder', async () => {
  const i = await make({ name: 'Mara', x: 10, y: 20 });
  const { styles, formats } = await t.get('/api/packs/characters');
  assert.deepEqual([i.kind, i.caption, i.h], ['character', 'Mara', i.w * 0.8]);
  assert.deepEqual([i.character.style, i.character.format], [styles[0].id, formats[0].id]);
  assert.deepEqual(Object.keys(i.character.traits).sort(), [
    'age', 'bottom', 'ethnicity', 'eye-color', 'gender', 'hairstyle', 'shoes', 'skin-color', 'top',
  ]);
  assert.deepEqual(JSON.parse(fs.readFileSync(t.folder('cast', i.file))), i.character);
  assert.deepEqual((await make({ bare: true })).character.traits, {});
});

test('styles: the same person, drawn another way', async () => {
  const { id } = await make(), photo = JSON.parse((await view(id)).prompt);
  const v = await change(id, { style: 'anime' }), anime = JSON.parse(v.prompt);
  const excludes = (prompt, about) => prompt.constraints.exclusions.some((x) => about.test(x));
  assert.equal(v.aspect_ratio, '16:9');
  assert.match(photo.rendering.medium, /Photorealistic/);
  assert.match(anime.rendering.medium, /anime/);
  assert.doesNotMatch(anime.rendering.medium + anime.rendering.materials, /photorealistic|editorial photography/i);
  assert.ok(excludes(photo, /cel shading/));
  assert.ok(excludes(anime, /Photorealism/) && !excludes(anime, /cel shading|Illustration/));
  assert.deepEqual([anime.character, anime.composition], [photo.character, photo.composition]);
  await t.refused(400, /no style "oil"/, 'PATCH', '/api/characters/' + id, { style: 'oil' });
});

test('formats: the same person and style, with other views, in a shape of its own', async () => {
  const { id } = await make({ traits: { 'right-hand': 'medieval-weapons-longsword' } }), { formats } = await t.get('/api/packs/characters');
  const was = JSON.parse((await view(id)).prompt);
  for (const f of formats) {
    const v = await change(id, { format: f.id }), said = JSON.parse(v.prompt), whole = f.views.filter((x) => !['portrait', 'face'].includes(x.figure));
    assert.deepEqual([v.character.format, v.aspect_ratio], [f.id, f.aspect_ratio]);
    assert.deepEqual(Object.keys(said.composition), ['canvas', ...(f.separator ? ['separator'] : []), ...f.views.map((x) => x.id)]);
    assert.equal(Object.values(said.composition).filter((x) => /entire weapon/.test(x)).length, whole.length, 'only where it can be seen');
    assert.deepEqual({ ...said, composition: 0 }, { ...was, composition: 0 });
  }
  for (const more of [{ random: true }, { clear: true }, { style: 'anime' }]) {
    assert.equal((await change(id, more)).character.format, formats.at(-1).id, JSON.stringify(more));
  }
  await t.refused(400, /no format "comic"/, 'PATCH', '/api/characters/' + id, { format: 'comic' });
});

const ownStyles = async () => (await t.get('/api/board')).styles;

test('a style of the user’s own: in words, for each character that has it', async () => {
  const { id } = await make(), was = JSON.parse((await view(id)).prompt);
  const ink = await t.post('/api/styles', { name: ' Ink ', description: ' loose "ink" lines ' });
  assert.deepEqual([ink.name, ink.description], ['Ink', 'loose "ink" lines']);
  const v = await change(id, { style: ink.id }), said = JSON.parse(v.prompt);
  assert.deepEqual([v.character.style, v.style_name], [ink.id, 'Ink']);
  assert.equal(said.rendering.medium, 'Ink: loose "ink" lines');
  assert.doesNotMatch(v.prompt, /photo|anime/i);
  assert.deepEqual([said.character, said.composition], [was.character, was.composition]);
  await t.patch('/api/styles/' + ink.id, { description: 'thick brush' });
  assert.match((await view(id)).prompt, /Ink: thick brush/);
  assert.equal((await make({ style: 'ink' })).character.style, ink.id, 'by its name');
  await t.restart();
  await t.post('/api/open', { name: 'cast' });
  assert.deepEqual(await ownStyles(), [{ ...ink, description: 'thick brush' }]);
});

test('a style taken away isn’t offered, but stays with who has it; no two have one name', async () => {
  const oil = await t.post('/api/styles', { name: 'Oil', description: 'thick paint' }), { id } = await make({ style: 'Oil' });
  const add = (name, description = 'x') => ['POST', '/api/styles', { name, description }];
  await t.refused(400, /called "oil" already/, ...add('oil'));
  await t.refused(400, /called "Anime" already/, ...add('Anime'));
  await t.refused(400, /needs a name/, ...add('  '));
  await t.refused(400, /describe/, ...add('Chalk', ' '));
  await t.refused(404, /no style of your own/, 'PATCH', '/api/styles/anime', { description: 'x' });
  await t.patch('/api/styles/' + oil.id, { removed: true });
  assert.match((await view(id)).prompt, /Oil: thick paint/);
  await t.refused(400, /no style "Oil"/, 'POST', '/api/characters', { style: 'Oil' });
  assert.equal((await change(id, { style: oil.id })).character.style, oil.id, 'undo can give it back');
  const again = await t.post('/api/styles', { name: 'Oil', description: 'thin paint' });
  await t.refused(400, /called "Oil" already/, 'PATCH', '/api/styles/' + oil.id, { removed: false });
  assert.notEqual(again.id, oil.id);
});

test('a style or format that isn’t there any more: said, and nothing is changed until another is chosen', async () => {
  for (const [key, other] of [['style', 'anime'], ['format', 'turnaround']]) {
    const i = await make(), file = t.folder('cast', i.file);
    fs.writeFileSync(file, JSON.stringify({ ...i.character, [key]: 'gone' }));
    await t.refused(400, new RegExp(`${key} "gone".*choose another`), 'GET', '/api/characters/' + i.id);
    await t.refused(400, /choose another/, 'PATCH', '/api/characters/' + i.id, { note: 'x' });
    assert.ok(!('note' in JSON.parse(fs.readFileSync(file))));
    assert.equal((await change(i.id, { [key]: other })).character[key], other);
  }
});

test('one from before there were formats has the first', async () => {
  const i = await make({ style: 'anime' }), { format, ...before } = i.character;
  fs.writeFileSync(t.folder('cast', i.file), JSON.stringify(before));
  assert.deepEqual((await view(i.id)).character, { ...before, format });
});

test('choosing: colours, and nothing', async () => {
  const { id } = await make(), bottom = async (chosen) => (await choose(id, { bottom: chosen })).character.traits.bottom;
  assert.deepEqual(await bottom('bottom-cargo-pants'), { item: 'bottom-cargo-pants', color: 'olive' });
  assert.deepEqual(await bottom({ color: 'navy' }), { item: 'bottom-cargo-pants', color: 'navy' });
  assert.equal(JSON.parse((await view(id)).prompt).character.bottom.color.value, 'navy');
  assert.equal((await bottom('bottom-jeans')).color, 'navy', 'a colour of its own stays');
  const v = await choose(id, { bottom: null });
  assert.ok(!('bottom' in v.character.traits) && !('bottom' in JSON.parse(v.prompt).character));
  const wrong = [
    [/no category "tail"/, { tail: 'x' }], [/no "nope" in top/, { top: 'nope' }],
    [/no colour "mauve"/, { top: { item: 'top-shirt', color: 'mauve' } }], [/say which item/, { rings: { color: 'gold' } }],
  ];
  for (const [about, traits] of wrong) await t.refused(400, about, 'PATCH', '/api/characters/' + id, { traits });
  assert.deepEqual((await view(id)).character, v.character, 'a refused change changes nothing');
  await t.refused(400, /not a character/, 'GET', '/api/characters/' + (await t.text('x')).id);
  await t.refused(404, /no item/, 'GET', '/api/characters/nope');
});

test('what the user adds in words: in the prompt, with a rule of its own, and it stays', async () => {
  const { id } = await make(), was = JSON.parse((await view(id)).prompt), note = 'a scar over the left eyebrow, "wet" hair';
  assert.ok(!('user_direction' in was));
  const said = JSON.parse((await change(id, { note: `  ${note} ` })).prompt);
  assert.equal(said.user_direction, note);
  assert.match(said.constraints.precedence.at(-1), /user_direction/);
  delete said.user_direction;
  said.constraints.precedence.pop();
  assert.deepEqual(said, was, 'and nothing else changes');
  for (const more of [{ style: 'anime' }, { format: 'turnaround' }, { random: true }, { clear: true }, { traits: { top: 'top-shirt' } }]) {
    assert.equal((await change(id, more)).character.note, note, JSON.stringify(more));
  }
  const none = await change(id, { note: ' ' });
  assert.ok(!('note' in none.character));
  assert.doesNotMatch(none.prompt, /user_direction/);
  assert.equal((await make({ note: 'left-handed' })).character.note, 'left-handed');
});

test('what can’t go together: the one chosen last stays', async () => {
  const { id } = await make(), pack = await t.get('/api/packs/characters');
  const left = pack.categories.find((c) => c.id === 'left-hand').items.find((i) => !i.conflicts).id;
  await choose(id, { 'left-hand': left });
  const both = await choose(id, { 'right-hand': 'medieval-weapons-longsword' });
  assert.ok(!('left-hand' in both.character.traits));
  assert.match(both.did.join(), /took off/);
  assert.match(both.prompt, /equipment_pose/);
  const { traits } = (await choose(id, { 'left-hand': left })).character;
  assert.ok('left-hand' in traits && !('right-hand' in traits));
});

test('at random: always whole, never with what can’t go together; and put back exactly', async () => {
  const { id } = await make(), pack = await t.get('/api/packs/characters'), seen = new Set();
  const itemOf = (category, item) => pack.categories.find((x) => x.id === category).items.find((x) => x.id === item);
  for (let n = 0; n < 60; n++) {
    const { character: c, missing } = await change(id, { random: true });
    seen.add(JSON.stringify(c));
    assert.equal(missing, undefined);
    for (const { id, always } of pack.categories) if (always) assert.ok(c.traits[id], id);
    for (const [category, { item }] of Object.entries(c.traits)) {
      const clash = (itemOf(category, item).conflicts || []).filter((no) => no !== category && c.traits[no]);
      assert.deepEqual(clash, [], `with ${item} in ${category}`);
    }
    assert.deepEqual((await change(id, { clear: true, style: c.style, format: c.format, traits: c.traits })).character, c);
  }
  assert.ok(seen.size > 55);
});

test('kept over a restart; one written wrong outside the app says so', async () => {
  const i = await make({ style: 'anime' });
  await t.restart();
  await t.post('/api/open', { name: 'cast' });
  assert.deepEqual((await t.item(i.id)).character, i.character);
  fs.writeFileSync(t.folder('cast', i.file), '{ nope');
  const bad = await t.item(i.id);
  assert.ok(!bad.character);
  assert.match(bad.character_error, /can't be read/);
});

test('the tools', async () => {
  const all = await t.mcp('search_assets');
  assert.equal(all.groups.length, 9);
  assert.ok(all.styles.some((s) => s.style === 'Anime') && all.formats.some((f) => f.format === 'turnaround' && f.aspect_ratio === '16:9'));
  assert.ok(all.colors.includes('navy'));
  const hair = (await t.mcp('search_assets', { category: 'hairstyle', query: 'bob' })).items;
  assert.ok(hair.length && hair.every((i) => i.category === 'hairstyle'));
  assert.ok((await t.mcp('search_assets', { category: 'clothing', limit: 5 })).more);
  await t.mcpRefused(/no category/, 'search_assets', { category: 'nope' });
  assert.ok((await t.mcp('search_assets', { query: 'gothic coat' })).items.length, 'found by what’s in its id, too');
  const seen = await t.tool('search_assets', { query: 'coat', thumbnails: true });
  assert.ok(seen.content.some((c) => c.type === 'image' && c.mimeType === 'image/webp'));

  const traits = { hairstyle: hair[0].id, top: { item: 'top-shirt', color: 'navy' } };
  const c = await t.mcp('create_character', { name: 'Vex', style: 'anime', traits, note: 'sleeves rolled up' });
  assert.deepEqual([c.style, c.note, !!c.page], ['Anime', 'sleeves rolled up', true]);
  assert.match(c.prompt, /sleeves rolled up/);
  await t.mcpRefused(/no "nope" in eyewear/, 'update_character', { id: c.id, traits: { eyewear: 'nope' } });
  assert.equal((await t.mcp('update_character', { id: c.id, style: 'photorealism', traits: { top: null } })).style, 'Photorealism');
  await t.mcp('save_style', { name: 'Chalk', description: 'dusty pastel' });
  await t.mcp('save_style', { style: 'chalk', description: 'dusty chalk' });
  await t.mcpRefused(/describe the style/, 'save_style', { name: 'Nothing' });
  assert.ok((await t.mcp('search_assets')).styles.some((s) => s.style === 'Chalk' && s.own && s.description === 'dusty chalk'));
  const drawn = await t.mcp('update_character', { id: c.id, style: 'Chalk', format: 'full-body' });
  assert.deepEqual([drawn.style, drawn.format, drawn.aspect_ratio], ['Chalk', 'full-body', '2:3']);
  assert.match(drawn.prompt, /Chalk: dusty chalk/);
  const g = await t.mcp('get_character', { id: c.id });
  assert.ok(!g.traits.some((x) => x.category === 'top'));
  assert.equal((await t.call('GET', g.references[0])).status, 200);
});
