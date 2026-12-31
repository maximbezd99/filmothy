// Runs the board's browser tests: node run.js [names...]. The measurements in benches/browser/ run only by name.
require('./setup').setup();
const { spawn } = require('child_process'); const fs = require('fs'), os = require('os'), path = require('path');
const { build, serve: startBoard } = require('../lib/board'), openrouter = require('../lib/openrouter');
const OUT = path.join(__dirname, 'out');

const LARGE = { large: true }, ELEMENTS = { env: { ELEMENTS: '1' } };
const SUITES = {
  'generate-video': ELEMENTS, 'two-pages': ELEMENTS, references: ELEMENTS, 'board-pages': ELEMENTS, 'sign-in': ELEMENTS,
  character: {}, 'character-sheet': {}, making: {}, 'same-name': {}, trash: ELEMENTS, account: {}, uploads: {},
  'video-scrub': ELEMENTS, 'video-loading': { ...ELEMENTS, limit: 150e3 }, 'video-edit': ELEMENTS, 'timeline-tracks': ELEMENTS, 'timeline-select': ELEMENTS,
  'timeline-play': ELEMENTS, 'timeline-live': ELEMENTS, 'timeline-net': ELEMENTS,
  'timeline-sync': { ...ELEMENTS, limit: 120e3 },
  agent: ELEMENTS, boards: ELEMENTS, fullscreen: ELEMENTS, 'drawn-nearby': ELEMENTS, players: ELEMENTS, zones: ELEMENTS, search: ELEMENTS,
  'webgpu-mouse': { ...LARGE, file: 'webgpu', arg: 'mouse' }, 'webgpu-look': { ...LARGE, file: 'webgpu', arg: 'look' },
  'webgpu-touch': { ...LARGE, file: 'webgpu', arg: 'touch' }, 'webgpu-zones': { ...LARGE, file: 'webgpu', arg: 'zones' },
  'webgpu-http': { file: 'webgpu', arg: 'http' },
  phone: { ...LARGE, ...ELEMENTS },
};
const BENCHES = { 'phone-memory': { ...LARGE, dir: '../../benches/browser' }, 'phone-motion': { ...LARGE, ...ELEMENTS, dir: '../../benches/browser' } };
const ALL = { ...SUITES, ...BENCHES };
// These measure motion: a few at a time, after the others.
const TIMED = [
  'webgpu-mouse', 'webgpu-look', 'webgpu-touch', 'webgpu-zones', 'phone', ...Object.keys(BENCHES),
  'timeline-play', 'timeline-live', 'timeline-net', 'timeline-sync'
];
const LIMIT = 90e3;   // ms, unless a test has its own

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const running = new Set();
function start(cmd, args, o) { const p = spawn(cmd, args, o); running.add(p); p.on('exit', () => running.delete(p)); return p; }

(async () => {
  const asked = process.argv.slice(2), names = asked.length ? asked : Object.keys(SUITES);
  for (const n of names) if (!ALL[n]) { console.error(`No test "${n}". There are: ${Object.keys(ALL).join(', ')}`); process.exit(2); }
  // Everything in its own folder: never the real boards, settings or key.
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'filmothy-ui-')), bin = path.join(tmp, 'filmothy');
  fs.copyFileSync(build(), bin);
  fs.rmSync(OUT, { recursive: true, force: true }); fs.mkdirSync(OUT);
  const tidy = () => { for (const p of running) p.kill('SIGKILL'); fs.rmSync(tmp, { recursive: true, force: true }); };
  process.on('SIGINT', () => { tidy(); process.exit(130); });

  const or = await openrouter.start({ log: path.join(OUT, 'mock.log') });
  const serve = async (name, library) => {
    const config = path.join(tmp, name, 'config');
    const b = await startBoard({
      bin, library, config, openrouter: or.base,
      key: name === 'sign-in' ? '' : openrouter.KEY, log: path.join(OUT, name + '.server.log')
    });
    running.add(b.process); b.process.on('exit', () => running.delete(b.process));
    return { ...b, config };
  };

  const large = path.join(tmp, 'large');
  if (names.some((n) => ALL[n].large)) {
    const s = await serve('seed', large); await require('./seed').seed(s.base);
    await s.stop();
  }

  let failed = 0, passed = 0;
  async function run(name) {
    const t = ALL[name], library = path.join(tmp, name, 'library'), out = path.join(OUT, name); fs.mkdirSync(out);
    if (t.large) fs.cpSync(large, library, { recursive: true });
    const s = await serve(name, library);
    const lan = Object.values(os.networkInterfaces()).flat().find((i) => !i.internal && i.family === 'IPv4')?.address;
    if (t.arg === 'http' && !lan) { console.log(`- ${name}: skipped, no network address to open`); s.stop(); return; }
    const env = {
      ...process.env, BASE: s.base, PORT: s.port, AUTH: or.base,
      BOARD: t.large ? fs.readFileSync(path.join(library, 'large', '.filmothy-id'), 'utf8').trim() : '',
      LIBRARY: library, CONFIG: s.config, OUT: out, LAN: `http://${lan}:${s.port}`, ...t.env
    };
    const at = Date.now(), p = start(process.execPath, [path.join(__dirname, t.dir || '', (t.file || name) + '.js'), ...(t.arg ? [t.arg] : [])], { env });
    let said = '', late = false; for (const o of [p.stdout, p.stderr]) o.on('data', (d) => { said += d; });
    const timer = setTimeout(() => { late = true; p.kill('SIGKILL'); }, t.limit || LIMIT);
    const code = await new Promise((r) => p.on('close', r)); clearTimeout(timer); s.stop();
    fs.writeFileSync(path.join(OUT, name + '.txt'), said);
    const lines = said.split('\n'), good = lines.filter((l) => l.startsWith('ok ')).length, bad = lines.filter((l) => /^(FAIL|CRASH)/.test(l));
    if (late) bad.push(`took longer than ${(t.limit || LIMIT) / 1000} s`);
    else if (code && !bad.length) bad.push('ended with ' + code + ': ' + said.slice(-600));
    else if (!good) bad.push('checked nothing');
    passed += good; failed += bad.length;
    console.log(`${bad.length ? '✗' : '✓'} ${name}: ${good} ok, ${Math.round((Date.now() - at) / 1000)} s`);
    for (const b of bad) console.log('    ' + b.slice(0, 600));
  }
  const pool = async (list, n) => { list = [...list]; await Promise.all([...Array(n)].map(async () => { while (list.length) await run(list.shift()); })); };
  const many = Math.max(1, Math.floor(os.cpus().length / 2));
  try {
    await pool(names.filter((n) => !TIMED.includes(n)), Math.min(10, many));
    await pool(names.filter((n) => TIMED.includes(n)), Math.max(1, Math.min(3, Math.floor(many / 2))));
  } finally { tidy(); }
  console.log(failed ? `\n${failed} failed, ${passed} ok. What each said is in ${path.relative(process.cwd(), OUT) || '.'}` : `\nAll ${passed} ok.`);
  process.exit(failed ? 1 : 0);
})().catch((e) => { for (const p of running) p.kill('SIGKILL'); console.error(e); process.exit(1); });
