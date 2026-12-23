// window.moodboard: the page's handle for the browser tests (tests/ui) and for looking around
// from the browser's console. What changes is behind getters, so it's always current.

import { draw, drawnArea, spare } from './board/draw.js';
import { changeItem, deleteItem } from './board/edit.js';
import { setLocked } from './board/lock.js';
import { showPage } from './board/pages.js';
import { focusItem, select } from './board/select.js';
import { applyView, fit, zoomAt } from './board/view.js';
import { request } from './core/api.js';
import { toWorld } from './core/screen.js';
import { boxes, itemAt } from './core/space.js';
import { gen, state, testing } from './core/state.js';
import { renderGenControls } from './generate/controls.js';
import { modelInfo } from './generate/models.js';
import { openGen } from './generate/panel.js';
import { addRefs, refFromItem, withRole } from './generate/refs.js';
import { remake } from './generate/remake.js';
import { isJobNode } from './generate/videos.js';
import { scene } from './gpu/scene.js';
import { connectModal } from './home/connect.js';
import { inside, itemsIn, pictureHeight } from './lib/geometry.js';
import { words } from './lib/item.js';
import { pageName } from './organize/pages.js';
import { found } from './organize/search-results.js';
import { box as searchBox, input as searchInput } from './organize/search.js';
import { boardZones, pageZones, zoning } from './organize/zone-data.js';
import { selectZone, zoneAt, zoneViews } from './organize/zone-layer.js';
import { timelineHandle } from './timeline/item.js';
import { $, viewport, world } from './ui/dom.js';
import * as popover from './ui/popover.js';
import { signInModal } from './ui/sign-in.js';

export function exposeHandle(scriptsReady) {
  window.moodboard = {
    scriptsReady,      // resolves once everything is installed and the graphics card is ready
    testing,
    get board() { return state.board; },
    get currentPage() { return state.currentPage; },
    get selectedId() { return state.selectedId; },
    get hovered() { return state.hovered; },
    get editing() { return state.editing; },
    get locked() { return state.locked; },
    get vpRect() { return state.vpRect; },
    all: state.all, items: state.items, nodes: state.nodes, view: state.view,
    get scene() { return scene; },
    get drawnArea() { return drawnArea; },
    get moving() { return state.moving; },
    get popover() { return popover.current; },
    get selectedZone() { return zoning.selected; },
    search: { box: searchBox, input: searchInput, get results() { return found.results; }, get at() { return found.at; } },
    boxes, spare, gen, zoneViews, viewport, world,
    $, request, select, setLocked, showPage, changeItem, deleteItem, focusItem, draw,
    applyView, zoomAt, fit, toWorld, itemAt, inside, words, pictureHeight,
    itemsIn: (z) => itemsIn(z, state.items.values()),
    boardZones, pageZones, selectZone, zoneAt, closePopover: popover.close, pageName,
    openGen, modelInfo, renderGenControls, addRefs, refFromItem, withRole, remake, isJobNode,
    connectModal, signInModal,
    videoAt: (id) => state.nodes.get(id)?.querySelector('.vid')?._at,   // s it will go on from, without a player
    timeline: timelineHandle,
  };
}
