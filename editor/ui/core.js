// What every part of the page shares: the state, the way to the program, and values.

import { t } from "./i18n.js";

export const $ = (id) => document.getElementById(id);

export const view = {
  /** `desktop`, `look` or `file`. */
  tab: "desktop",
  monitor: 1,
  /** `null` fits the window. */
  zoom: null,
  /** The selected element of each tab, see `elements.js`. */
  selected: null,
  /** `quick`, `all` or `null`. */
  panel: null,
  /** The part of the bar that is open in the picture: `menu` or `tooltip`. */
  open: null,
  readings: { cpu: 12, memory: 65, volume: 40, playing: true },
};

export const app = {
  /** The last answer of the program. */
  state: null,
  /** The last pictures, by component. */
  pictures: new Map(),
  /** The operation on WindUp itself that is going on. */
  busy: null,
  /** The families installed. */
  fonts: [],
  // Set by app.js: the modules below it call up through these.
  render() {},
  draw() {},
  receive() {},
  select() {},
  show() {},
};

// ── Small tools ─────────────────────────────────────────────────────────────

export function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "class") node.className = value;
    else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key in node && key !== "list") node[key] = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  node.append(...children.flat(3).filter((child) => child !== null && child !== undefined && child !== false));
  return node;
}
export const icon = (name) => h("i", { class: "icon", "aria-hidden": "true" }, name);
export const button = (name, label, onclick, kind = "secondary") => h("button", { type: "button", class: kind, onclick }, name && icon(name), label);
export const at = (value, path) => path.reduce((inner, key) => inner?.[key], value);
export const clamp = (value, min, max) => Math.min(Math.max(value, min), max);
export const isTable = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
export const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** The release that ends a drag is not a click on what is under it. */
export function swallowClick() {
  const swallow = (event) => event.stopPropagation();
  addEventListener("click", swallow, { capture: true });
  setTimeout(() => removeEventListener("click", swallow, { capture: true }), 0);
}

let toastTimer = null;
export function toast(message) {
  clearTimeout(toastTimer);
  const close = () => { $("toast").hidden = true; };
  $("toast").replaceChildren(icon("warning"), h("span", {}, message), h("button", { type: "button", "aria-label": t("Close"), onclick: close }, icon("close")));
  $("toast").hidden = false;
  toastTimer = setTimeout(close, 12000);
}

// ── The program ─────────────────────────────────────────────────────────────

let chain = Promise.resolve();
export const settled = () => chain;

/** Operations go one after the other: each answer is newer than the one before. */
export function send(operation) {
  chain = chain.then(async () => {
    try {
      const response = await fetch("/api", { method: "POST", body: JSON.stringify(operation) });
      if (!response.ok) throw new Error(await response.text());
      const next = await response.json();
      if (next.error) toast(next.error);
      app.receive(next);
      return !next.error;
    } catch (error) {
      toast(String(error.message ?? error));
      return false;
    }
  });
  return chain;
}

/** `edits` are `[path, value]`; `undefined` takes the key out. */
export const edit = (...edits) => send(operation(edits));
const operation = (edits, gesture) => ({ op: "edit", gesture, edits: edits.map(([path, value]) => ({ path, value: value ?? null })) });

let waiting = null;
export let pumping = false;

/** For what changes continuously: only the last edits wait. */
async function sendLive(next) {
  waiting = next;
  if (pumping) return;
  pumping = true;
  while (waiting) {
    const now = waiting;
    waiting = null;
    await send(now);
  }
  pumping = false;
}

let gestures = 0;
/** From the first move to the release, a gesture is one step to undo. */
export function gesture() {
  let name = null;
  return {
    move(...edits) {
      name ??= `gesture ${++gestures}`;
      sendLive(operation(edits, name));
    },
    end() { name = null; },
  };
}

// ── Shown without being made ────────────────────────────────────────────────

/** What the pointer is over: it shows in the picture as if it was chosen. */
const trial = { edits: [], insert: null, chosen: false, timer: null };
/** A setting that only shows at times (under the pointer, say), shown all the time. */
export const demo = { key: null, edits: () => [] };

/** Shows what `node` would do while the pointer is over it. `what` gives `{ edits }` or `{ insert }`. */
export function trying(node, what) {
  node.addEventListener("pointerenter", ({ buttons }) => { if (!buttons) startTrial(what); });
  node.addEventListener("pointerleave", () => { if (!trial.chosen) endTrial(); });
  // The picture stays as it is until the answer, which is the same.
  node.addEventListener("click", keepTrial);
  return node;
}

/** It was chosen: it stays in the picture until the answer. */
export function keepTrial() {
  clearTimeout(trial.timer);
  trial.chosen = true;
}

export function startTrial(what) {
  clearTimeout(trial.timer);
  // Not for a pointer that only goes across.
  trial.timer = setTimeout(() => {
    Object.assign(trial, { edits: [], insert: null, chosen: false }, what());
    app.draw();
  }, 80);
}

/** Whether something was being shown. */
export function endTrial(redraw = true) {
  clearTimeout(trial.timer);
  const shown = trial.edits.length > 0 || trial.insert !== null;
  Object.assign(trial, { edits: [], insert: null, chosen: false });
  if (shown && redraw) app.draw();
  return shown;
}
/** After an answer of the program: whether the picture may differ from it. */
export const settleTrial = () => trial.chosen && endTrial(false);

export function setDemo(key, edits) {
  const changed = demo.key !== key;
  Object.assign(demo, { key, edits: edits ?? (() => []) });
  if (changed) app.draw();
}

/** What to draw on top of the file. */
export const unmade = () => ({
  edits: [...trial.edits, ...demo.edits()].map(([path, value]) => ({ path, value: value ?? null })),
  insert: trial.insert,
});

/** What is written at `path`, with what is being tried. */
export function tried(path) {
  let value = structuredClone(at(app.state.raw, path));
  for (const [where, next] of trial.edits) {
    if (!same(where.slice(0, path.length), path)) continue;
    const way = where.slice(path.length);
    const last = way.pop();
    if (last === undefined) value = next;
    else if (at(value, way)) at(value, way)[last] = next;
  }
  return value;
}

// ── Values, variables and paints ────────────────────────────────────────────

export const VARIABLE = /^\$([a-z][\w-]*)(?:\/(\d+(?:\.\d+)?))?$/i;

/** A value with its `$variables` in place. */
export function resolve(value, depth = 0) {
  if (depth > 8) return undefined;
  if (typeof value === "string") {
    const [, name, opacity] = VARIABLE.exec(value) ?? [];
    if (!name) return value;
    const found = resolve(app.state.raw?.vars?.[name], depth + 1);
    if (opacity === undefined || typeof found !== "string") return found;
    const color = parseColor(found);
    return color ? writeColor(color.hex, Number(opacity)) : undefined;
  }
  if (Array.isArray(value)) return value.map((inner) => resolve(inner, depth + 1));
  if (isTable(value)) return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, resolve(inner, depth + 1)]));
  return value;
}

/** `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, as `{ hex, opacity }` in percent. */
export function parseColor(text) {
  if (typeof text !== "string" || !/^#([\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i.test(text)) return null;
  const digits = text.length < 6 ? [...text.slice(1)].map((digit) => digit + digit).join("") : text.slice(1);
  const alpha = digits.length === 8 ? parseInt(digits.slice(6), 16) / 255 : 1;
  return { hex: `#${digits.slice(0, 6).toLowerCase()}`, opacity: Math.round(alpha * 100) };
}
export const writeColor = (hex, opacity) =>
  opacity >= 100 ? hex : hex + Math.round((clamp(opacity, 0, 100) * 255) / 100).toString(16).padStart(2, "0");

/** The color of `raw` with another opacity: a variable stays one. */
export function withOpacity(raw, opacity) {
  const [, name] = (typeof raw === "string" && VARIABLE.exec(raw)) || [];
  if (name && parseColor(resolve(`$${name}`))?.opacity === 100) return opacity >= 100 ? `$${name}` : `$${name}/${Math.round(opacity)}`;
  return writeColor(parseColor(resolve(raw))?.hex ?? "#ffffff", opacity);
}

/** The CSS of a paint, or `null` if it is not one. */
export function css(paint) {
  if (typeof paint === "string") return parseColor(paint) && paint;
  if (!isTable(paint) || !Array.isArray(paint.gradient)) return null;
  const stops = paint.gradient.map((stop) => {
    // Strings have an `at` of their own.
    const { color, at: place } = typeof stop === "string" ? { color: stop } : (stop ?? {});
    return parseColor(color) && (place === undefined ? color : `${color} ${place}%`);
  });
  if (stops.length < 2 || stops.some((stop) => !stop)) return null;
  return paint.shape === "radial" ? `radial-gradient(${stops})` : `linear-gradient(${Number(paint.angle ?? 90)}deg, ${stops})`;
}

/** Shows a paint on a node, over a checkerboard that tells how transparent it is. */
export function paintOn(node, paint) {
  const color = css(paint);
  const layer = color && !color.includes("gradient") ? `linear-gradient(${color}, ${color})` : color;
  node.style.background = layer ? `${layer}, repeating-conic-gradient(#8fa0b8 0 25%, #dfe6ef 0 50%) 0 0 / 10px 10px` : "none";
}

/** The variables that are paints; only plain colors if `plain`. */
export const paintNames = (plain) => Object.keys(app.state.raw?.vars ?? {}).filter((name) => {
  const value = resolve(`$${name}`);
  return plain ? parseColor(value) : css(value);
});
