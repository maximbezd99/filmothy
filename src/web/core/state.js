// What more than one part of the page reads and changes. `all`, `items`, `nodes` and `view`
// are never replaced, only changed.

export const state = {
  board: null,                  // the board that's shown: { id, name, path, pages, tags, zones, styles, jobs, rev }
  boardId: null,                // its id; it stays when the board is left, for what's still being saved then
  boardRev: 0,                  // the revision `all` is at
  currentPage: null,            // id of the page that's shown
  all: new Map(),               // id -> item, on every page
  items: new Map(),             // id -> item, on the current page
  nodes: new Map(),             // id -> element, only for the items that need one
  view: { x: 0, y: 0, s: 1 },   // board point (0, 0) is at (x, y) in the viewport, at scale s
  moving: false,                // the board moves or zooms, or did a moment ago
  moveDue: false,               // the next frame moves the board, and draws it
  vpRect: null,                 // the viewport's place in the window: measuring it each time forces a layout
  selectedId: null,
  hovered: null,                // the item that's pointed at
  pinched: null,                // the item a Safari pinch started on
  editing: null,                // the element whose text is being edited
  drag: null,                   // what the pointer does: { type: 'pan' | 'pinch' | 'move' | 'resize', ... }
  spaceHeld: false,             // Space is down: the pointer pans and zooms
  lastPointer: null,            // the pointer's last place, in board coordinates
  locked: false,                // view only: nothing can be changed
};

export const onPage = (it) => !state.board?.pages?.length || (it.page || state.board.pages[0].id) === state.currentPage;

// The generate panel's choices, and the OpenRouter settings as last heard.
export const gen = {
  mode: 'image',      // or 'video'
  kept: {},           // model and aspect of the other mode
  models: null,       // [{ id, name, description, aspect_ratios, created }]
  videoModels: null,  // the same, for videos
  model: null,        // its id
  aspect: null,       // '16:9'
  resolution: null,   // for videos: '720p'
  duration: null,     // for videos: seconds
  audio: null,        // for videos: with sound
  frameKey: null,     // the start frame the video's shape was matched to
  refs: [],           // attached images: [{ item, same, thumb, label, role }]
  at: null,           // where the next one goes (board coordinates), or null: the middle of the view
  settings: null,     // { openrouter: { connected, hint, from_env, file, file_managed, file_error }, model, aspect_ratio }
};

// For the browser tests: every item and zone near the screen gets an element.
export const testing = { allElements: false };
