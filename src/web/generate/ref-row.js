import { hooks } from '../core/hooks.js';
import { gen } from '../core/state.js';
import { $, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { promptBox } from './controls.js';
import { modelInfo } from './models.js';
import { pickFromBoard } from './ref-picker.js';
import { MAX_REFS, ROLES, ROLE_HINTS, hasFrames, refsProblem, removeRef, roleOf, rolesFor, setRole, withRole } from './refs.js';
import { roleMenu } from './role-menu.js';

const row = el('div', 'gen-refs', { hidden: true });
const warning = el('span', 'ref-warn');
const attach = el('button', 'icon-btn sm gen-attach', {
  type: 'button', innerHTML: icon('paperclip', 16), title: 'Attach reference images', onclick: () => pickFromBoard(),
});

export function renderProblem() {
  warning.textContent = refsProblem();
  row.hidden = gen.mode !== 'video' && !gen.refs.length && !warning.textContent;
}

function chip(r, label) {
  const c = el('div', 'ref-chip', { title: r.label || '' }), remove = el('button', 'ref-x', {
    type: 'button', title: 'Remove', innerHTML: icon('x', 12), onclick: () => { removeRef(r); promptBox.focus(); },
  });
  c.append(el('img', '', { src: r.thumb, alt: '', draggable: false }), remove);
  if (gen.mode !== 'video') { c.append(el('span', 'ref-role', label)); return c; }
  const role = el('button', 'ref-role', { textContent: label, type: 'button', title: 'Change what this image is for' });
  role.insertAdjacentHTML('beforeend', icon('chevron', 9));
  role.onclick = () => {
    const others = gen.refs.filter((x) => x !== r);
    roleMenu(role, { current: roleOf(r), others, roles: rolesFor(modelInfo(gen.model)) }, (to) => setRole(r, to));
  };
  c.append(role);
  return c;
}

function slot(role) {
  const blocked = role === 'ref' ? hasFrames() : withRole('ref').length > 0;
  const why = role === 'ref' ? 'Remove the start and end frames to use references instead' : 'Remove the references to use start and end frames instead';
  const b = el('button', 'ref-slot' + (blocked ? ' blocked' : ''), {
    type: 'button', innerHTML: icon('plus', 15), title: blocked ? why : ROLE_HINTS[role],
    onclick: () => (blocked ? toast(why) : pickFromBoard(role)),
  });
  b.dataset.role = role;
  b.append(el('span', '', ROLES[role]));
  return b;
}

function videoPlaces(m, refs) {
  const has = rolesFor(m), frames = [];
  for (const role of ['start', 'end']) {
    const r = withRole(role)[0];
    if (r) frames.push(chip(r, ROLES[role])); else if (has.includes(role)) frames.push(slot(role));
  }
  if (has.includes('ref') && refs.length < (m?.max_references ?? MAX_REFS)) refs = [...refs, slot('ref')];
  return frames.length && refs.length ? [...frames, el('span', 'ref-or', 'or'), ...refs] : [...frames, ...refs];
}

function render() {
  const m = modelInfo(gen.model), video = gen.mode === 'video', takes = m?.max_references;
  const refs = withRole('ref').map((r, i) => chip(r, `Image ${i + 1}`));
  row.classList.toggle('video', video);
  row.replaceChildren(...(video ? videoPlaces(m, refs) : refs), warning);
  attach.hidden = video;
  attach.classList.toggle('has', gen.refs.length > 0);
  attach.title = 'Attach reference images' + (takes ? ` (up to ${takes})` : m ? ' (this model doesn\'t take them)' : '');
  promptBox.placeholder = `Describe ${video ? 'a video' : 'an image'}…${takes && !(video && hasFrames()) ? ' @ to use a picture' : ''}`;
  renderProblem();
}

export function install() {
  promptBox.before(row);
  $('#gen .gen-model-wrap').before(attach);
  promptBox.addEventListener('input', renderProblem);
  hooks.genControls.push(render);
}
