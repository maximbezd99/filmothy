// What the browser tests share: a browser, pages on the board, the board's API, and noting checks.
const { chromium } = require('playwright-core');
const fs = require('fs'), os = require('os'), path = require('path');

const BASE = process.env.BASE;
const FILES = path.join(__dirname, '../files');
const PHONE = { viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true };

// WebGPU is done by the processor: the tests also run where there's no graphics card.
const ARGS = [
  '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-webgpu-adapter=swiftshader',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader',
];
const EXECUTABLES = ['chrome-headless-shell', 'headless_shell', 'chrome-headless-shell.exe', 'headless_shell.exe'];

function playwrightFolder() {
  if (process.env.PLAYWRIGHT_BROWSERS_PATH) return process.env.PLAYWRIGHT_BROWSERS_PATH;
  const caches = { darwin: 'Library/Caches', win32: 'AppData/Local' }[process.platform] || '.cache';
  return path.join(os.homedir(), caches, 'ms-playwright');
}

// $CHROME, or else the headless one this Playwright was made for (setup.js downloads it).
function findChrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const { browsers } = JSON.parse(fs.readFileSync(path.join(__dirname, 'node_modules/playwright-core/browsers.json')));
  const { revision } = browsers.find((b) => b.name === 'chromium-headless-shell');
  const folder = path.join(playwrightFolder(), 'chromium_headless_shell-' + revision);
  const builds = fs.existsSync(folder) ? fs.readdirSync(folder) : [];
  return builds.flatMap((build) => EXECUTABLES.map((name) => path.join(folder, build, name))).find((file) => fs.existsSync(file));
}
const installed = () => !!findChrome();

// With ELEMENTS=1, all items near the screen have an element, not only the ones in use:
// most tests look at items through their elements.
const giveAllElements = () => document.addEventListener('DOMContentLoaded', () => { filmothy.testing.allElements = true; });

// Taking a picture sometimes hangs with this kind of WebGPU, though the page goes on. They're for people to look at: go on without.
function withPatientScreenshots(page) {
  const screenshot = page.screenshot.bind(page);
  page.screenshot = (options) => screenshot({ ...options, timeout: 4000 }).catch(() => {
    console.log('note no picture', path.basename(options?.path || ''));
    return Buffer.alloc(0);
  });
  return page;
}

async function launch() {
  const browser = await chromium.launch({ executablePath: findChrome(), args: ARGS });
  const newContext = browser.newContext.bind(browser);
  browser.newContext = async (options) => {
    const context = await newContext(options), newPage = context.newPage.bind(context);
    if (process.env.ELEMENTS) await context.addInitScript(giveAllElements);
    context.newPage = async () => withPatientScreenshots(await newPage());
    return context;
  };
  return browser;
}

let browser;
const errors = [];   // of every page newPage made

// A page in a context of its own.
async function newPage(options, timeout = 8000) {
  browser ??= launch();
  const context = await (await browser).newContext(options), page = await context.newPage();
  page.setDefaultTimeout(timeout);
  page.on('pageerror', (e) => errors.push(e.message));
  return page;
}

async function openBoard(page, url = boardUrl()) {
  await page.goto(url);
  await page.evaluate(() => filmothy.scriptsReady);
}

const shot = (page, name) => page.screenshot({ path: path.join(process.env.OUT, name + '.png') });

const itemSelector = (id) => `.item[data-id="${id}"]`;

// `view`: any of { x, y, s }.
const setView = (page, view) => page.evaluate((v) => { Object.assign(filmothy.view, v); filmothy.applyView(); }, view);

// How many items in view neither the graphics card nor an element shows.
const countMissing = (page) => page.evaluate(() => {
  const { view, vpRect, items, nodes, boxes, scene, inside } = filmothy;
  const screen = {
    x0: -view.x / view.s, y0: -view.y / view.s,
    x1: (vpRect.width - view.x) / view.s, y1: (vpRect.height - view.y) / view.s,
  };
  const hasElement = (id) => nodes.has(id) && !nodes.get(id).classList.contains('card');
  return [...items.keys()].filter((id) => inside(boxes.get(id), screen) && !hasElement(id) && !scene.drawn.has(id)).length;
});

// Waits till the view is at rest and the graphics card has all its pictures.
const waitTillStill = (page) => page.waitForFunction(() => {
  const { making, todo } = filmothy.scene.stats();
  return !making && !todo && !filmothy.moving;
}, null, { timeout: 45000 });

async function centerOf(page, selector) {
  const box = await (await page.$(selector)).boundingBox();
  return [box.x + box.width / 2, box.y + box.height / 2];
}

async function drag(page, from, to, steps) {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...to, { steps });
  await page.mouse.up();
}

// -> touch(type, points), with a CDP session of the page: Playwright itself only taps.
const touchWith = (session) => (type, points) =>
  session.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// The board the test is on, by its id: the one it made last, or the large one it was given.
let board = process.env.BOARD;
const boardUrl = (id = board) => `${BASE}/#${id}`;
// `path`: '/items', or '' for the board itself.
const on = (path) => `/api/boards/${board}${path}`;
const OF_NO_BOARD = /^\/(api|files|trash\/|mcp|openapi)/;

const request = (method, url, body) => fetch(BASE + (OF_NO_BOARD.test(url) ? url : on(url)),
  { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) });
const api = async (method, url, body) => {
  const answer = await (await request(method, url, body)).json();
  if (method === 'POST' && url === '/api/boards') board = answer.id;
  return answer;
};

const readFile = (name) => fs.readFileSync(path.join(FILES, name));

// Adds a file to the board, one of tests/files unless there are `bytes`. `query`: where, and what else /images takes.
async function upload(name, query = {}, bytes = readFile(name)) {
  const response = await fetch(`${BASE}${on('/images')}?${new URLSearchParams({ name, ...query })}`, { method: 'POST', body: bytes });
  return response.json();
}

// The item, once the server has taken its still (4 s at most).
async function itemWithStill(id) {
  let item = {};
  for (let i = 0; i < 40 && !item.poster; i++) {
    await wait(100);
    item = await api('GET', '/items/' + id);
  }
  return item;
}

const NEED_NO_BOARD = ['list_boards', 'create_board', 'get_user_screen', 'list_models'];

async function callTool(name, given = {}) {
  const args = NEED_NO_BOARD.includes(name) ? given : { board, ...given };
  const response = await fetch(BASE + '/mcp', {
    method: 'POST',
    headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }),
  });
  return response.json();
}

// What an MCP tool says, or { error }.
async function mcp(name, args) {
  const { result, error } = await callTool(name, args);
  if (!result) return { error: error.message };
  const { text } = result.content[0];
  return result.isError ? { error: text } : text;
}

// What a list of edits did, or { error }.
const edit = (...ops) => mcp('edit_board', { ops });

const ok = (name, passed, detail = '') =>
  console.log(passed ? 'ok  ' : 'FAIL', name, typeof detail === 'string' ? detail : JSON.stringify(detail));

function run(suite) {
  suite().then(() => process.exit(0), (e) => {
    console.log('CRASH', e.stack.slice(0, 700));
    process.exit(1);
  });
}

module.exports = {
  BASE, FILES, PHONE, boardUrl, on, chromium: { launch }, installed, errors, newPage, openBoard, shot, itemSelector, setView, countMissing, waitTillStill,
  centerOf, drag, touchWith, wait, request, api, readFile, upload, itemWithStill, callTool, mcp, edit, ok, run,
};
