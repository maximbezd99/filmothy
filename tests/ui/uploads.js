// Adding a large file from the computer, through a proxy that refuses large requests and a line that breaks.
const fs = require('fs'), http = require('http'), path = require('path');
const { BASE, api, boardUrl, errors, newPage, ok, openBoard, run } = require('./browser');

const FILES = path.join(__dirname, '../files'), AT_MOST = 10e6, SIZE = 30e6;
const way = { requests: 0, refused: 0, losePart: 0, loseAnswer: 0 };
const proxy = http.createServer((req, res) => {
  const sent = req.method === 'POST' && /\/images\?/.test(req.url);
  if (sent && +req.headers['content-length'] > AT_MOST) { way.refused++; return res.writeHead(413).end('<h1>413</h1>'); }
  if (sent) way.requests++;
  if (sent && way.requests === way.losePart) return req.once('data', () => req.socket.destroy());
  const up = http.request(BASE + req.url, { method: req.method, headers: req.headers }, (r) => {
    if (sent && way.requests === way.loseAnswer) { r.resume(); return r.on('end', () => req.socket.destroy()); }
    res.writeHead(r.statusCode, r.headers); r.pipe(res);
  });
  up.on('error', () => res.destroy()); res.on('close', () => up.destroy());
  req.pipe(up);
});

// A real video, made large by a box that players skip.
function large(name, size) {
  const clip = fs.readFileSync(path.join(FILES, 'clip.mp4')), spare = Buffer.alloc(size - clip.length, 7);
  spare.writeUInt32BE(spare.length, 0); spare.write('free', 4);
  const at = path.join(process.env.OUT, name);
  fs.writeFileSync(at, Buffer.concat([clip, spare]));
  return at;
}
const videos = async (id) => (await api('GET', `/api/boards/${id}/items?kind=video`)).items;

run(async () => {
  const { id } = await api('POST', '/api/boards', { name: 'uploads' }), other = (await api('POST', '/api/boards', { name: 'other' })).id;
  await new Promise((ready) => proxy.listen(0, '127.0.0.1', ready));
  const page = await newPage(), at = `http://127.0.0.1:${proxy.address().port}`;
  await openBoard(page, `${at}/#${id}`);
  await page.waitForFunction(() => filmothy.board?.name === 'uploads');
  await page.evaluate(() => {
    window.said = [];
    new MutationObserver(() => window.said.push(document.querySelector('#toast').textContent)).observe(document.querySelector('#toast'), { childList: true });
  });

  Object.assign(way, { losePart: 2, loseAnswer: 5 });   // the first try of the second part, and what's said to the last one
  const film = large('film.mp4', SIZE);
  await page.setInputFiles('#file-input', film);
  await page.waitForFunction(() => [...filmothy.all.values()].some((i) => i.kind === 'video'), null, { timeout: 30e3 });
  const [it, ...more] = await videos(id);
  ok('it’s on the board, once', it && !more.length);
  const there = Buffer.from(await (await fetch(BASE + it.url)).arrayBuffer().catch(() => new ArrayBuffer(0)));
  ok('and whole', there.equals(fs.readFileSync(film)), there.length);
  ok('no request was too large; those that broke were sent again', way.refused === 0 && way.requests === 6, way);
  ok('it said how far it was', await page.evaluate(() => window.said.some((s) => /film\.mp4…? ?\d+%/.test(s))), await page.evaluate(() => window.said));

  await page.setInputFiles('#file-input', large('huge.mp4', 201 * 1024 * 1024));
  await page.waitForFunction(() => /too large: 200 MB at most/.test(document.querySelector('#toast').textContent), null, { timeout: 30e3 });
  ok('more than the server takes: it says how much that is', true);

  Object.assign(way, { requests: 0, losePart: 0, loseAnswer: 0 });
  await page.setInputFiles('#file-input', [large('one.mp4', 20e6), large('two.mp4', 20e6)]);
  await page.evaluate((to) => { location.hash = to; }, other);
  await page.waitForFunction(() => filmothy.board?.name === 'other');
  for (let n = 0; n < 100 && (await videos(id)).length < 3; n++) await page.waitForTimeout(100);
  ok('shown another board meanwhile: they go to the one they were dropped on',
    (await videos(id)).length === 3 && !(await videos(other)).length && await page.evaluate(() => filmothy.all.size) === 0);
  proxy.close(); proxy.closeAllConnections?.();
  for (const name of ['film', 'huge', 'one', 'two']) fs.rmSync(path.join(process.env.OUT, name + '.mp4'));
  ok('no errors', !errors.length, errors);
});
