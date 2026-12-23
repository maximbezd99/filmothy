// Gets what the browser tests need when it's missing: their Node packages (package.json), and the
// headless browser made for that Playwright, which Playwright keeps in a folder of its own.
const { spawnSync } = require('child_process'), fs = require('fs'), path = require('path');

const PLAYWRIGHT = path.join(__dirname, 'node_modules/playwright-core');

function run(what, command, args) {
  console.log(what + '…');
  const options = { cwd: __dirname, stdio: ['ignore', 'inherit', 'inherit'], shell: process.platform === 'win32' };
  if (spawnSync(command, args, options).status === 0) return;
  console.error(`couldn't ${what.toLowerCase()}: ${command} ${args.join(' ')}`);
  process.exit(1);
}

exports.setup = () => {
  const wanted = require('./package.json').dependencies['playwright-core'];
  const installed = path.join(PLAYWRIGHT, 'package.json');
  if (!fs.existsSync(installed) || require(installed).version !== wanted) {
    run('Installing the Node packages', 'npm', ['ci', '--no-audit', '--no-fund']);
  }
  if (!process.env.CHROME && !require('./browser').installed()) {
    run('Downloading the headless browser', process.execPath, [path.join(PLAYWRIGHT, 'cli.js'), 'install', 'chromium-headless-shell']);
  }
};
