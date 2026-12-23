import { changeItem } from '../board/edit.js';
import { toolBtn } from '../board/select.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { plural } from '../lib/format.js';
import { isDisabled } from '../lib/item.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { offerCreate, patchTag, searchField, skipSwitch, swatches, tagColors, tagMark } from './tag-parts.js';
import { addTag, createTag, deleteTag, nextTagColor, tagNamed, tagsLike, tagsOf, toggleTag, zoneTagsOf } from './tags.js';

class TagMenu {
  constructor(root, panel, id) {
    this.panel = panel;
    this.id = id;              // the item's
    this.editing = null;       // the tag whose settings are open (its id)
    this.confirming = null;    // the tag that a second click deletes
    this.color = nextTagColor();
    this.colorPicked = false;
    this.busy = false;
    Object.assign(this, searchField(root, 'tag', 'Add or find a tag', 60));
    this.input.oninput = () => { this.editing = this.confirming = null; this.render(); };
    this.input.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); this.add(); } };
    panel.refresh = () => this.render();
    this.render();
  }

  open() { return popover.current === this.panel; }
  refresh() { if (this.open()) this.render(); }
  typed() { return this.input.value.trim(); }

  render() {
    const it = state.items.get(this.id);
    if (!it) return popover.close();
    const q = this.typed(), shown = tagsLike(q);
    this.list.replaceChildren(...shown.flatMap((t) => (this.editing === t.id ? [this.row(t, it), this.settings(t)] : [this.row(t, it)])));
    if (!shown.length && !q) this.list.append(el('div', 'lb-empty', 'No tags yet. Type a name to make one.'));
    this.list.hidden = !this.list.children.length;
    const isNew = q && !tagNamed(q);
    if (!this.colorPicked && isNew) this.color = nextTagColor();
    offerCreate(this.create, !isNew, this.color, q, () => this.add());
    if (isNew) this.create.append(swatches(this.color, (c) => { this.color = c; this.colorPicked = true; this.render(); this.input.focus(); }));
    popover.place();
  }

  row(t, it) {
    const on = tagsOf(it).includes(t.id), open = this.editing === t.id;
    const row = el('div', 'lb-row' + (on ? ' on' : '') + (open ? ' open' : ''));
    row.dataset.tag = t.id;
    const toggle = el('button', 'lb-toggle', {
      type: 'button', onclick: () => { toggleTag(this.id, t.id); this.input.focus({ preventScroll: true }); },
    });
    toggle.append(...tagMark(t));
    if (zoneTagsOf(it).includes(t.id)) toggle.append(el('span', 'lb-from', 'from its zone'));
    toggle.append(el('span', 'lb-check', { innerHTML: on ? icon('check', 16) : '' }));
    row.append(toggle, el('button', 'lb-more', {
      type: 'button', title: 'Color, name, delete', innerHTML: icon('dots', 16),
      onclick: () => { this.editing = open ? null : t.id; this.confirming = null; this.render(); },
    }));
    return row;
  }

  settings(t) {
    const box = el('div', 'lb-edit'), after = () => this.refresh();
    const name = el('input', 'lb-name', { value: t.name, maxLength: 60, spellcheck: false });
    const rename = () => {
      const v = name.value.trim();
      if (!v || v === t.name) name.value = t.name; else patchTag(t, { name: v }, after);
    };
    name.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); this.input.focus(); } };
    name.onblur = rename;
    box.append(name, tagColors(t, after), skipSwitch(t, after), this.deleteButton(t));
    return box;
  }

  deleteButton(t) {
    const uses = [...state.all.values()].filter((it) => tagsOf(it).includes(t.id) || zoneTagsOf(it).includes(t.id)).length;
    const zones = (state.board.zones || []).filter((z) => z.tag === t.id).length, sure = this.confirming === t.id;
    const label = sure ? `Delete from ${plural(uses, 'item')}${zones ? `, with its zone${zones > 1 ? 's' : ''}` : ''}?` : 'Delete tag';
    const note = sure ? 'Confirm' : uses ? 'on ' + plural(uses, 'item') : '';
    return el('button', 'lb-del' + (sure ? ' confirm' : ''), {
      type: 'button', innerHTML: `${icon('trash', 15)}<span>${label}</span>${note && `<small>${note}</small>`}`,
      onclick: () => {
        if (sure || !(uses || zones)) return this.remove(t);
        this.confirming = t.id;
        this.refresh();
      },
    });
  }

  async remove(t) {
    try { await deleteTag(t.id); } catch (err) { toast(err.message); }
    this.editing = this.confirming = null;
    this.refresh();
  }

  async add() {
    const name = this.typed(), found = name && tagNamed(name);
    if (!name || this.busy) return;
    if (found) {
      addTag(this.id, found.id);
      this.input.value = '';
      return this.render();
    }
    this.busy = true;
    try {
      const t = await createTag(name, this.color);
      addTag(this.id, t.id);
      this.input.value = '';
      this.colorPicked = false;
      this.color = nextTagColor();
    } catch (err) {
      toast(err.message);
    } finally {
      this.busy = false;
      if (this.open()) { this.render(); this.input.focus(); }
    }
  }
}

const openMenu = (button, id) => popover.open(button, { cls: 'lb-pop lb-tags', itemId: id }, (root, panel) => new TagMenu(root, panel, id));

function tools(inner, { id }) {
  const off = toolBtn(icon('eyeOff', 17), 'Disable', () => {
    const now = isDisabled(state.items.get(id));
    changeItem(id, now ? 'Enable' : 'Disable', { priority: now ? 'default' : 'disabled' });
  }, 'lb-off-btn');
  const tags = toolBtn(icon('tag', 17), 'Tags', () => openMenu(tags, id), 'lb-tag-btn');
  popover.onHover(tags, () => openMenu(tags, id));
  inner.append(off, tags);
}

function render(node, it) {
  const disabled = isDisabled(it), off = node.querySelector('.lb-off-btn');
  node.classList.toggle('lb-disabled', disabled);
  if (off) {
    off.classList.toggle('has', disabled);
    off.title = disabled ? 'Disabled: assistants skip it. Click to enable' : 'Disable: stays on the board, but assistants skip it';
  }
  node.querySelector('.lb-tag-btn')?.classList.toggle('has', tagsOf(it).length + zoneTagsOf(it).length > 0);
  if (popover.current?.itemId === it.id) popover.refresh();
}

export function install() {
  hooks.itemTools.push(tools);
  hooks.itemRender.push(render);
  hooks.boardShown.push(() => {
    const id = popover.current?.itemId;
    if (id != null && !state.items.has(id)) popover.close();
    popover.refresh();
  });
}
