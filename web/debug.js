// window.moodboard: the page's handle for the browser tests (tests/ui) and for looking
// around from the browser's console. Nothing else of the page is reachable from outside.
// What changes (the open board, the selection…) is behind getters, so it's always current.

import { boxes, draw, drawnArea, itemAt, spare } from './board/draw.js';
import { changeItem, deleteItem } from './board/edit.js';
import { setLocked } from './board/lock.js';
import { showPage } from './board/open.js';
import { select } from './board/select.js';
import { applyView, fit, focusItem, movingTimer, toWorld, zoomAt } from './board/view.js';
import { request } from './core/api.js';
import { gen, state, testing } from './core/state.js';
import { modelInfo, openGen, renderGenControls } from './generate/panel.js';
import { addRefs, refFromItem, remake, withRole } from './generate/refs.js';
import { isJobNode } from './generate/video.js';
import { scene } from './gpu/scene.js';
import { connectModal } from './home/connect.js';
import { signInModal } from './home/openrouter.js';
import { inside, itemsIn, pictureHeight, words } from './lib/geometry.js';
import { pageName } from './organize/pages.js';
import { search } from './organize/search.js';
import { boardZones, pageZones, selectZone, selectedZone, zoneAt, zoneNodes } from './organize/zones.js';
import { $, viewport, world } from './ui/dom.js';
import { lbClose, lbMenu } from './ui/popover.js';

export function exposeHandle(scriptsReady) {
  window.moodboard = {
    scriptsReady,      // resolves once everything is installed and the graphics card is ready
    testing,           // switches for the tests (see core/state.js)
    // the shared state
    get board() { return state.board; },
    get currentPage() { return state.currentPage; },
    get selectedId() { return state.selectedId; },
    get hovered() { return state.hovered; },
    get editing() { return state.editing; },
    get locked() { return state.locked; },
    get vpRect() { return state.vpRect; },
    all: state.all, items: state.items, nodes: state.nodes, view: state.view,
    // the parts' own state
    get scene() { return scene; },
    get drawnArea() { return drawnArea; },
    get movingTimer() { return movingTimer; },
    get lbMenu() { return lbMenu; },
    get selectedZone() { return selectedZone; },
    boxes, spare, gen, search, zoneNodes, viewport, world,
    // what the tests do
    $, request, select, setLocked, showPage, changeItem, deleteItem, focusItem, draw,
    applyView, zoomAt, fit, toWorld, itemAt, inside, words, pictureHeight,
    itemsIn: (z) => itemsIn(z, state.items.values()),
    boardZones, pageZones, selectZone, zoneAt, lbClose, pageName,
    openGen, modelInfo, renderGenControls, addRefs, refFromItem, withRole, remake, isJobNode,
    connectModal, signInModal,
  };
}
