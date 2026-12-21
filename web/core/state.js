// What the page shows and what the user is doing: the state its parts share. Everything
// that more than one part reads and changes is here, and nowhere else; a part's own
// workings stay in that part. (Each field says who changes it.)
//
// The maps and the view are never replaced, only changed.

export const state = {
  home: '',            // the user's home folder, to show paths short (home/home.js, main.js)
  board: null,         // the open board: { path, name, pages, tags, zones, jobs, rev } (board/open.js, board/sync.js, home/home.js)
  boardRev: 0,         // the revision `all` is at (board/open.js, board/sync.js)
  currentPage: null,   // id of the page that's shown (board/open.js, board/sync.js)
  all: new Map(),      // id -> item, on every page (board/open.js, board/sync.js, board/edit.js, board/draw.js)
  items: new Map(),    // id -> item, on the current page (board/draw.js, board/open.js)
  nodes: new Map(),    // id -> element, only for the items that need one (board/draw.js)
  view: { x: 0, y: 0, s: 1 },   // pan and zoom: board point (0, 0) is at (x, y) in the viewport, at scale s (board/view.js, board/pointer.js)
  vpRect: null,        // the viewport's place in the window, kept up to date (board/view.js)
  selectedId: null,    // the selected item (board/select.js, board/open.js, board/draw.js)
  hovered: null,       // the item that's pointed at (board/pointer.js, board/view.js, board/draw.js)
  editing: null,       // the element whose text is being edited (board/edit.js)
  drag: null,          // what the pointer is doing: { type: 'pan' | 'pinch' | 'move' | 'resize', ... } (board/pointer.js)
  spaceHeld: false,    // Space is down: the pointer pans and zooms (board/keys.js)
  lastPointer: null,   // the pointer's last place, in board coordinates (board/pointer.js, board/open.js)
  locked: false,       // view only: nothing can be changed (board/lock.js)
};

// The generate panel's choices, and the OpenRouter settings as last heard (generate/*, home/openrouter.js).
export const gen = {
  mode: 'image',      // or 'video'
  kept: {},           // model and aspect of the other mode
  videoModels: null,  // like models, for videos
  resolution: null, duration: null, audio: null,   // for videos
  frameKey: null,     // the first frame the video's shape was matched to
  refs: [],           // attached images for the next generation (see generate/refs.js)
  settings: null,     // { openrouter: { connected, hint, from_env, file, file_managed, file_error }, model, aspect_ratio }
  models: null,       // [{ id, name, description, aspect_ratios, created }]
  model: null,
  aspect: null,
  at: null,           // where to put the next image (board coordinates), or the view centre
};

// For the browser tests (tests/ui/browser.js sets it through window.moodboard): every
// item and zone near the screen gets an element, so tests can find them in the page.
export const testing = { allElements: false };
