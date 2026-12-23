// The picture of the desktop: what is on it can be selected, moved and resized.

import { $, app, at, clamp, edit, gesture, h, settled, swallowClick, toast, unmade, view } from "./core.js";
import { t } from "./i18n.js";
import { DEFAULT_PLACE, barOn, base, frameOf, kindOf, look, monitor, pictureOf, target, title } from "./elements.js";

const SNAP = 7;

/** What the pointer holds: where the element will be, before the program has drawn it there. */
let held = null;

export function zoom() {
  const { width, height } = monitor();
  const stage = $("stage");
  return view.zoom ?? Math.max(0.1, Math.min(stage.clientWidth / width, (stage.clientHeight - 24) / height));
}

// ── Pictures ────────────────────────────────────────────────────────────────

let drawing = false;
let again = false;

/** Asks for new pictures; at most one request at a time. */
export async function draw() {
  again = true;
  if (drawing) return;
  drawing = true;
  while (again) {
    again = false;
    // With a mistake in the TOML there is nothing to draw: the last pictures stay.
    if (!app.state?.raw || !monitor() || view.tab === "file") break;
    try {
      const response = await fetch("/preview", {
        method: "POST",
        body: JSON.stringify({ 
          monitor: view.monitor, scale: zoom() * devicePixelRatio, notification: view.selected === "notifications",
          open: view.selected === "launcher" ? "launcher" : view.open, ...unmade(), ...view.readings,
        }),
      });
      if (!response.ok) throw new Error(await response.text());
      const buffer = await response.arrayBuffer();
      paintLayers(buffer);
      if (sought) seek();
      // The next pictures would cut it.
      if (playing && !again) {
        slide(playing);
        playing = null;
      }
    } catch (error) {
      toast(t("The preview could not be drawn: {error}", { error: error.message ?? error }));
      break;
    }
  }
  drawing = false;
}

function paintLayers(buffer) {
  const length = new DataView(buffer).getUint32(0, true);
  const list = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, length)));
  let start = 4 + length;
  app.pictures = new Map();
  for (const picture of list) {
    const [width, height] = picture.size;
    const bytes = width * height * 4;
    const canvas = h("canvas", { width, height });
    canvas.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(buffer, start, bytes), width, height), 0, 0);
    start += bytes;
    app.pictures.set(picture.id, { ...picture, canvas });
  }
  const layers = $("layers");
  const focused = document.activeElement?.dataset?.element;
  const shown = [...app.pictures.values()].filter(({ id }) => id !== "notifications" || view.selected === id);
  const buttons = shown.filter(({ id }) => !["menu", "tooltip"].includes(id)).map(({ id, frame }) => {
    const own = id === "bar" ? barOn(monitor()) : id;
    const node = h("button", {
      type: "button", "aria-label": title(own),
      onpointerdown: (event) => grab(event, own),
      onclick: (event) => pick(event, own), ondblclick: (event) => pick(event, own, "all"),
      onmousemove: (event) => { if (!held) outline($("hovered"), frameOf(under(event, own))); }, onmouseleave: () => outline($("hovered"), null),
      onkeydown: (event) => nudge(event, own),
    });
    node.dataset.element = id;
    return [node, frame];
  });
  const canvases = [...app.pictures.values()].map(({ canvas, bounds }) => [canvas, bounds]);
  layers.boxes = [...canvases, ...buttons];
  layers.replaceChildren(...layers.boxes.map(([node]) => node));
  if (focused) buttons.find(([node]) => node.dataset.element === focused)?.[0].focus({ preventScroll: true });
  if (held?.dropped) held = null;
  outline($("hovered"), null);
  app.render();
}

/** The zoom from before a popup was open, and the popup to bring in sight. */
let usual = null;
let sought = null;

/** Opens the menu or the tooltip of the bar in the picture, or closes it with `null`. They are
 * small: the picture gets as large as the screen meanwhile. */
export function showPopup(name) {
  if (view.open === name) return;
  if (!view.open) {
    usual = view.zoom;
    view.zoom = Math.max(zoom(), 1);
  } else if (!name) {
    view.zoom = usual;
  }
  view.open = sought = name;
  draw();
}

function seek() {
  const frame = (app.pictures.get(sought) ?? app.pictures.get("bar"))?.frame;
  sought = null;
  if (!frame) return;
  const [x, y, width, height] = frame.map((length) => length * zoom());
  const { clientWidth, clientHeight } = $("scroller");
  $("scroller").scrollTo(x + width / 2 - clientWidth / 2 + 20, y + height / 2 - clientHeight / 2);
}

let playing = null;
/** Plays how an element slides in, with the settings of now. */
export async function play(id) {
  await settled();
  playing = id;
  draw();
}

function slide(id) {
  const { canvas, entrance } = pictureOf(id) ?? {};
  if (!entrance) return;
  const { from, duration, curve: [a, b, c, d] } = entrance;
  const steps = Array.from({ length: 31 }, (_, index) => index / 30);
  canvas.animate(steps.map((u) => ({ transform: `translateY(${from * (1 - (a + b * u + c * u * u + d * u * u * u)) * zoom()}px)` })), duration);
}

function box(node, [x, y, width, height], grow = 0) {
  const scale = zoom();
  Object.assign(node.style, { left: `${x * scale - grow}px`, top: `${y * scale - grow}px`, width: `${width * scale + 2 * grow}px`, height: `${height * scale + 2 * grow}px` });
}

function outline(node, frame) {
  node.hidden = !frame;
  if (frame) box(node, frame, 4);
}

/** Puts everything in its place. */
export function layout() {
  if (!app.state || !monitor() || view.tab === "file") return;
  const { width, height } = monitor();
  const scale = zoom();
  Object.assign($("desktop").style, { width: `${width * scale}px`, height: `${height * scale}px` });
  for (const [node, bounds] of $("layers").boxes ?? []) box(node, bounds);
  const id = view.selected;
  const frame = id && (held?.id === id ? held.frame : frameOf(id));
  outline($("outline"), frame);
  if (frame) {
    const { value } = look(target(id), ["radius"]);
    $("outline").style.borderRadius = `${typeof value === "number" ? Math.min(value, frame[3] / 2) * scale + 4 : 8}px`;
    // On something small, the corners would hide it.
    const sides = handlesOf(id).filter((side) => side.length === 1 || Math.min(frame[2], frame[3]) * scale > 40);
    for (const handle of $("outline").querySelectorAll(".handle")) handle.hidden = !sides.includes(handle.dataset.side);
    if (held?.id === id && !held.resizing && held.moved) follow();
  }
  $("zoom-value").textContent = `${Math.round(scale * 100)}%`;
  $("size").hidden = !held?.moved;
  if (held?.moved) {
    const [x, y, wide, high] = held.frame.map(Math.round);
    $("size").textContent = held.resizing ? `${wide} × ${high}` : `${x}, ${y}`;
  }
  placeQuick();
}

/** The picture goes with the pointer until the program has drawn it again. */
function follow() {
  const frame = frameOf(held.id);
  const { canvas, bounds } = pictureOf(held.id) ?? {};
  if (!frame || !canvas) return;
  box(canvas, [bounds[0] + held.frame[0] - frame[0], bounds[1] + held.frame[1] - frame[1], bounds[2], bounds[3]]);
}

/** The quick settings go next to the element, inside the canvas. */
function placeQuick() {
  const quick = $("quick");
  if (quick.hidden) return;
  quick.style.visibility = held?.moved ? "hidden" : "";
  const stage = $("stage").getBoundingClientRect();
  const desktop = $("desktop").getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = quick;
  const id = view.selected;
  // A block opens them around its whole card, which stays in sight.
  const frame = pictureOf(id)?.frame;
  let [x, y] = [desktop.right - stage.left - width - 10, desktop.top - stage.top + 10];
  if (frame) {
    const [left, top, wide, high] = frame.map((length) => length * zoom());
    const above = top + high / 2 > desktop.height / 2;
    // Aligned with the side of the element that is nearest to the edge.
    x = desktop.left - stage.left + (left + wide / 2 > desktop.width / 2 ? left + wide - width : left);
    y = desktop.top - stage.top + (above ? top - height - 18 : top + high + 18);
  }
  quick.style.left = `${clamp(x, 0, Math.max(0, stage.width - width))}px`;
  quick.style.top = `${clamp(y, 0, Math.max(0, stage.height - height))}px`;
}

// ── Selecting ───────────────────────────────────────────────────────────────

const pointOf = (event) => {
  const desktop = $("desktop").getBoundingClientRect();
  return [(event.clientX - desktop.left) / zoom(), (event.clientY - desktop.top) / zoom()];
};
const inside = ([x, y], frame) => x >= frame[0] && y >= frame[1] && x < frame[0] + frame[2] && y < frame[1] + frame[3];

/** The first click takes the card; the next ones the block under the pointer. */
function under(event, id, deep) {
  if (!deep && view.selected?.split("/")[0] !== id) return id;
  const block = pictureOf(id)?.blocks.findLast(([, frame]) => inside(pointOf(event), frame));
  return block ? [id, ...block[0]].join("/") : id;
}

const pick = (event, id, panel) => app.select(under(event, id, panel === "all"), panel);

// ── Moving ──────────────────────────────────────────────────────────────────

const PLACED = ["cards", "widgets", "clock", "notifications"];
const movable = (id) => PLACED.includes(kindOf(id));

function grab(event, id) {
  if (event.button !== 0 || !(movable(id) || kindOf(id) === "bar")) return;
  const start = frameOf(id);
  track(event, (dx, dy, move) => {
    if (!held) {
      if (view.selected?.split("/")[0] !== id) app.select(id);
      else if (view.selected !== id) view.selected = id;
      held = { id, moved: true };
    }
    const { width, height } = monitor();
    let [x, y] = [start[0] + dx, start[1] + dy];
    if (!move.altKey) {
      [x, y] = snap(id, [x, y, start[2], start[3]]);
      [x, y] = [clamp(x, 0, Math.max(0, width - start[2])), clamp(y, 0, Math.max(0, height - start[3]))];
    }
    held.frame = [x, y, start[2], start[3]];
    layout();
  }, async () => {
    guides([], []);
    if (!held) return;
    const edits = kindOf(id) === "bar" ? barPlace(id, held.frame) : placeAt(id, held.frame);
    await drop(edits);
  });
}

/** Writes where it was left. The picture stays there until the next one. */
async function drop(edits) {
  if (!edits.length) { held = null; return draw(); }
  held.dropped = true;
  await edit(...edits);
  // Refused, or nothing to draw again.
  setTimeout(() => { if (held?.dropped) { held = null; draw(); } }, 1500);
}

/** Follows the pointer from a press to its release, once it has moved a little. */
function track(event, move, end) {
  const [x, y] = [event.clientX, event.clientY];
  const node = event.currentTarget;
  let going = false;
  const onmove = (next) => {
    const [dx, dy] = [next.clientX - x, next.clientY - y];
    if (!going && Math.hypot(dx, dy) < 4) return;
    going = true;
    move(dx / zoom(), dy / zoom(), next);
  };
  const stop = () => {
    removeEventListener("pointermove", onmove);
    removeEventListener("pointerup", stop);
    removeEventListener("pointercancel", stop);
    document.body.style.cursor = "";
    if (!going) return;
    swallowClick();
    end();
  };
  // On the window: a new picture replaces the node that was pressed.
  addEventListener("pointermove", onmove);
  addEventListener("pointerup", stop);
  addEventListener("pointercancel", stop);
  document.body.style.cursor = getComputedStyle(node).cursor;
}

/** Lines up with the margins, the middle of the display and the other elements. */
function snap(id, [x, y, width, height]) {
  const screen = monitor();
  const margin = look(target(id), ["margin"]).value;
  const edge = typeof margin === "number" ? margin : 12;
  // Where the start, the middle or the end of the element may go.
  const columns = [[edge, 0], [screen.width / 2, 0.5], [screen.width - edge, 1]];
  const rows = [[edge, 0], [screen.height / 2, 0.5], [screen.height - edge, 1]];
  for (const picture of app.pictures.values()) {
    if (picture.id === pictureOf(id)?.id || ["notifications", "launcher", "menu", "tooltip"].includes(picture.id)) continue;
    const [left, top, wide, high] = picture.frame;
    for (const part of [0, 0.5, 1]) {
      columns.push([left + wide * part, part]);
      rows.push([top + high * part, part]);
    }
    // Side by side, as far apart as from the edges.
    columns.push([left - edge, 1], [left + wide + edge, 0]);
    rows.push([top - edge, 1], [top + high + edge, 0]);
  }
  const nearest = (lines, from, length) => {
    let best = null;
    for (const [line, part] of lines) {
      const distance = Math.abs(from + length * part - line);
      if (distance * zoom() <= SNAP && (!best || distance < best.distance)) best = { distance, line, to: line - length * part };
    }
    return best;
  };
  const column = nearest(columns, x, width);
  const line = nearest(rows, y, height);
  guides(column ? [column.line] : [], line ? [line.line] : []);
  return [column?.to ?? x, line?.to ?? y];
}

function guides(columns, rows) {
  const scale = zoom();
  $("guides").replaceChildren(
    ...columns.map((x) => { const node = h("div", { class: "column" }); node.style.left = `${x * scale}px`; return node; }),
    ...rows.map((y) => { const node = h("div", { class: "line" }); node.style.top = `${y * scale}px`; return node; }));
}

/** Where `position` puts something of this size, before `offset`. As `Component::bounds`. */
function anchor(position, margin, [width, height]) {
  const screen = monitor();
  const [y, x] = position.split("-");
  return [
    { left: margin, center: margin + Math.round((screen.width - 2 * margin - width) / 2), right: screen.width - margin - width }[x],
    y === "top" ? margin : screen.height - margin - height,
  ];
}

/** The edits that put an element there: from the nearest corner, so that it stays near it on
 * another display, unless `keep`. */
function placeAt(id, [x, y, width, height], keep) {
  const own = target(id);
  const screen = monitor();
  const old = look(own, ["position"]).value ?? DEFAULT_PLACE[kindOf(id)];
  const margin = look(own, ["margin"]).value ?? 12;
  if (typeof margin !== "number") return [];
  const [middle, center] = [x + width / 2, y + height / 2];
  const nearest = `${center < screen.height / 2 ? "top" : "bottom"}-${middle < screen.width / 3 ? "left" : middle > (screen.width * 2) / 3 ? "right" : "center"}`;
  const position = keep ? old : nearest;
  const [left, top] = anchor(position, margin, [width, height]);
  const offset = [Math.round(x - left), Math.round(y - top)];
  const edits = [];
  if (position !== old) edits.push([[...own.path, "position"], position]);
  const plain = !offset.some(Boolean);
  // A style may give one: then none has to be written.
  if (!plain) edits.push([[...own.path, "offset"], offset]);
  else if (look(own, ["offset"]).value !== undefined) edits.push([[...own.path, "offset"], look(own, ["use"]).raw ? offset : undefined]);
  return edits;
}

function barPlace(id, [x, y, width, height]) {
  const screen = monitor();
  const own = target(id);
  const edits = [];
  const edge = y + height / 2 < screen.height / 2 ? "top" : "bottom";
  if (edge !== (look(own, ["edge"]).value ?? "bottom")) edits.push([[...own.path, "edge"], edge]);
  const middle = x + width / 2;
  const align = middle < screen.width / 3 ? "start" : middle > (screen.width * 2) / 3 ? "end" : "center";
  if (width < screen.width * 0.9 && align !== (look(own, ["align"]).value ?? "center")) edits.push([[...own.path, "align"], align]);
  return edits;
}

let nudging = null;
/** The arrows move the selected element by 1, or 10 with Shift. */
function nudge(event, id) {
  const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
  if (!step || !movable(id)) return;
  event.preventDefault();
  if (nudging?.id !== id) nudging = { id, by: gesture(), offset: [...(look(target(id), ["offset"]).value ?? [0, 0])] };
  const now = nudging;
  now.offset = now.offset.map((value, axis) => value + step[axis] * (event.shiftKey ? 10 : 1));
  now.by.move([[...base(id), "offset"], now.offset]);
  clearTimeout(now.timer);
  now.timer = setTimeout(() => { if (nudging === now) nudging = null; }, 800);
}

// ── Resizing ────────────────────────────────────────────────────────────────

function handlesOf(id) {
  const kind = kindOf(id);
  if (PLACED.includes(kind)) return ["n", "s", "e", "w", "ne", "nw", "se", "sw"];
  if (kind === "block") return ["e", "s", "se"];
  if (kind !== "bar") return [];
  return [(look(target(id), ["edge"]).value ?? "bottom") === "top" ? "s" : "n", "e", "w"];
}

function resize(event, side) {
  const id = view.selected;
  if (event.button !== 0 || !id) return;
  event.preventDefault();
  const start = frameOf(id);
  const own = target(id);
  const by = gesture();
  const kind = kindOf(id);
  // Centered, both ends move.
  const align = kind === "bar" && (look(own, ["align"]).value ?? "center") === "center" ? 2 : 1;
  track(event, (dx, dy) => {
    held ??= { id, moved: true, resizing: true };
    let [x, y, width, height] = start;
    if (side.includes("e")) width = Math.max(4, Math.round(width + dx * align));
    if (side.includes("s")) height = Math.max(4, Math.round(height + dy));
    if (side.includes("w")) width = Math.max(4, Math.round(width - dx * align));
    if (side.includes("n")) height = Math.max(4, Math.round(height - dy));
    if (side.includes("w")) x += (start[2] - width) / align;
    else if (align === 2) x += (start[2] - width) / 2;
    if (side.includes("n")) y += start[3] - height;
    held.frame = [x, y, width, height];
    const edits = [];
    if (/[ew]/.test(side)) edits.push([[...own.path, "width"], width]);
    if (/[ns]/.test(side)) edits.push([[...own.path, "height"], height]);
    // The opposite side stays where it is.
    if (PLACED.includes(kind)) edits.push(...placeAt(id, held.frame, true));
    by.move(...edits);
    layout();
  }, async () => {
    by.end();
    await settled();
    held = null;
    draw();
  });
}

$("outline").append(...["n", "s", "e", "w", "ne", "nw", "se", "sw"].map((side) => {
  const node = h("div", { class: `handle ${side}`, onpointerdown: (event) => resize(event, side) });
  node.dataset.side = side;
  return node;
}));

// ── The wallpaper ───────────────────────────────────────────────────────────

let shownWallpaper = null;
export function renderWallpaper() {
  const key = JSON.stringify([view.monitor, app.state.config?.wallpapers]);
  if (!app.state.config || key === shownWallpaper) return;
  shownWallpaper = key;
  $("wallpaper").src = `/wallpaper/${view.monitor}?${encodeURIComponent(key)}`;
}
$("wallpaper").onload = () => { $("wallpaper").hidden = false; };
$("wallpaper").onerror = () => { $("wallpaper").hidden = true; };

export function setZoom(value) {
  view.zoom = value && clamp(value, 0.1, 4);
  layout();
  draw();
}
$("zoom-out").onclick = () => setZoom(zoom() / 1.15);
$("zoom-in").onclick = () => setZoom(zoom() * 1.15);
$("zoom-value").onclick = () => setZoom(null);
$("scroller").addEventListener("wheel", (event) => {
  if (!event.ctrlKey) return;
  event.preventDefault();
  setZoom(zoom() * (event.deltaY < 0 ? 1.1 : 1 / 1.1));
}, { passive: false });
$("scroller").addEventListener("scroll", placeQuick);
$("scroller").addEventListener("click", ({ target }) => { if (!target.closest("button, .handle")) app.select(null); });

let resizing = null;
new ResizeObserver(() => {
  layout();
  clearTimeout(resizing);
  resizing = setTimeout(draw, 120);
}).observe($("stage"));
