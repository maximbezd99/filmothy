// How long tools take to answer on boards of different sizes: node benches/answers/answers.js [S,XL]
// How much they say is held to its limits by tests/api/answers.test.js.
const { answers } = require('../../tests/lib/answers'), board = require('../../tests/lib/board');

const MAX_MS = 1500;

(async () => {
  board.build();
  const sizes = (process.argv[2] || 'S,XL').split(','), rows = [];
  for (const size of sizes) rows.push(...(await answers(size)).rows.map((r) => ({ size, ...r })));
  console.log('characters (ms)'.padEnd(72) + sizes.map((s) => s.padStart(18)).join(''));
  for (const what of new Set(rows.map((r) => r.what))) {
    const cells = sizes.map((s) => rows.find((r) => r.size === s && r.what === what)).map((r) => `${r.chars} (${r.ms})`.padStart(18));
    console.log(what.slice(0, 70).padEnd(72) + cells.join(''));
  }
  const slow = rows.filter((r) => r.most && r.ms > MAX_MS);
  for (const r of slow) console.log(`SLOW ${r.size}: ${r.what} took ${r.ms} ms, over ${MAX_MS}`);
  process.exit(slow.length ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
