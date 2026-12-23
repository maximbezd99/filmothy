const { test, after } = require('node:test'), http = require('http'), fs = require('fs'), path = require('path');
const { setup, file, png, wait, assert, KEY } = require('./helpers');
// Someone else's server, that answers could point to: it must never see the key.
const strangers = [];
const stranger = http.createServer((q, r) => { strangers.push(q.headers.authorization || 'no key'); r.statusCode = 404; r.end(); });
after(() => { stranger.closeAllConnections?.(); stranger.close(); });
const price = (unit, cost_usd, more) => ({ billable: 'output_image', unit, cost_usd, ...more });
const t = setup({
  name: 'made',
  elsewhere: () => new Promise((ok) => stranger.listen(0, '127.0.0.2', () => ok('http://127.0.0.2:' + stranger.address().port))),
  models: [
    { id: 'a/flat', name: 'A: Flat', created: 5, pricing: [price('image', .03), price('image', .01, { variant: 'small' })] },
    {
      id: 'b/tiers', name: 'B: Tiers', created: 4, supported_parameters: { input_references: { max: 2, min: 1 } },
      pricing: [price('image', .09, { variant: 'large' }), price('image', .02, { variant: 'small' })],
    },
    { id: 'c/pixels', name: 'C: Pixels', created: 3, pricing: [price('megapixel', .1)] },
    { id: 'd/cutout', name: 'D: Cutout', created: 9, architecture: { input_modalities: ['image'] } },
  ],
});
const image = (body) => t.post('/images/generate', { model: 'google/gemini-3.1-flash-image', ...body });
const refuse = (about, body, status = 400) => t.refused(status, about, 'POST', '/images/generate', { model: 'google/gemini-3.1-flash-image', ...body });
const video = (body) => t.post('/videos/generate', { prompt: 'waves', model: 'google/veo-3.1-fast', ...body });
const noVideo = (about, body, status = 400) => (
  t.refused(status, about, 'POST', '/videos/generate', { prompt: 'waves', model: 'google/veo-3.1-fast', ...body }));
const sent = () => t.openrouter.asked.at(-1);
const done = async (id) => {
  for (let i = 0; i < 150; i++) {
    const g = (await t.get('/generations')).generations.find((g) => g.id === id);
    if (g.status !== 'running') return g;
    await wait(40);
  }
  throw Error('never done');
};
let pic, pic2, clip;

test('image models: newest first, with prices and limits', async () => {
  const list = await t.get('/api/images/models');
  assert.deepEqual(list.map((m) => m.id), ['a/flat', 'b/tiers', 'c/pixels', 'google/gemini-3.1-flash-image']);   // no cutouts: it takes no prompt
  const [flat, tiers, pixels, plain] = list;
  assert.deepEqual([flat.price.per_image, flat.price.estimated, flat.price.varies], [.03, false, false]);
  assert.deepEqual([tiers.price.per_image, tiers.price.varies, tiers.max_references, tiers.min_references], [.02, true, 2, 1]);
  assert.deepEqual([+pixels.price.per_image.toFixed(4), pixels.price.estimated], [.105, true]);
  assert.deepEqual([plain.price ?? null, plain.max_references, plain.aspect_ratios], [null, 4, ['1:1']]);
});

test('make an image', async () => {
  pic = await t.upload(png(90, 60), 'name=one.png&x=0&y=0');
  pic2 = await t.upload(png(60, 90), 'name=two.png&x=400&y=0');
  clip = await t.upload(file('clip.mp4'), 'name=c.mp4&x=800&y=0');
  const i = await image({ prompt: ' A quiet harbor at first light, wide ', aspect_ratio: '1:1', caption: 'Harbor', x: 5, y: 900, w: 240 });
  assert.deepEqual([i.kind, i.caption, i.x, i.y, i.w], ['image', 'Harbor', 5, 900, 240]);
  assert.match(i.file, /^images\/gen-[0-9a-f]{16}\.png$/);
  const { cost, provider, prompt, item } = i.generation;
  assert.deepEqual([cost, provider, prompt, item], [.04, 'Stand-in', 'A quiet harbor at first light, wide', i.id]);
  assert.deepEqual(sent(), { model: 'google/gemini-3.1-flash-image', prompt: 'A quiet harbor at first light, wide', aspect_ratio: '1:1' });
  assert.equal((await t.get('')).items.find((x) => x.id === i.id).generated, true);
  await image({ prompt: 'x', aspect_ratio: '7:3' }); assert.ok(!('aspect_ratio' in sent()));
  assert.equal((await t.get('/api/settings')).model, 'google/gemini-3.1-flash-image');
});

test('references: named the way models expect, and within limits', async () => {
  const refs = [{ item: pic.id }, { item: pic2.id }];
  await image({ prompt: '@Image1 рядом с @image2, a@b.c @Ñ @', references: refs });
  assert.equal(sent().prompt, 'Image 1 рядом с Image 2, a@b.c @Ñ @');
  assert.deepEqual(sent().input_references.map((r) => r.image_url.url), [png(90, 60), png(60, 90)].map((b) => 'data:image/png;base64,' + b.toString('base64')));
  await refuse(/mentions @Image3, but there are only 2/, { prompt: '@Image3', references: refs });
  await refuse(/mentions @Image0/, { prompt: '@Image0', references: refs });
  await refuse(/no reference images/, { prompt: '@Image1' });
  await refuse(/at most 4/, { prompt: 'x', references: Array(5).fill(refs[0]) });
  await refuse(/doesn't take reference/, { prompt: 'x', model: 'a/flat', references: refs });
  await refuse(/attach at least 1 reference image$/, { prompt: 'x', model: 'b/tiers' });
  await refuse(/isn't an image/, { prompt: 'x', references: [{ item: clip.id }] });
  await refuse(/no item "nope"/, { prompt: 'x', references: [{ item: 'nope' }] });
  await refuse(/describe the image/, { prompt: '  ' });
  await refuse(/no page/, { prompt: 'x', page: 'Nope' });
  const large = await t.upload(png(3000, 1500), 'name=large.png&x=0&y=5000');
  await image({ prompt: 'x', references: [{ item: large.id }] });
  const b = Buffer.from(sent().input_references[0].image_url.url.split(',')[1], 'base64');
  assert.ok(b.length && !b.equals(png(3000, 1500)));
});

test('a failure is told and written down', async () => {
  const before = await t.get('/generations');
  await refuse(/Prompt was flagged/, { prompt: 'REFUSE this' }, 502);
  await refuse(/didn't return an image/, { prompt: 'NOTHING comes' }, 502);
  const g = await t.get('/generations');
  const cost = +(g.total_cost - before.total_cost).toFixed(4);
  assert.deepEqual([g.count - before.count, g.failed - before.failed, cost], [2, 2, .04]);   // the second was paid for
  assert.deepEqual([g.generations[0].prompt, g.generations[1].error, g.generations[1].on_board], ['NOTHING comes', 'Prompt was flagged', false]);
});

test('video models: limits and prices', async () => {
  const list = await t.get('/api/videos/models'), of = (id) => list.find((m) => m.id === id);
  assert.ok(list.length === 10 && list[0].id === 'google/veo-3.1-fast' && !of('runway/aleph-2'));
  const veo = of('google/veo-3.1-fast'), gen = of('runway/gen-4.5'), sd = of('bytedance/seedance-2.6'), grok = of('x-ai/grok-imagine-video-1.5');
  assert.deepEqual([veo.durations, veo.resolutions], [[4, 6, 8], ['720p', '1080p', '4K']]);
  assert.deepEqual(veo.prices.map((p) => [p.per_second, p.per_second_silent]), [[.1, .08], [.12, .1], [.3, .25]]);
  assert.deepEqual([gen.prices[0].per_second, gen.max_references, gen.first_frame, gen.last_frame, gen.audio], [.12, 0, true, false, 'never']);
  assert.ok(!sd.durations.some((d) => d < 4) && sd.prices[0].per_second > .1 && sd.prices[0].per_second < .5);   // -1 is left out
  assert.deepEqual([grok.max_references, grok.reference_resolutions, grok.prices[0].per_second], [14, ['480p', '720p'], .08]);
});

test('what a video model can’t do is refused before anything is sent', async () => {
  const n = t.openrouter.asked.length, f = { item: pic.id }, gen = { model: 'runway/gen-4.5' }, grok = { model: 'x-ai/grok-imagine-video-1.5' };
  await noVideo(/5-second video — it takes 4, 6, 8/, { duration: 5 });
  await noVideo(/aspect ratio 1:1/, { aspect_ratio: '1:1' });
  await noVideo(/resolution 480p/, { resolution: '480p' });
  await noVideo(/without sound/, { ...gen, audio: true });
  await noVideo(/needs a first frame/, { last_frame: f });
  await noVideo(/can't end on/, { ...gen, first_frame: f, last_frame: f });
  await noVideo(/only makes 8-second/, { references: [f], duration: 4 });
  await noVideo(/at most 3/, { references: [f, f, f, f] });
  await noVideo(/doesn't take reference/, { ...gen, references: [f] });
  await noVideo(/can't take both/, { first_frame: f, references: [f] });
  await noVideo(/1080p — it takes 480p, 720p/, { ...grok, resolution: '1080p', references: [f] });
  await noVideo(/only 1 reference/, { ...grok, prompt: '@Image2', references: [f] });
  await noVideo(/isn't one of the supported/, { model: 'a/flat' });
  await noVideo(/isn't an image/, { first_frame: { item: clip.id } });
  await noVideo(/describe the video/, { prompt: ' ' });
  assert.equal(t.openrouter.asked.length, n);
});

const jobs = async () => (await t.get('')).jobs || [];
const jobOf = async (id) => (await jobs()).find((g) => g.id === id)?.job;
const moveJob = (id, place) => t.patch(`/generations/${id}/placeholder`, place);

test('one that comes out taller than its place is made narrower, so that it covers nothing that was free', async () => {
  const y = 20000, ask = { prompt: 'a pier', wait: false, w: 300, references: [{ item: pic.id }] };
  const [free, tight, over] = [0, 1000, 2000].map((x) => ({ ...ask, x, y }));
  await t.upload(png(90, 60), `name=below.png&x=1100&y=${y + 400}`); await t.upload(png(90, 60), `name=under.png&x=2100&y=${y + 200}`);
  const land = async (body) => {
    const g = await image(body), d = await done(g.id), i = (await t.get('')).items.find((i) => i.id === d.item);
    assert.equal(g.job.h, 300);   // square: what the model makes that's nearest to the reference
    return [i.x, i.y, i.w, d.narrowed_from ?? null];
  };
  assert.deepEqual(await land(free), [0, y, 300, null]);   // 300 x 500, as tall as it likes
  assert.deepEqual(await land(tight), [1000, y, 226, 300]);   // 376 high: what's below is 24 px away
  assert.deepEqual(await land(over), [2000, y, 300, null]);   // it was put there over something
  const said = await t.mcp('generate_image', { images: [{ prompt: 'a mill', caption: 'Mill' }], references: [pic.n], width: 300, to: { x: 1000, y: y - 420 } });
  assert.match(said, /done: #\d+ "Mill" on Default, 1000,19580 \d+×\d+;.*narrower than the 300 px asked for/);
  const { items } = await t.get(''), mill = items.find((i) => i.caption === 'Mill');
  assert.ok(mill.y + mill.w / .6 + 30 <= y, `${mill.w}`);
});

test('make an image without waiting: a placeholder that can be moved, and the image takes its place', async () => {
  const g = await image({ prompt: 'SLOW700 a pier', aspect_ratio: '1:1', x: 10, y: 6000, w: 200, wait: false, title: 'Pier' });
  assert.deepEqual([g.status, g.job.title, g.job.w, g.job.h], ['running', 'Pier', 200, 200]);
  await moveJob(g.id, { x: 500, y: 6100 });
  await moveJob(g.id, { w: 300 });
  const { x, y, w, h } = await jobOf(g.id);
  assert.deepEqual([x, y, w, h], [500, 6100, 300, 300]);
  await t.refused(400, /still being made/, 'DELETE', `/generations/${g.id}/placeholder`);
  const d = await done(g.id);
  assert.deepEqual([d.status, d.cost, d.provider, d.job ?? null], ['ok', .04, 'Stand-in', null]);
  const it = (await t.get('')).items.find((i) => i.generation_id === g.id);
  assert.deepEqual([it.id, it.x, it.y, it.w], [d.item, 500, 6100, 300]);
  await moveJob(g.id, { x: 700 });
  assert.equal((await t.item(it.id)).x, 700, 'it had arrived meanwhile: moved itself');
});

test('an image that failed keeps its placeholder till it’s dismissed', async () => {
  const f = await image({ prompt: 'REFUSE', x: 10, y: 6500, wait: false });
  assert.match((await done(f.id)).error, /flagged/);
  await moveJob(f.id, { x: 20 });
  assert.equal((await jobOf(f.id)).x, 20);
  await t.delete(`/generations/${f.id}/placeholder`);
  assert.equal(await jobOf(f.id), undefined);
  await t.refused(404, /no such generation/, 'PATCH', '/generations/nope/placeholder', { x: 1 });
  await refuse(/describe the image/, { prompt: ' ', wait: false });
});

test('make a video: a placeholder, then the video in its place', async () => {
  const g = await video({ prompt: 'Waves roll in slowly', x: 10, y: 2000, w: 320, caption: 'Sea', first_frame: { item: pic2.id } });
  assert.deepEqual([g.status, g.seconds, g.resolution, g.aspect_ratio, g.audio], ['running', 4, '720p', '9:16', true]);   // the shape of its first frame
  assert.deepEqual([sent().duration, sent().generate_audio, sent().frame_images.map((f) => f.frame_type)], [4, true, ['first_frame']]);
  const job = (await t.get('')).jobs.find((j) => j.id === g.id);
  assert.deepEqual([job.job.x, job.job.y, job.job.w, job.job.caption], [10, 2000, 320, 'Sea']);
  await t.refused(400, /still being made/, 'DELETE', `/generations/${g.id}/placeholder`);
  const d = await done(g.id);
  assert.deepEqual([d.status, d.cost, d.width, d.on_board], ['ok', .5, 640, true]);
  const i = await t.item(d.item);
  assert.deepEqual([i.kind, i.x, i.y, i.w, i.caption], ['video', 10, 2000, 320, 'Sea']);
  assert.match(i.file, /^videos\/gen-[0-9a-f]{16}\.mp4$/);
  assert.deepEqual((await t.call('GET', i.url)).body, file('clip.mp4'));
  assert.deepEqual((await t.get('')).jobs ?? [], []);
});

test('each model gets references in its own way', async () => {
  const references = [{ item: pic.id }, { item: pic2.id }];
  const a = await video({ model: 'x-ai/grok-imagine-video-1.5', prompt: "@Image2's hat", resolution: '720p', references });
  assert.deepEqual([sent().prompt, sent().input_references.length, 'frame_images' in sent()], ["<IMAGE_1>'s hat", 2, false]);
  const b = await video({ prompt: '@Image1 runs', references }); assert.deepEqual([sent().prompt, b.seconds], ['Image 1 runs', 8]);
  for (const g of [a, b]) assert.equal((await done(g.id)).status, 'ok');
});

test('a video that fails leaves its placeholder until it’s dismissed', async () => {
  const g = await done((await video({ prompt: 'FAIL please' })).id);
  assert.deepEqual([g.status, g.error], ['failed', 'Generated video rejected by content moderation.']);
  assert.ok((await t.get('')).jobs.some((j) => j.id === g.id));
  await t.delete(`/generations/${g.id}/placeholder`);
  assert.deepEqual((await t.get('')).jobs ?? [], []);
  assert.ok((await t.get('/generations')).generations.some((x) => x.id === g.id));
  await t.refused(404, /no such generation/, 'DELETE', '/generations/nope/placeholder');
  await noVideo(/Prompt was flagged/, { prompt: 'REFUSE' }, 502);
});

test('a video that’s being made survives a restart and a rename, and lands on its board', async () => {
  const g = await video({ prompt: 'NEED12 long one' });
  await t.restart();
  await t.patch('', { name: 'renamed' }); await t.post('/api/boards', { name: 'meanwhile' });
  await wait(1200);
  assert.equal((await t.get('')).items.length, 0);
  await t.open('renamed');
  const d = await done(g.id); assert.deepEqual([d.status, d.on_board], ['ok', true]);
});

test('the key only goes to OpenRouter', async () => {
  const g = await done((await video({ prompt: 'ELSEWHERE' })).id);
  assert.equal(g.status, 'ok');   // asked for at OpenRouter's own address instead
  assert.deepEqual(strangers, []);
});

test('settings: keys are checked, kept to the user and never shown', async () => {
  const keyFile = path.join(t.config, 'filmothy', 'openrouter.key'), or = async () => (await t.get('/api/settings')).openrouter;
  assert.deepEqual((({ connected, from_env, hint }) => [connected, from_env, hint])(await or()), [true, true, '…tkey']);
  await t.refused(400, /didn't accept that key/, 'PUT', '/api/settings/openrouter', { key: 'wrong' });
  await t.refused(400, /paste your/, 'PUT', '/api/settings/openrouter', { key: ' ' });
  assert.ok(!fs.existsSync(keyFile));
  const s = await t.put('/api/settings/openrouter', { key: ` ${KEY}\n` });
  assert.deepEqual([s.openrouter.from_env, s.openrouter.file_managed, fs.readFileSync(keyFile, 'utf8').trim()], [false, true, KEY]);
  if (process.platform !== 'win32') assert.equal(fs.statSync(keyFile).mode & 0o777, 0o600);
  assert.ok(!JSON.stringify(s).includes(KEY) && !fs.readFileSync(path.join(t.config, 'filmothy', 'config.json'), 'utf8').includes(KEY));
  const own = path.join(t.tmp, 'my.key'); fs.writeFileSync(own, '\n' + KEY + '\n');
  assert.equal((await t.put('/api/settings/openrouter', { file: own })).openrouter.file_managed, false);
  assert.ok(!fs.existsSync(keyFile));
  await t.refused(400, /file not found/, 'PUT', '/api/settings/openrouter', { file: own + '.nope' });
  await t.delete('/api/settings/openrouter');
  assert.ok(fs.existsSync(own));
});

test('over MCP: an aspect ratio the model hasn’t is refused, a character’s sheet does without', async () => {
  const model = 'google/gemini-3.1-flash-image', images = [{ prompt: 'a harbour' }], before = t.openrouter.asked.length;
  await image({ prompt: 'the model used last' });
  await t.mcpRefused(/doesn't make 21:9: it has 1:1/, 'generate_image', { images, aspect_ratio: '21:9' });
  await t.mcpRefused(/chooses the aspect ratio itself/, 'generate_image', { images, aspect_ratio: '1:1', model: 'a/flat' });
  assert.equal(t.openrouter.asked.length, before + 1);
  const who = t.number(await t.mcp('create_character', { name: 'Bo', random: true }));
  assert.match(await t.mcp('generate_image', { character: who, model }), /image done/);
  assert.equal(sent().aspect_ratio, undefined);
});
