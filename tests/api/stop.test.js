const { test } = require('node:test'), fs = require('fs');
const { assert, setup, file, wait } = require('./helpers');

const t = setup({ name: 'stop' });
const LINUX = process.platform === 'linux';

function childrenOf(pid) {
  const parent = (p) => {
    try { const s = fs.readFileSync(`/proc/${p}/stat`, 'utf8'); return +s.slice(s.lastIndexOf(')') + 2).split(' ')[1]; } catch { return null; }
  };
  return fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p) && parent(p) === pid);
}

test('Ctrl+C while a long export runs: it stops at once, and its ffmpegs with it', { skip: !LINUX && 'reads /proc' }, async () => {
  const still = (await t.upload(file('still.jpg'), 'name=still.jpg&x=0&y=0')).id;
  const ops = [{ op: 'add_clip', item: still, track: 'V1', start: 0, duration: 300 }];
  const { id } = await t.post('/api/timelines', { name: 'long', size: '1920x1080', fps: 30, ops });
  let render = await t.post(`/api/timelines/${id}/render`, {});
  for (let i = 0; i < 100 && !render.progress; i++) { await wait(100); render = await t.get('/api/renders/' + render.id); }
  const ffmpegs = childrenOf(t.server.process.pid);
  assert.ok(ffmpegs.length && render.status === 'running', `the export is running: ${JSON.stringify(render)}`);
  const from = Date.now(), gone = new Promise((done) => t.server.process.on('exit', done));
  t.server.process.kill('SIGINT');
  const stopped = await Promise.race([gone.then(() => true), wait(10000).then(() => false)]), took = Date.now() - from;
  if (!stopped) t.server.process.kill('SIGKILL');
  assert.ok(stopped && took < 2000, `it took ${took} ms`);
  await wait(500);
  assert.deepEqual(ffmpegs.filter((p) => fs.existsSync('/proc/' + p)), []);
  assert.deepEqual(fs.readdirSync(t.library, { recursive: true }).filter((f) => /\.part\b/.test(f)), [], 'nothing half made is left');
});
