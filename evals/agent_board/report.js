// Compares runs of evals/agent_board/run.js: node evals/agent_board/report.js <out> <label>[,<label>…] <label>[,…] [--json <file>]
// Each group of labels is a column; a job is compared only where every column has it (task, size and model).
const fs = require('fs'), path = require('path');

const args = process.argv.slice(2), at = args.indexOf('--json'), json = at >= 0 && args.splice(at, 2)[1];
const [out, ...groups] = args;
const columns = groups.map((g) => g.split(',').flatMap((l) => fs.readFileSync(path.join(out, `${l}.jsonl`), 'utf8').trim().split('\n').map(JSON.parse)));
const job = (r) => `${r.task}|${r.size}|${r.model}`;
const shared = columns.map((rows) => new Set(rows.map(job))).reduce((a, b) => new Set([...a].filter((k) => b.has(k))));
const kept = columns.map((rows) => rows.filter((r) => shared.has(job(r))));

const mean = (rows, f) => rows.reduce((n, r) => n + (f(r) || 0), 0) / (rows.length || 1);
/// Wilson's interval for a share, 95%.
function interval(k, n) {
  if (!n) return [0, 0];
  const z = 1.96, p = k / n, d = 1 + z * z / n, mid = (p + z * z / (2 * n)) / d, by = (z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))) / d;
  return [mid - by, mid + by];
}
function sum(rows) {
  const passed = rows.filter((r) => r.passed).length;
  return {
    jobs: rows.length, passed, share: passed / (rows.length || 1), interval: interval(passed, rows.length), calls: mean(rows, (r) => r.calls.length),
    turns: mean(rows, (r) => r.turns), read: mean(rows, (r) => r.tokens_in), context: mean(rows, (r) => r.context), first: mean(rows, (r) => r.first),
    written: mean(rows, (r) => r.tokens_out), usd: mean(rows, (r) => r.usd), seconds: mean(rows, (r) => r.seconds),
    refused: mean(rows, (r) => r.calls.filter((c) => c.error).length), cut: rows.filter((r) => r.calls.some((c) => c.cut)).length,
  };
}

const by = (what, of) => {
  const names = [...new Set(kept[0].map(of))];
  return names.map((name) => ({ [what]: name, columns: kept.map((rows) => sum(rows.filter((r) => of(r) === name))) }));
};
const result = { groups, all: kept.map(sum), before_could: kept.map((rows) => sum(rows.filter((r) => !r.lacked))), size: by('size', (r) => r.size),
  model: by('model', (r) => r.model), kind: by('kind', (r) => r.kind), task: by('task', (r) => r.task), task_size: by('job', (r) => `${r.task}|${r.size}`) };
if (json) fs.writeFileSync(json, JSON.stringify(result));

const cell = (s) => `${s.passed}/${s.jobs}`.padStart(8) + s.calls.toFixed(1).padStart(7) + `${(s.read / 1000).toFixed(0)}k`.padStart(6)
  + `${(s.context / 1000).toFixed(0)}k`.padStart(5) + `$${s.usd.toFixed(3)}`.padStart(8) + s.seconds.toFixed(0).padStart(4) + 's';
const line = (name, cols) => console.log(String(name).padEnd(30) + cols.map(cell).join('  |'));
console.log(''.padEnd(30) + groups.map((g) => `${g.slice(0, 20)}: passed, calls, read, context, cost, time`.padEnd(41)).join(''));
line('all', result.all);
line('what both could do', result.before_could);
for (const part of ['size', 'model', 'kind', 'task']) { console.log(`by ${part}`); for (const r of result[part]) line(`  ${r[part]}`, r.columns); }
for (const [n, rows] of kept.entries()) for (const r of rows.filter((x) => !x.passed)) {
  console.log(`failed in ${groups[n].slice(0, 20)}: ${r.size} ${r.model} ${r.task}: ${r.wrong.join('; ')}${r.failed ? ` (${r.failed.slice(0, 120)})` : ''}`);
}
