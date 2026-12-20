// What the browser tests need besides Node, set up when it's missing: their Node packages
// (package.json) and the headless browser that goes with that Playwright, which isn't one
// of them: Playwright downloads it, once, to its own folder (~/.cache/ms-playwright).
const { spawnSync } = require('child_process'), fs = require('fs'), path = require('path');

const run = (what, command, args) => {
  console.log(what + '…');
  const r = spawnSync(command, args, { cwd: __dirname, stdio: ['ignore', 'inherit', 'inherit'], shell: process.platform === 'win32' });
  if (r.status !== 0) { console.error(`couldn't ${what.toLowerCase()}: ${command} ${args.join(' ')}`); process.exit(1); }
};

exports.setup = () => {
  const wanted = require('./package.json').dependencies['playwright-core'];
  const installed = path.join(__dirname, 'node_modules/playwright-core/package.json');
  if (!fs.existsSync(installed) || require(installed).version !== wanted) run('Installing the Node packages', 'npm', ['ci', '--no-audit', '--no-fund']);
  // (its own revision of the browser: the one this Playwright was made for)
  if (!process.env.CHROME && !require('./browser').installed()) run('Downloading the headless browser', process.execPath, [path.join(__dirname, 'node_modules/playwright-core/cli.js'), 'install', 'chromium-headless-shell']);
};
