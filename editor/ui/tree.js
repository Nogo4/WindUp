// The list of the elements. Cards, widgets and blocks can be dragged to another place in it.

import { $, app, at, h, icon, send, swallowClick, view } from "./core.js";
import { ELEMENTS } from "./fields.js";
import { language, t } from "./i18n.js";
import { base, contentOf, elements, idOf, kindOf, pictureOf } from "./elements.js";

/** The cards and groups whose blocks are listed. */
const open = new Set();

/** Shows an element that is inside others. */
export function reveal(id) {
  const parts = id.split("/");
  for (let count = 1; count < parts.length; count += 1) open.add(parts.slice(0, count).join("/"));
}

const listed = (id) => id.split("/").slice(0, -1).every((_, index, parts) => open.has(parts.slice(0, index + 1).join("/")));

export function renderTree() {
  const node = $("elements");
  if (!app.state.raw) {
    node.replaceChildren(h("p", {}, t("The file has a mistake. Fix it in the File tab.")));
    node.shown = null;
    return;
  }
  const list = elements().filter(({ id }) => listed(id));
  const key = JSON.stringify([language(), list, view.selected, view.tab, [...app.pictures.keys()], [...open]]);
  if (node.shown === key) return;
  node.shown = key;
  const focused = node.contains(document.activeElement) ? document.activeElement.closest("[data-id]")?.dataset.id : null;
  const top = node.scrollTop;
  node.replaceChildren(...list.map(line));
  node.scrollTop = top;
  if (focused) node.querySelector(`[data-id="${CSS.escape(focused)}"] .element`)?.focus();
}

function line({ id, label, icon: name, depth, parent }) {
  const drawn = ELEMENTS[kindOf(id)].quick && !id.includes("/") && view.tab === "desktop";
  const away = drawn && app.pictures.size > 0 && !pictureOf(id);
  const node = h("div", { class: "entry" },
    h("button", {
      type: "button", class: `element ${away ? "away" : ""}`, "aria-current": String(view.selected === id), title: away ? t("Not on display {number}", { number: view.monitor }) : label,
      onclick: () => app.select(id), onpointerdown: (event) => grab(event, id), onkeydown: (event) => step(event, id),
    }, icon(name), h("span", { class: "label" }, label), away && icon("visibility_off")),
    parent && h("button", {
      type: "button", class: "fold", "aria-expanded": String(open.has(id)), "aria-label": t("Blocks of {name}", { name: label }),
      onclick: () => { if (!open.delete(id)) open.add(id); renderTree(); },
    }, icon(open.has(id) ? "expand_more" : "chevron_right")));
  node.dataset.id = id;
  node.style.setProperty("--depth", depth);
  return node;
}

// ── Dragging ────────────────────────────────────────────────────────────────

const inList = (id) => /^(cards|widgets)\./.test(id);

function grab(event, id) {
  if (event.button !== 0 || !inList(id)) return;
  const [x, y] = [event.clientX, event.clientY];
  let going = false;
  let place = null;
  const onmove = (next) => {
    if (!going && Math.hypot(next.clientX - x, next.clientY - y) < 5) return;
    going = true;
    document.body.classList.add("dragging");
    place = placeUnder(next, id);
  };
  const stop = () => {
    removeEventListener("pointermove", onmove);
    removeEventListener("pointerup", stop);
    removeEventListener("pointercancel", stop);
    document.body.classList.remove("dragging");
    $("drop").hidden = true;
    if (!going) return;
    swallowClick();
    if (place) move(id, place.list, place.index);
  };
  addEventListener("pointermove", onmove);
  addEventListener("pointerup", stop);
  addEventListener("pointercancel", stop);
}

/** Where a drop would put it, shown with a line, or a frame around the group it goes in. */
function placeUnder(event, id) {
  const drop = $("drop");
  drop.hidden = true;
  const entry = document.elementFromPoint(event.clientX, event.clientY)?.closest?.(".entry");
  const over = entry?.dataset.id;
  if (!over || !inList(over) || over === id || over.startsWith(`${id}/`)) return null;
  const block = kindOf(id) === "block";
  const rect = entry.getBoundingClientRect();
  const part = (event.clientY - rect.top) / rect.height;
  const show = (top, height, inside) => {
    drop.hidden = false;
    drop.classList.toggle("inside", inside);
    Object.assign(drop.style, { left: `${rect.left}px`, width: `${rect.width}px`, top: `${top}px`, height: `${height}px` });
  };
  const holds = block && ["cards", "block"].includes(kindOf(over)) && ["group", "shape"].includes(contentOf(over));
  // On a card, a block goes inside; on a group, the middle is inside and the ends are around.
  if (holds && (kindOf(over) === "cards" || (part > 0.3 && part < 0.7))) {
    show(rect.top, rect.height, true);
    return { list: [...base(over), "children"], index: at(app.state.config, base(over)).children?.length ?? 0 };
  }
  if (kindOf(over) !== kindOf(id)) return null;
  const path = base(over);
  const index = path.pop() + (part > 0.5 ? 1 : 0);
  show(part > 0.5 ? rect.bottom : rect.top, 0, false);
  return { list: path, index };
}

/** `index` is that of before the move. */
export async function move(id, list, index) {
  const from = base(id);
  const old = from.at(-1);
  const source = from.slice(0, -1);
  const here = JSON.stringify(source) === JSON.stringify(list);
  if (here && (index === old || index === old + 1)) return;
  if (!(await send({ op: "move", from, list, index }))) return;
  // The entries after it have moved by one.
  const next = [...list];
  if (!here && JSON.stringify(list.slice(0, source.length)) === JSON.stringify(source) && next[source.length] > old) next[source.length] -= 1;
  app.select(idOf([...next, here && index > old ? index - 1 : index]));
}

/** One place up or down, in its list. */
export function shift(id, by) {
  const path = base(id);
  const index = path.pop();
  const count = at(app.state.config, path)?.length ?? 0;
  if (index + by < 0 || index + by >= count) return;
  move(id, path, by > 0 ? index + 2 : index - 1);
}

function step(event, id) {
  if (event.altKey && inList(id) && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
    event.preventDefault();
    shift(id, event.key === "ArrowUp" ? -1 : 1);
  } else if (event.key === "ArrowUp" || event.key === "ArrowDown") {
    event.preventDefault();
    const all = [...$("elements").querySelectorAll(".element")];
    all[all.indexOf(event.currentTarget) + (event.key === "ArrowUp" ? -1 : 1)]?.focus();
  } else if ((event.key === "ArrowRight" && !open.has(id)) || (event.key === "ArrowLeft" && open.has(id))) {
    event.currentTarget.parentElement.querySelector(".fold")?.click();
  }
}
