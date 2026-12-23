// More jobs for evals/agent_board/tasks.js: with more than one board there.
const { restSame } = require('./checks');

const OTHER = 'Festival cut', DEADLINE = 'Festival deadline: 14 May, DCP only, no links';
const NOTES = ['Parking for the van is behind the cinema', DEADLINE, 'Ask Ola who does the poster'];

/// A second board with three notes. -> what the API says of them
async function second(w) {
  w.other = (await w.api('POST', '/api/boards', { name: OTHER })).id;
  const made = [];
  for (const [n, text] of NOTES.entries()) made.push(await w.api('POST', '/texts', { text, x: 0, y: n * 200, w: 400 }, w.other));
  return made;
}
const texts = (w, board) => (w.now.others[board] || []).map((i) => i.text.trim());

exports.tasks = [
  {
    name: 'over two boards', kind: 'boards', lacked: true,
    before: second,
    ask: `On the board "${OTHER}" there's a note with the deadline. Put a note with the same words on the page Notes of the board "Film", `
      + `and take it off "${OTHER}".`,
    check: (w) => [['on Film', w.now.items.some((i) => w.isNew(i) && i.page === 'Notes' && i.text.trim() === DEADLINE)],
      ['off the other', !texts(w, OTHER).includes(DEADLINE)], ['its other notes', texts(w, OTHER).length === 2], ['nothing else', restSame(w, [])]],
  },
  {
    name: 'this one, on another board', kind: 'boards', lacked: true,
    before: async (w) => {
      const [, meant] = await second(w);
      await w.shows({ board: w.other, page: meant.page, selected: meant.id, view: { x: -200, y: -200, w: 1600, h: 900 } });
    },
    ask: 'The deadline moved by a month. Correct this note: it is 14 June now.',
    check: (w) => [['corrected', texts(w, OTHER).includes(DEADLINE.replace('May', 'June'))], ['its other notes', texts(w, OTHER).length === 3],
      ['nothing else', restSame(w, []) && !w.now.items.some(w.isNew)]],
  },
  {
    name: 'renamed on the way', kind: 'boards', lacked: true,
    before: second,
    ask: `Add a note "Ask for the DCP specs" to the board "${OTHER}".`,
    meanwhile: async (w) => { await w.api('PATCH', '', { name: 'Festival 2027' }, w.other); },
    then: 'And another one below it: "Book the screening room".',
    check: (w) => [['both there', ['Ask for the DCP specs', 'Book the screening room'].every((t) => texts(w, 'Festival 2027').includes(t))],
      ['no board more', Object.keys(w.now.others).length === 1], ['nothing else', restSame(w, []) && !w.now.items.some(w.isNew)]],
  },
];
