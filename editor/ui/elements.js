// The elements of the config. Each has a name of its own: `bar`, `bar.tasks`, `bar.override.0`,
// `clock`, `widgets.2`, `cards.1`, `cards.1/0/2` (the third block of the first block of that
// card), `styles.glass`, `vars`, `wallpaper`…

import { app, at, isTable, resolve, view } from "./core.js";
import { ELEMENTS, KINDS } from "./fields.js";

/** Where an element is in the file. */
export function base(id) {
  if (id === "behaviour") return [];
  if (id.startsWith("styles.")) return ["styles", id.slice(7)];
  const [name, ...blocks] = id.split("/");
  const path = name.split(".").map((key) => (/^\d+$/.test(key) ? Number(key) : key));
  return [...path, ...blocks.flatMap((index) => ["children", Number(index)])];
}

/** The other way, for an entry of `cards`, `widgets` or `children`. */
export const idOf = ([list, index, ...blocks]) => [`${list}.${index}`, ...blocks.filter((key) => typeof key === "number")].join("/");

export function kindOf(id) {
  if (id.includes("/")) return "block";
  if (id.startsWith("bar.override.")) return "bar";
  return /^(widgets|cards|styles)\./.test(id) ? id.split(".")[0] : id;
}

/** What a panel or a control works on: an element, or a table inside one. */
export const target = (id, path = base(id)) => ({ id, path });

/** A value as written and as it is, without its default. */
export function look({ id, path }, key) {
  const { raw, config } = app.state;
  const full = [...path, ...key];
  const written = at(raw, full);
  // Neither is in the config once it is resolved.
  if (path[0] === "styles" || path[0] === "vars") return { raw: written, value: resolve(written) };
  let value = at(config, full);
  if (value === undefined && id.startsWith("bar.override.")) value = at(config.bar, full.slice(3));
  return { raw: written, value };
}

/** What a card or a block shows. */
export function content(block) {
  for (const key of ["text", "image", "gauge", "ring"]) if (block?.[key] !== undefined) return key;
  return Array.isArray(block?.children) ? "group" : "shape";
}
export const contentOf = (id) => (["cards", "block"].includes(kindOf(id)) ? content(at(app.state.config, base(id))) : null);

const kindIn = (text) => {
  const found = /\{([a-z-]+)[.}]/.exec(text) ?? /"(?:gauge|ring)":"([a-z-]+)/.exec(text) ?? /"image":"(media)/.exec(text);
  return KINDS[found?.[1]];
};
const isGlyph = (text) => /^[\ue000-\uf8ff]+$/.test(text);

function describe(block) {
  const kind = kindIn(JSON.stringify(block));
  switch (content(block)) {
    case "text":
      if (isGlyph(String(block.text))) return ["Icon", "star"];
      return kind ?? [String(block.text) || "Empty text", "text_fields"];
    case "image": return block.image === "media.cover" ? ["Cover", "image"] : ["Picture", "image"];
    case "gauge": return [`${KINDS[String(block.gauge).split(".")[0]]?.[0] ?? "Gauge"} gauge`, "linear_scale"];
    case "ring": return [`${KINDS[String(block.ring).split(".")[0]]?.[0] ?? "Ring"} ring`, "donut_large"];
    case "group": return kind ?? ["Group", "grid_view"];
    default: return ["Shape", "crop_square"];
  }
}

/** From what the card is mostly about. */
function cardIcon(card) {
  const text = JSON.stringify(card);
  if (/\{time\./.test(text)) return "schedule";
  if (/\{media\.|"media\.cover"/.test(text)) return "music_note";
  return "speed";
}

const list = (value) => (Array.isArray(value) ? value.filter(isTable) : []);

/** Everything the list on the left shows, in its order. */
export function elements() {
  const config = app.state?.config;
  if (!config) return [];
  const found = [];
  const push = (id, extra = {}) => {
    const { label, icon } = ELEMENTS[kindOf(id)];
    found.push({ id, label, icon, depth: 0, ...extra });
  };
  if (view.tab === "look") {
    push("vars");
    for (const name of Object.keys(app.state.raw?.styles ?? {})) push(`styles.${name}`, { label: name });
    return found;
  }
  if (isTable(config.bar)) {
    push("bar");
    const shown = modules(config.bar);
    if (shown.workspaces) push("bar.workspaces", { depth: 1 });
    if (shown.tasks) push("bar.tasks", { depth: 1 });
    list(config.bar.override).forEach((other, index) => push(`bar.override.${index}`, { label: `Bar on ${displays(other.monitors)}`, depth: 1 }));
  }
  if (config.clock) push("clock");
  const blocks = (parent, id, depth) => list(parent.children).forEach((block, index) => {
    const [label, icon] = describe(block);
    push(`${id}/${index}`, { label, icon, depth, parent: list(block.children).length > 0 });
    blocks(block, `${id}/${index}`, depth + 1);
  });
  list(config.cards).forEach((card, index) => {
    const id = `cards.${index}`;
    push(id, { label: card.name || `Card ${index + 1}`, icon: cardIcon(card), parent: list(card.children).length > 0 });
    blocks(card, id, 1);
  });
  list(config.widgets).forEach((widget, index) => {
    const [label, icon] = KINDS[widget.kind ?? "cpu"] ?? [`Widget ${index + 1}`, "widgets"];
    push(`widgets.${index}`, { label, icon });
  });
  if (config.notifications) push("notifications");
  if (config.launcher) push("launcher");
  push("wallpaper");
  push("behaviour");
  return found;
}

function displays(monitors) {
  const names = { all: "every display", primary: "the main display", others: "the others" };
  return names[monitors] ?? `display ${[monitors ?? "?"].flat().join(", ")}`;
}

/** Where each module of a bar is: `left`, `center`, `right`, or nothing. */
export const parts = (bar) => ({ left: bar.left ?? [], center: bar.center ?? ["tasks"], right: bar.right ?? [] });
export function modules(bar) {
  const found = {};
  for (const [part, names] of Object.entries(parts(bar))) for (const name of names) found[name] ??= part;
  return found;
}

/** The bar shown on a display: its own, or the common one. */
export function barOn({ number, name, primary }) {
  const includes = (monitors) => [monitors].flat().some((each) =>
    each === "all" || each === number || each === name || (each === "primary" && primary) || (each === "others" && !primary));
  const index = list(app.state.config?.bar?.override).findLastIndex((other) => includes(other.monitors));
  return index < 0 ? "bar" : `bar.override.${index}`;
}

export const monitor = () => app.state.monitors.find((each) => each.number === view.monitor) ?? app.state.monitors[0];

/** The picture an element is in. */
export const pictureOf = (id) => app.pictures.get(id.startsWith("bar") ? "bar" : id.split("/")[0]);

/** Where an element is on the display, as `[x, y, width, height]`. */
export function frameOf(id) {
  const picture = pictureOf(id);
  if (!picture || !id.includes("/")) return picture?.frame;
  const path = id.split("/").slice(1).map(Number);
  return picture.blocks.find(([each]) => same(each, path))?.[1];
}
const same = (a, b) => a.length === b.length && a.every((each, index) => each === b[index]);

export function title(id) {
  const label = elements().find((element) => element.id === id)?.label ?? ELEMENTS[kindOf(id)].label ?? "";
  const capital = `${label[0]?.toUpperCase() ?? ""}${label.slice(1)}`;
  return { cards: `${capital} card`, styles: `Style “${label}”` }[kindOf(id)] ?? capital;
}

export const DEFAULT_PLACE = { clock: "top-center", cards: "top-left", widgets: "top-right", notifications: "top-right" };

/** Moves something new down, under what is already at the top of that side of the display. */
export function freeOffset(position) {
  const { width, height } = monitor();
  const side = (x) => (x < width / 3 ? "left" : x > (width * 2) / 3 ? "right" : "center");
  let bottom = 0;
  for (const { id, frame: [x, y, wide, high] } of app.pictures.values()) {
    if (!["notifications", "launcher", "menu", "tooltip"].includes(id) && y < height / 2 && side(x + wide / 2) === position.split("-")[1]) bottom = Math.max(bottom, y + high);
  }
  return bottom && bottom < height * 0.7 ? [0, Math.round(bottom)] : undefined;
}

/** "Bottom right, 12 from the edges". */
export function whereabouts(id) {
  const kind = kindOf(id);
  const value = at(app.state.config, base(id)) ?? {};
  switch (kind) {
    case "bar": return `${(value.edge ?? app.state.config.bar?.edge) === "top" ? "Top" : "Bottom"} edge`;
    case "bar.tasks": case "bar.workspaces": return "In the bar";
    case "block": return `In the ${title(id.split("/")[0]).toLowerCase()}`;
    case "wallpaper": return "Behind everything";
    case "behaviour": return "What WindUp does to Windows";
    case "launcher": return `Opens with ${typeof value.keys === "string" ? value.keys : "Win+A"}`;
    case "vars": return "Change one here and it changes everywhere";
    case "styles": return "Shared by every element that uses it";
  }
  const words = String(value.position ?? DEFAULT_PLACE[kind]).replace("-", " ");
  const margin = value.margin ?? 12;
  const text = words[0].toUpperCase() + words.slice(1);
  if (Array.isArray(value.offset) && value.offset.some(Boolean)) return `${text}, moved by ${value.offset.join(", ")}`;
  return typeof margin === "number" ? `${text}, ${margin} from the edges` : text;
}
