// Runs the board in folders of its own: never the real boards, settings or key.
const { spawn, spawnSync } = require('child_process'), fs = require('fs'), path = require('path');
const ROOT = path.resolve(__dirname, '../..');
// `cargo test` sets FILMOTHY_BIN to the one it has built.
const BIN = process.env.FILMOTHY_BIN || path.join(ROOT, 'target/debug/filmothy' + (process.platform === 'win32' ? '.exe' : ''));

exports.BIN = BIN;
exports.build = () => {
  if (process.env.FILMOTHY_BIN) return BIN;
  const r = spawnSync('cargo', ['build', '--quiet'], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit'] });
  if (r.status !== 0) throw Error('the board doesn’t build');
  return BIN;
};

exports.envFor = ({ config, openrouter, key, pollMs = 700, patienceMs = 50000 }) => {
  const env = { ...process.env, XDG_CONFIG_HOME: config, OPENROUTER_BASE_URL: openrouter, OPENROUTER_API_KEY: key || '', FILMOTHY_POLL_MS: String(pollMs) };
  env.FILMOTHY_PATIENCE_MS = String(patienceMs);
  // Only Linux uses XDG_CONFIG_HOME.
  if (process.platform !== 'linux') Object.assign(env, { HOME: config, USERPROFILE: config, APPDATA: config, LOCALAPPDATA: config });
  delete env.FILMOTHY_LIBRARY;
  return env;
};

/// Port 0, as one picked here first could be taken by another test's server before this one has it.
exports.serve = async ({ bin = BIN, library, log, port = 0, args = [], ...env }) => {
  for (const d of [library, env.config]) fs.mkdirSync(d, { recursive: true });
  const p = spawn(bin, ['--no-open', '--port', port, '--library', library, ...args], { env: exports.envFor(env), stdio: ['ignore', 'ignore', 'pipe'] });
  const gone = new Promise((r) => p.on('exit', r));
  const base = await new Promise((started, failed) => {
    let said = '';
    const late = setTimeout(() => { p.kill('SIGKILL'); failed(Error(`the board didn’t start in 20 s: ${said}`)); }, 20000);
    p.stderr.on('data', (d) => {
      if (log) fs.appendFileSync(log, d);
      said = (said + d).slice(-4000);
      const at = /running at (http:\/\/\S+)\s/.exec(said);
      if (at) { clearTimeout(late); started(at[1]); }
    });
    gone.then(() => { clearTimeout(late); failed(Error(`the board didn’t start: ${said}`)); });
  });
  return { process: p, port: +new URL(base).port, base, stop: () => { p.kill(); return gone; } };
};
