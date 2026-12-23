// The interface. What is in the file, and everything done to it, belongs to the program: each
// operation sent to `/api` answers with the whole new state, which is then shown.

import { ELEMENTS, KINDS } from "./fields.js";

const $ = (id) => document.getElementById(id);
const post = (message) => window.ipc?.postMessage(message);

const view = {
  tab: "desktop",
  monitor: 1,
  /** `null` fits the window. */
  zoom: null,
  /** The selected element: `bar`, `bar.tasks`, `cards.2`, `wallpaper`… */
  selected: null,
  /** `quick`, `all` or `null`. */
  panel: null,
  readings: { cpu: 12, memory: 65, volume: 40, playing: true },
};
/** The last answer of the program. */
let state = null;
/** The last pictures, by element. */
let pictures = new Map();
let busy = null;

// ── Small tools ─────────────────────────────────────────────────────────────

function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "class") node.className = value;
    else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key in node && key !== "list") node[key] = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  node.append(...children.flat().filter((child) => child !== null && child !== undefined && child !== false));
  return node;
}
const icon = (name) => h("i", { class: "icon", "aria-hidden": "true" }, name);
const at = (value, path) => path.reduce((inner, key) => inner?.[key], value);
const clamp = (value, min, max) => Math.min(Math.max(value, min), max);
const isTable = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const pressed = (value) => ({ "aria-pressed": String(value) });
const plural = (count, one) => `${count} ${one}${count === 1 ? "" : "s"}`;

// ── The program ─────────────────────────────────────────────────────────────

let chain = Promise.resolve();

/** Operations go one after the other: each answer is newer than the one before. */
function send(operation) {
  chain = chain.then(async () => {
    try {
      const response = await fetch("/api", { method: "POST", body: JSON.stringify(operation) });
      if (!response.ok) throw new Error(await response.text());
      const next = await response.json();
      if (next.error) toast(next.error);
      receive(next);
      return !next.error;
    } catch (error) {
      toast(String(error.message ?? error));
      return false;
    }
  });
  return chain;
}

let waiting = new Map();
let pumping = false;

/** For what changes continuously, such as a slider: only the last value waits. */
async function sendLive(operation) {
  waiting.set(JSON.stringify(operation.path ?? operation.op), operation);
  if (pumping) return;
  pumping = true;
  while (waiting.size) {
    const [[key, next]] = waiting;
    waiting.delete(key);
    await send(next);
  }
  pumping = false;
}

function receive(next) {
  const before = state;
  state = next;
  if (!state.monitors.some((monitor) => monitor.number === view.monitor)) view.monitor = 1;
  if (view.selected && !elements().some((element) => element.id === view.selected)) select(null);
  render();
  const redraw = !before || before.text !== state.text || JSON.stringify(before.monitors) !== JSON.stringify(state.monitors);
  if (redraw) draw();
}

const base = (id) => {
  const [kind, index] = id.split(".");
  if (id === "behaviour") return [];
  return index === undefined || kind === "bar" ? id.split(".") : [kind, Number(index)];
};
const kindOf = (id) => (/^(widgets|cards)\./.test(id) ? id.split(".")[0] : id);

const set = (id, path, value) => send({ op: "set", path: [...base(id), ...path], value });
const unset = (id, path) => send({ op: "remove", path: [...base(id), ...path] });

let gestures = 0;
/** One gesture, from the first move to the release, is one step to undo. */
function gesture(id, path) {
  let name = null;
  return {
    move(value) {
      name ??= `gesture ${++gestures}`;
      sendLive({ op: "set", path: [...base(id), ...path], value, gesture: name });
    },
    end() { name = null; },
  };
}

// ── The elements of the config ──────────────────────────────────────────────

function elements() {
  const config = state?.config;
  if (!config) return [];
  const list = [];
  const push = (id, extra = {}) => {
    const { label, icon } = ELEMENTS[kindOf(id)];
    list.push({ id, label, icon, ...extra });
  };
  if (config.bar) {
    push("bar");
    const shown = modules(config.bar);
    if (shown.workspaces) push("bar.workspaces", { child: true });
    if (shown.tasks) push("bar.tasks", { child: true });
  }
  if (config.clock) push("clock");
  (config.cards ?? []).forEach((card, index) => push(`cards.${index}`, { label: card.name || `Card ${index + 1}`, icon: cardIcon(card) }));
  (config.widgets ?? []).forEach((widget, index) => {
    const [label, icon] = KINDS[widget.kind ?? "cpu"] ?? [`Widget ${index + 1}`, "widgets"];
    push(`widgets.${index}`, { label, icon });
  });
  if (config.notifications) push("notifications");
  if (config.launcher) push("launcher");
  push("wallpaper");
  push("behaviour");
  return list;
}

/** From what the card is mostly about. */
function cardIcon(card) {
  const content = JSON.stringify(card);
  if (/\{time\./.test(content)) return "schedule";
  if (/\{media\.|"media\.cover"/.test(content)) return "music_note";
  return "speed";
}

/** Where each module of the bar is: `left`, `center`, `right`, or nothing. */
function modules(bar) {
  const parts = { left: bar.left ?? [], center: bar.center ?? ["tasks"], right: bar.right ?? [] };
  const found = {};
  for (const [part, names] of Object.entries(parts)) for (const name of names) found[name] ??= part;
  return found;
}

const drawn = (id) => pictures.get(id.startsWith("bar") ? "bar" : id);

function select(id, panel) {
  // The sample notification is only there while they are selected.
  const other = (id === "notifications") !== (view.selected === "notifications");
  view.selected = id;
  view.panel = id && (panel ?? (ELEMENTS[kindOf(id)].quick ? (view.panel ?? "quick") : "all"));
  if (state) render();
  if (other) draw();
}

// ── Values, variables and paints ────────────────────────────────────────────

/** A value with its `$variables` in place. */
function resolve(value, depth = 0) {
  if (depth > 8) return undefined;
  if (typeof value === "string") {
    const [, name, opacity] = /^\$([a-z][\w-]*)(?:\/(\d+(?:\.\d+)?))?$/i.exec(value) ?? [];
    if (!name) return value;
    const found = resolve(state.raw?.vars?.[name], depth + 1);
    if (opacity === undefined || typeof found !== "string") return found;
    const color = parseColor(found);
    return color && writeColor(color.hex, Number(opacity));
  }
  if (Array.isArray(value)) return value.map((inner) => resolve(inner, depth + 1));
  if (isTable(value)) return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, resolve(inner, depth + 1)]));
  return value;
}

/** `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, as `{ hex, opacity }` in percent. */
function parseColor(text) {
  if (typeof text !== "string" || !/^#([\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i.test(text)) return null;
  const digits = text.length < 6 ? [...text.slice(1)].map((digit) => digit + digit).join("") : text.slice(1);
  const alpha = digits.length === 8 ? parseInt(digits.slice(6), 16) / 255 : 1;
  return { hex: `#${digits.slice(0, 6).toLowerCase()}`, opacity: Math.round(alpha * 100) };
}
const writeColor = (hex, opacity) =>
  opacity >= 100 ? hex : hex + Math.round((clamp(opacity, 0, 100) * 255) / 100).toString(16).padStart(2, "0");

/** The CSS of a paint, or `null` if it is not one. */
function css(paint) {
  if (typeof paint === "string") return parseColor(paint) && paint;
  if (!isTable(paint) || !Array.isArray(paint.gradient)) return null;
  const stops = paint.gradient.map((stop) => (typeof stop === "string" ? parseColor(stop) && stop : parseColor(stop?.color) && `${stop.color} ${stop.at ?? ""}${stop.at === undefined ? "" : "%"}`));
  if (stops.length < 2 || stops.some((stop) => !stop)) return null;
  return paint.shape === "radial" ? `radial-gradient(${stops})` : `linear-gradient(${Number(paint.angle) || 90}deg, ${stops})`;
}

/** Paints with some transparency show a checkerboard behind them. */
function paintOn(node, paint) {
  const color = css(paint);
  const layer = color && !color.includes("gradient") ? `linear-gradient(${color}, ${color})` : color;
  node.style.background = layer ? `${layer}, repeating-conic-gradient(#c5ced9 0 25%, #fff 0 50%) 0 0 / 10px 10px` : "none";
}

/** What an input of the kind `size` holds: a number, or `auto`, `fill`, `50%`. */
const parseSize = (text) => (/^-?\d+(\.\d+)?$/.test(text.trim()) ? Number(text) : text.trim());

// ── Controls ────────────────────────────────────────────────────────────────
//
// A control is `{ node, update(value, raw) }`. It is built once and then updated, so that an
// answer of the program never takes away the slider or the text the user is holding.

function slider(id, field, compact) {
  const live = gesture(id, field.path);
  const range = h("input", {
    type: "range", min: field.min, step: field.step ?? 1, "aria-label": field.label,
    oninput: () => { show(range.valueAsNumber); live.move(range.valueAsNumber); },
    onchange: () => live.end(),
  });
  const exact = compact
    ? h("output")
    : h("input", { type: "number", class: "number", min: field.min, step: "any", "aria-label": `${field.label}, exact value`,
        onchange: () => { if (Number.isFinite(exact.valueAsNumber)) set(id, field.path, exact.valueAsNumber); } });
  const show = (value, measured) => {
    range.max = Math.max(field.max, value);
    range.value = value;
    range.style.setProperty("--part", `${((value - field.min) / (range.max - field.min)) * 100}%`);
    if (compact) exact.textContent = measured ? "auto" : value;
    else if (document.activeElement !== exact) { exact.value = measured ? "" : value; exact.placeholder = measured ? "auto" : ""; }
  };
  return {
    node: [range, exact],
    update(value) {
      if (range.matches(":active")) return;
      if (typeof value === "number") return show(value);
      const frame = drawn(id)?.frame;
      show(frame ? Math.round(field.path[0] === "width" ? frame[2] : frame[3]) : field.min, true);
    },
  };
}

function text(id, field, parse = (typed) => typed) {
  const input = h("input", {
    type: "text", placeholder: field.hint ?? "", class: field.glyph ? "glyph" : undefined, spellcheck: false, "aria-label": field.label,
    onchange: () => {
      const typed = parse(input.value);
      if (typed === "" && field.or !== "Search apps") unset(id, field.path);
      else set(id, field.path, typed);
    },
    onkeydown: (event) => { if (event.key === "Enter") input.blur(); },
  });
  return { node: [input], update(value) { if (document.activeElement !== input) input.value = value ?? ""; } };
}

function segmented(label, options, choose) {
  const buttons = Object.entries(options).map(([value, name]) =>
    [value, h("button", { type: "button", onclick: () => choose(value) }, name)]);
  return {
    node: h("div", { class: "segmented", role: "group", "aria-label": label }, buttons.map(([, button]) => button)),
    update(value) { for (const [each, button] of buttons) button.setAttribute("aria-pressed", String(each === value)); },
  };
}

function choose(id, field) {
  const options = Array.isArray(field.options)
    ? Object.fromEntries(field.options.map((option) => [option, option[0].toUpperCase() + option.slice(1)]))
    : field.options;
  if (Object.values(options).join("").length <= 20) {
    const group = segmented(field.label, options, (value) => set(id, field.path, value));
    return { node: [group.node], update: group.update };
  }
  return dropdown(field.label, options, (value) => set(id, field.path, value));
}

function dropdown(label, options, choose) {
  const select = h("select", { "aria-label": label, onchange: () => choose(select.value) },
    Object.entries(options).map(([value, name]) => h("option", { value }, name)));
  return { node: [select], update(value) { select.value = value; } };
}

function monitors(id, field) {
  const names = { all: "All displays", primary: "The main one", others: "All but the main one" };
  for (const { number } of state.monitors) names[number] = `Display ${number}`;
  const control = dropdown(field.label, names, (value) => set(id, field.path, /^\d+$/.test(value) ? Number(value) : value));
  return {
    node: control.node,
    accepts: (value) => String(value) in names,
    update: (value) => control.update(String(value)),
  };
}

function places(id, field) {
  const all = ["top", "bottom"].flatMap((y) => ["left", "center", "right"].map((x) => `${y}-${x}`));
  const cells = all.map((place) => h("button", {
    type: "button", title: place.replace("-", " "), "aria-label": place.replace("-", " "), onclick: () => set(id, field.path, place),
  }));
  return {
    node: [h("div", { class: "places", role: "group", "aria-label": field.label }, cells)],
    update(value) { cells.forEach((cell, index) => cell.setAttribute("aria-pressed", String(all[index] === value))); },
  };
}

function offset(id, field) {
  const inputs = ["right", "down"].map((way) => h("input", {
    type: "number", title: way, "aria-label": `Moved ${way}`,
    onchange: () => {
      const values = inputs.map((input) => input.valueAsNumber || 0);
      if (values.some(Boolean)) set(id, field.path, values); else unset(id, field.path);
    },
  }));
  return {
    node: inputs,
    accepts: (value) => Array.isArray(value) && value.length === 2,
    update(value) { inputs.forEach((input, index) => { if (document.activeElement !== input) input.value = value[index]; }); },
  };
}

function flag(id, field) {
  const input = h("input", { type: "checkbox", class: "switch", role: "switch", "aria-label": field.label, onchange: () => set(id, field.path, input.checked) });
  return { node: [input], update(value) { input.checked = value === true; } };
}

function shadow(id, field) {
  const input = h("input", {
    type: "checkbox", class: "switch", role: "switch", "aria-label": field.label,
    onchange: () => (input.checked ? set(id, field.path, { color: "#00000066", blur: 16, y: 4 }) : unset(id, field.path)),
  });
  return { node: [input], update(value) { input.checked = isTable(value); } };
}

function module(id, field) {
  const other = field.module === "tasks" ? "workspaces" : "tasks";
  const control = segmented(field.label, { off: "Off", left: "Left", center: "Center", right: "Right" }, async (part) => {
    const bar = state.config.bar;
    const now = { left: bar.left ?? [], center: bar.center ?? ["tasks"], right: bar.right ?? [] };
    for (const [name, list] of Object.entries(now)) {
      let next = list.filter((each) => each !== field.module);
      // The workspaces come first when both share a part.
      if (name === part) next = next.includes(other) && field.module === "tasks" ? [...next, "tasks"] : [field.module, ...next];
      if (JSON.stringify(next) !== JSON.stringify(list)) await set("bar", [name], next);
    }
  });
  return { node: [control.node], update() { control.update(modules(state.config.bar)[field.module] ?? "off"); } };
}

function colorInput(id, field, label) {
  const live = gesture(id, field.path);
  let opacity = 100;
  const input = h("input", {
    type: "color", "aria-label": label,
    oninput: () => live.move(writeColor(input.value, opacity)),
    onchange: () => live.end(),
  });
  return {
    input,
    update(value) {
      const color = parseColor(value);
      // One that is not seen would stay so whatever the color picked.
      opacity = color?.opacity || 100;
      if (color && document.activeElement !== input) input.value = color.hex;
    },
  };
}

function paint(id, field) {
  const picker = colorInput(id, field, field.label);
  const swatch = h("label", { class: "swatch", title: "Pick a color" }, picker.input);
  const name = h("input", {
    type: "text", spellcheck: false, placeholder: "None", "aria-label": `${field.label}, as text`,
    onchange: () => {
      const typed = name.value.trim();
      // The opacity has its own box, and stays unless it is typed too.
      if (!typed) unset(id, field.path);
      else if (parseColor(typed) && typed.length <= 7) set(id, field.path, writeColor(parseColor(typed).hex, opacity.hidden ? 100 : opacity.valueAsNumber));
      else if (parseColor(typed) || css(resolve(typed))) set(id, field.path, typed);
      else { toast(`“${typed}” is not a color: write it as #1e1e2e, or as $name for a variable.`); render(); }
    },
    onkeydown: (event) => { if (event.key === "Enter") name.blur(); },
  });
  const opacity = h("input", {
    type: "number", class: "number", min: 0, max: 100, title: "Opacity, in percent", "aria-label": `${field.label}, opacity in percent`,
    onchange: () => { if (Number.isFinite(opacity.valueAsNumber)) set(id, field.path, writeColor(picker.input.value, opacity.valueAsNumber)); },
  });
  return {
    node: [swatch, name, opacity],
    update(value, raw) {
      picker.update(value);
      paintOn(swatch, value);
      const color = parseColor(value);
      if (document.activeElement !== name) name.value = typeof raw === "string" && !color ? raw : typeof raw === "string" && raw.startsWith("$") ? raw : color ? color.hex : "";
      name.placeholder = isTable(value) ? "Gradient" : "None";
      opacity.hidden = !color;
      if (color && document.activeElement !== opacity) opacity.value = color.opacity;
    },
  };
}

/** The colors of the theme, and any other. */
function swatches(id, field) {
  // One row of them, the one in use included.
  const used = JSON.stringify(at(state.config, [...base(id), ...field.path]));
  const inUse = (name) => JSON.stringify(resolve(`$${name}`)) === used;
  const names = Object.keys(state.raw?.vars ?? {}).filter((name) => css(resolve(`$${name}`)));
  names.sort((a, b) => inUse(b) - inUse(a));
  const buttons = names.slice(0, 5).map((name) => {
    const button = h("button", { class: "swatch", type: "button", title: name, "aria-label": name, onclick: () => set(id, field.path, `$${name}`) });
    return [name, button];
  });
  const picker = colorInput(id, field, "Another color");
  const other = h("label", { class: "swatch any", title: "Another color" }, picker.input);
  return {
    node: [h("div", { class: "swatches" }, buttons.map(([, button]) => button), other)],
    update(value, raw) {
      picker.update(value);
      let known = false;
      for (const [name, button] of buttons) {
        paintOn(button, resolve(`$${name}`));
        const same = raw === `$${name}` || (raw === undefined && JSON.stringify(value) === JSON.stringify(resolve(`$${name}`)));
        button.setAttribute("aria-pressed", String(same && !known));
        known ||= same;
      }
      other.setAttribute("aria-pressed", String(!known && Boolean(value)));
    },
  };
}

const CONTROLS = {
  number: slider, text, choice: choose, monitors, position: places, offset, flag, shadow, module, paint, swatches,
  size: (id, field) => text(id, field, parseSize),
};

/** What a control can show. Anything else, such as a table, is left to the File tab. */
function fits(field, control, value) {
  if (control.accepts) return control.accepts(value);
  // A table has a value for each side or corner: a slider would lose them.
  if (field.type === "number") return typeof value === "number" || value === "auto";
  if (["text", "size"].includes(field.type)) return !isTable(value) && !Array.isArray(value);
  return true;
}

function row(id, field, compact) {
  const control = CONTROLS[field.type](id, field, compact);
  const holder = h("div", { class: "control" }, control.node);
  const elsewhere = h("button", { type: "button", class: "elsewhere", onclick: () => show("file") }, "Set in the file");
  const reset = !compact && field.type !== "module"
    ? h("button", { type: "button", class: "reset", title: "Back to the default", "aria-label": `${field.label}: back to the default`, onclick: () => unset(id, field.path) }, icon("undo"))
    : null;
  const node = h("div", { class: "row" }, h("span", { class: "name" }, field.label), holder, elsewhere, reset);
  return {
    node,
    update() {
      const path = [...base(id), ...field.path];
      const raw = at(state.raw, path);
      const value = at(state.config, path) ?? field.or;
      const fit = fits(field, control, value);
      holder.hidden = !fit;
      elsewhere.hidden = fit;
      node.classList.toggle("set", raw !== undefined);
      if (fit) control.update(value, raw);
    },
  };
}

// ── Panels ──────────────────────────────────────────────────────────────────

const panels = { quick: { key: null, rows: [] }, all: { key: null, rows: [] } };

/** Builds a panel again only when it shows something else. */
function panel(name, node, build) {
  const current = panels[name];
  const id = view.panel === name ? view.selected : null;
  node.hidden = !id;
  if (!id) { current.key = null; return; }
  const list = id === "wallpaper" ? (state.raw?.wallpapers ?? []).length : 0;
  const key = JSON.stringify([id, state.monitors.length, Object.keys(state.raw?.vars ?? {}), list]);
  if (key !== current.key) {
    current.key = key;
    const { nodes, rows } = build(id);
    current.rows = rows;
    node.replaceChildren(...nodes);
    node.scrollTop = 0;
  }
  for (const each of current.rows) each.update();
}

const title = (id) => {
  const label = elements().find((element) => element.id === id)?.label ?? "";
  return id.startsWith("cards.") ? `${label[0]?.toUpperCase()}${label.slice(1)} card` : label;
};

/** "Bottom right, 12 from the edges". */
function whereabouts(id) {
  const value = at(state.config, base(id)) ?? {};
  if (id === "bar") return `${value.edge === "top" ? "Top" : "Bottom"} edge`;
  if (id.startsWith("bar.")) return "In the bar";
  if (id === "wallpaper") return "Behind everything";
  if (id === "behaviour") return "What WindUp does to Windows";
  if (id === "launcher") return `Opens with ${typeof value.keys === "string" ? value.keys : "Win+A"}`;
  const place = value.position ?? { clock: "top-center", cards: "top-left" }[kindOf(id)] ?? "top-right";
  const words = String(place).replace("-", " ");
  const margin = value.margin ?? 12;
  const text = words[0].toUpperCase() + words.slice(1);
  return typeof margin === "number" ? `${text}, ${margin} from the edges` : text;
}

const header = (id) => {
  const name = h("h2");
  const place = h("p");
  return {
    node: h("header", {}, h("div", {}, name, place), h("button", { type: "button", "aria-label": "Close", onclick: () => select(null) }, icon("close"))),
    update() {
      name.textContent = title(id);
      const shown = !ELEMENTS[kindOf(id)].quick || drawn(id) || !pictures.size;
      place.textContent = shown ? whereabouts(id) : `Not on display ${view.monitor}`;
    },
  };
};

function buildQuick(id) {
  const top = header(id);
  const rows = ELEMENTS[kindOf(id)].quick.map((field) => row(id, field, true));
  const footer = h("footer", {},
    h("button", { type: "button", onclick: () => select(id, "all") }, icon("tune"), "All settings"),
    h("button", { type: "button", onclick: () => removeElement(id) }, icon("delete"), "Remove"));
  return { nodes: [top.node, ...rows.map((each) => each.node), footer], rows: [top, ...rows] };
}

function buildAll(id) {
  const top = header(id);
  const { sections, note } = ELEMENTS[kindOf(id)];
  const rows = [top];
  const fields = h("div", { class: "fields" });
  if (note) fields.append(h("fieldset", {}, h("p", { class: "hint" }, note)));
  if (id === "bar" && state.raw?.bar?.override) {
    fields.append(h("fieldset", {}, h("p", { class: "hint" }, "Some displays have a bar of their own ([[bar.override]]): what it says wins there. It is edited in the File tab.")));
  }
  if (id === "wallpaper") fields.append(...wallpapers(rows));
  for (const section of sections) {
    const built = section.fields.map((field) => row(id, field, false));
    rows.push(...built);
    fields.append(h("fieldset", {}, h("legend", {}, section.title), built.map((each) => each.node), section.note && h("p", { class: "hint" }, section.note)));
  }
  const footer = [];
  if (/^(widgets|cards)\./.test(id)) footer.push(h("button", { class: "secondary", type: "button", onclick: () => duplicate(id) }, icon("content_copy"), "Duplicate"));
  if (!["wallpaper", "behaviour"].includes(id) && !id.startsWith("bar.")) {
    footer.push(h("button", { class: "secondary danger", type: "button", onclick: () => removeElement(id) }, icon("delete"), "Remove"));
  }
  return { nodes: [top.node, fields, footer.length ? h("footer", {}, footer) : ""], rows };
}

function wallpapers(rows) {
  const list = state.raw?.wallpapers ?? [];
  const sections = list.map((_, index) => {
    const id = `wallpapers.${index}`;
    const fields = [
      row(id, { path: ["file"], label: "File", type: "text", or: "" }, false),
      row(id, { path: ["monitors"], label: "Displays", type: "monitors", or: "all" }, false),
    ];
    rows.push(...fields);
    return h("fieldset", {}, h("legend", {}, list.length > 1 ? `Picture ${index + 1}` : "Picture"), fields.map((each) => each.node),
      h("div", { class: "row" },
        h("button", { class: "secondary", type: "button", onclick: () => send({ op: "pick-wallpaper", index }) }, icon("image"), "Choose…"),
        h("button", { class: "secondary danger", type: "button", onclick: () => send({ op: "remove", path: ["wallpapers", index] }) }, icon("delete"), "Remove")));
  });
  sections.push(h("fieldset", {},
    h("button", { class: "secondary", type: "button", onclick: () => send({ op: "pick-wallpaper", index: null }) }, icon("add"), "Add a picture…"),
    h("p", { class: "hint" }, "A display without a picture here keeps its Windows wallpaper. When two pictures are for the same display, the last one wins.")));
  return sections;
}

function removeElement(id) {
  select(null);
  send({ op: "remove", path: base(id) });
}

async function duplicate(id) {
  const [list, index] = base(id);
  const entry = structuredClone(state.raw[list][index]);
  if (entry.name) entry.name += " copy";
  await add(list, entry);
}

async function add(list, entry) {
  if (await send({ op: "add", list, entry })) select(`${list}.${state.raw[list].length - 1}`);
}

/** Next to the element, inside the canvas. */
function placeQuick() {
  const quick = $("quick");
  if (quick.hidden) return;
  const stage = $("stage").getBoundingClientRect();
  const desktop = $("desktop").getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = quick;
  const frame = drawn(view.selected)?.frame;
  const scale = desktop.width / monitor().width;
  let [x, y] = [desktop.right - stage.left - width - 10, desktop.top - stage.top + 10];
  if (frame) {
    const [left, top, wide, high] = frame.map((length) => length * scale);
    const above = top + high / 2 > desktop.height / 2;
    // Aligned with the side of the element that is nearest to the edge.
    x = desktop.left - stage.left + (left + wide / 2 > desktop.width / 2 ? left + wide - width : left);
    y = desktop.top - stage.top + (above ? top - height - 18 : top + high + 18);
  }
  quick.style.left = `${clamp(x, 0, Math.max(0, stage.width - width))}px`;
  quick.style.top = `${clamp(y, 0, Math.max(0, stage.height - height))}px`;
}

// ── The desktop ─────────────────────────────────────────────────────────────

const monitor = () => state.monitors.find((each) => each.number === view.monitor) ?? state.monitors[0];

function zoom() {
  const { width, height } = monitor();
  const stage = $("stage");
  return view.zoom ?? Math.max(0.1, Math.min(stage.clientWidth / width, (stage.clientHeight - 24) / height));
}

let drawing = false;
let again = false;

/** Asks for new pictures; at most one request at a time. */
async function draw() {
  again = true;
  if (drawing) return;
  drawing = true;
  while (again) {
    again = false;
    // With a mistake in the TOML there is nothing to draw: the last pictures stay.
    if (!state?.raw || !monitor() || view.tab !== "desktop") break;
    const scale = zoom() * devicePixelRatio;
    const notification = view.selected === "notifications";
    try {
      const response = await fetch("/preview", { method: "POST", body: JSON.stringify({ monitor: view.monitor, scale, notification, ...view.readings }) });
      if (!response.ok) throw new Error(await response.text());
      paintLayers(await response.arrayBuffer());
    } catch (error) {
      toast(`The preview could not be drawn: ${error.message ?? error}`);
      break;
    }
  }
  drawing = false;
}

function paintLayers(buffer) {
  const length = new DataView(buffer).getUint32(0, true);
  const list = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, length)));
  let start = 4 + length;
  pictures = new Map();
  for (const picture of list) {
    const [width, height] = picture.size;
    const bytes = width * height * 4;
    const canvas = h("canvas", { width, height });
    canvas.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(buffer, start, bytes), width, height), 0, 0);
    start += bytes;
    pictures.set(picture.id, { ...picture, canvas });
  }
  const layers = $("layers");
  const focused = document.activeElement?.dataset?.element;
  const buttons = [...pictures.values()].filter(({ id }) => id !== "notifications" || view.selected === id).map(({ id, frame }) => {
    const button = h("button", {
      type: "button", "aria-label": title(id),
      onclick: () => select(id), ondblclick: () => select(id, "all"),
      onmouseenter: () => outline($("hovered"), frame), onmouseleave: () => outline($("hovered"), null),
    });
    button.dataset.element = id;
    return [button, frame];
  });
  layers.replaceChildren(...[...pictures.values()].map(({ canvas }) => canvas), ...buttons.map(([button]) => button));
  layers.boxes = [...[...pictures.values()].map(({ canvas, bounds }) => [canvas, bounds]), ...buttons];
  if (focused) buttons.find(([button]) => button.dataset.element === focused)?.[0].focus({ preventScroll: true });
  outline($("hovered"), null);
  layout();
  renderElements();
  for (const each of [...panels.quick.rows, ...panels.all.rows]) each.update();
}

function box(node, [x, y, width, height], grow = 0) {
  const scale = zoom();
  Object.assign(node.style, {
    left: `${x * scale - grow}px`, top: `${y * scale - grow}px`, width: `${width * scale + 2 * grow}px`, height: `${height * scale + 2 * grow}px`,
  });
}

function outline(node, frame) {
  node.hidden = !frame;
  if (frame) box(node, frame, 4);
}

/** Puts everything of the canvas in its place. */
function layout() {
  if (!state || !monitor() || view.tab !== "desktop") return;
  const { width, height } = monitor();
  const scale = zoom();
  Object.assign($("desktop").style, { width: `${width * scale}px`, height: `${height * scale}px` });
  for (const [node, bounds] of $("layers").boxes ?? []) box(node, bounds);
  const chosen = view.selected && drawn(view.selected);
  outline($("outline"), chosen?.frame);
  if (chosen) {
    const radius = at(state.config, base(view.selected.startsWith("bar") ? "bar" : view.selected))?.radius;
    $("outline").style.borderRadius = `${typeof radius === "number" ? radius * scale + 4 : 8}px`;
  }
  $("zoom-value").textContent = `${Math.round(scale * 100)}%`;
  placeQuick();
}

let shownWallpaper = null;
function renderWallpaper() {
  const key = JSON.stringify([view.monitor, state.config?.wallpapers]);
  if (!state.config || key === shownWallpaper) return;
  shownWallpaper = key;
  $("wallpaper").src = `/wallpaper/${view.monitor}?${encodeURIComponent(key)}`;
}

// ── Everything around ───────────────────────────────────────────────────────

/** Replaces what is in `node`, unless it already looks like that: the focus stays. */
function fill(node, key, build) {
  const text = JSON.stringify(key);
  if (node.shown === text) return;
  node.shown = text;
  const focused = node.contains(document.activeElement) ? [...node.querySelectorAll("button")].indexOf(document.activeElement) : -1;
  node.replaceChildren(...build().filter(Boolean));
  if (focused >= 0) node.querySelectorAll("button")[focused]?.focus();
}

function render() {
  $("file-name").textContent = state.path.split(/[\\/]/).pop();
  $("file-name").title = state.path;
  $("undo").disabled = !state.canUndo;
  $("redo").disabled = !state.canRedo;
  const apply = $("apply");
  apply.disabled = Boolean(busy) || !state.changes || !state.raw;
  apply.textContent = busy === "apply" ? "Applying…" : state.changes ? `Apply ${plural(state.changes, "change")}` : "Apply";
  apply.title = !state.raw ? "The file has a mistake to fix first" : state.running ? "Saves the file and restarts WindUp" : "Saves the file and starts WindUp";
  renderStatus();
  renderNotices();
  renderDisplays();
  renderElements();
  renderText();
  if (view.tab !== "desktop" || !state.raw) { $("quick").hidden = $("inspector").hidden = true; panels.quick.key = panels.all.key = null; return; }
  const wide = $("inspector").hidden;
  panel("quick", $("quick"), buildQuick);
  panel("all", $("inspector"), buildAll);
  renderWallpaper();
  layout();
  // The inspector takes room from the canvas.
  if (wide !== $("inspector").hidden) draw();
}

function renderElements() {
  const list = elements();
  fill($("elements"), [list, view.selected, [...pictures.keys()], state.errors.length], () => {
    if (!state.raw) return [h("p", {}, "The file has a mistake. Fix it in the File tab.")];
    return list.map(({ id, label, icon: name, child }) => {
      const away = ELEMENTS[kindOf(id)].quick && pictures.size > 0 && !drawn(id);
      return h("button", {
        type: "button", class: [child && "child", away && "away"].filter(Boolean).join(" "), "aria-current": String(view.selected === id),
        title: away ? `Not on display ${view.monitor}` : undefined, onclick: () => select(id),
      }, icon(name), h("span", { class: "label" }, label), away && icon("visibility_off"));
    });
  });
}

function renderStatus() {
  fill($("status"), [state.running, busy, state.changes > 0], () => {
    const working = { apply: "Applying…", start: "Starting…", stop: "Stopping…", restart: "Restarting…" }[busy];
    const act = (op, label) => h("button", { class: "secondary", type: "button", disabled: Boolean(busy), onclick: () => run(op) }, label);
    return [
      h("h3", {}, h("span", { class: `dot ${state.running ? "on" : ""}` }), working ?? (state.running ? "WindUp is running" : "WindUp is stopped")),
      h("p", {}, state.running ? "Applying restarts it. Your windows stay open." : "Applying starts it with your changes."),
      h("div", {}, state.running ? [act("restart", "Restart"), act("stop", "Stop")] : act("start", "Start")),
    ];
  });
}

function renderNotices() {
  const build = () => [
    state.changedOutside && h("div", { class: "notice" }, icon("info"),
      h("span", {}, state.changes ? "Something else has changed the file. Reload it to go on: your own changes will be lost." : "Something else has changed the file."),
      h("button", { type: "button", onclick: () => send({ op: "reload" }) }, "Reload")),
    state.errors.length > 0 && h("div", { class: "notice error" }, icon("error"), h("span", { class: state.errors.some((error) => error.trim().includes("\n")) ? "mono" : "" }, state.errors.join("\n").trimEnd()),
      view.tab === "desktop" && h("button", { type: "button", onclick: () => show("file") }, "Open the file")),
  ];
  for (const id of ["notices", "file-notices"]) fill($(id), [state.changedOutside, state.changes > 0, state.errors, view.tab], build);
}

function renderDisplays() {
  fill($("displays"), [state.monitors, view.monitor], () => state.monitors.map(({ number }) =>
    h("button", { type: "button", ...pressed(number === view.monitor), onclick: () => { view.monitor = number; pictures = new Map(); render(); draw(); } }, icon("monitor"), `Display ${number}`)));
}

function buildReadings() {
  const levels = [["cpu", "Processor"], ["memory", "Memory"], ["volume", "Volume"]].map(([key, label]) => {
    const value = h("output");
    const range = h("input", { type: "range", min: 0, max: 100, value: view.readings[key], oninput: () => { view.readings[key] = range.valueAsNumber; show(); draw(); } });
    const show = () => { value.textContent = `${range.value}%`; range.style.setProperty("--part", `${range.value}%`); };
    show();
    return h("label", {}, label, range, value);
  });
  const media = segmented("Media", { playing: "Playing", idle: "Idle" }, (value) => { view.readings.playing = value === "playing"; media.update(value); draw(); });
  media.update("playing");
  $("readings").replaceChildren(h("h2", {}, "Try the readings"), ...levels, h("label", {}, "Media", media.node));
}

// ── The File tab ────────────────────────────────────────────────────────────

let typing = null;
let session = 0;

function renderText() {
  $("file-path").textContent = state.path;
  const area = $("text");
  // What is being typed is newer than the answer.
  if (typing === null && area.value !== state.text) area.value = state.text;
  const lines = area.value.split("\n").length;
  fill($("lines"), lines, () => [Array.from({ length: lines }, (_, index) => index + 1).join("\n")]);
  $("lines").scrollTop = area.scrollTop;
}

/** Sends what was typed, now. */
function flush() {
  if (typing === null) return chain;
  clearTimeout(typing);
  typing = null;
  return send({ op: "text", text: $("text").value, gesture: `typing ${session}` });
}

$("text").addEventListener("input", () => {
  clearTimeout(typing);
  typing = setTimeout(flush, 350);
});
$("text").addEventListener("focus", () => { session += 1; });
$("text").addEventListener("blur", flush);
$("text").addEventListener("scroll", () => { $("lines").scrollTop = $("text").scrollTop; });

// ── Actions ─────────────────────────────────────────────────────────────────

function show(tab) {
  flush();
  view.tab = tab;
  for (const name of ["desktop", "file"]) {
    $(`${name}-view`).hidden = name !== tab;
    $(`tab-${name}`).setAttribute("aria-selected", String(name === tab));
  }
  if (!state) return;
  render();
  if (tab === "desktop") draw();
}

async function run(op) {
  if (busy) return false;
  await flush();
  busy = op;
  render();
  const done = await send({ op });
  busy = null;
  render();
  return done;
}

let toastTimer = null;
function toast(message) {
  clearTimeout(toastTimer);
  const close = () => { $("toast").hidden = true; };
  $("toast").replaceChildren(icon("warning"), h("span", {}, message), h("button", { type: "button", "aria-label": "Close", onclick: close }, icon("close")));
  $("toast").hidden = false;
  toastTimer = setTimeout(close, 12000);
}

function openMenu() {
  const config = state?.config;
  if (!config) return;
  const item = (name, label, action) => h("button", { type: "button", role: "menuitem", onclick: () => { closeMenu(); action(); } }, icon(name), label);
  const single = (id) => !config[id] && item(ELEMENTS[id].icon, ELEMENTS[id].label, async () => { if (await send({ op: "set", path: [id], value: {} })) select(id); });
  const once = ["bar", "clock", "notifications", "launcher"].map(single).filter(Boolean);
  const card = { name: "card", position: "top-left", padding: 14, radius: 14, background: "#1e1e2ecc", foreground: "#ffffff", text: "{time.hour}:{time.minute}" };
  $("menu").replaceChildren(
    ...(once.length ? [h("h3", {}, "Elements"), ...once] : []),
    h("h3", {}, "Cards"), item("speed", "Card", () => add("cards", card)),
    h("h3", {}, "Widgets"), ...Object.entries(KINDS).map(([kind, [label, name]]) => item(name, label, () => add("widgets", { kind }))));
  const anchor = $("add").getBoundingClientRect();
  Object.assign($("menu").style, { left: `${anchor.left}px`, top: `${anchor.bottom + 4}px` });
  $("menu").hidden = false;
  $("menu").querySelector("button").focus();
}
const closeMenu = () => { $("menu").hidden = true; };

/** Also called by the program, for Alt+F4 and the taskbar. */
window.askToClose = async () => {
  await flush();
  if (!state?.changes) return post("quit");
  if (!$("closing").open) $("closing").showModal();
};
$("closing").addEventListener("click", async ({ target }) => {
  const answer = target.closest("button")?.value;
  if (!answer) return;
  $("closing").close(answer);
  if (answer === "discard" || (answer === "apply" && (await run("apply")))) post("quit");
});
$("closing").addEventListener("close", () => post("stay"));

$("undo").onclick = async () => { await flush(); send({ op: "undo" }); };
$("redo").onclick = async () => { await flush(); send({ op: "redo" }); };
$("apply").onclick = () => run("apply");
$("reload").onclick = () => { clearTimeout(typing); typing = null; send({ op: "reload" }); };
$("add").onclick = () => ($("menu").hidden ? openMenu() : closeMenu());
for (const tab of document.querySelectorAll("[data-tab]")) tab.onclick = () => show(tab.dataset.tab);

function setZoom(value) {
  view.zoom = value;
  layout();
  draw();
}
$("zoom-out").onclick = () => setZoom(clamp(zoom() / 1.15, 0.1, 3));
$("zoom-in").onclick = () => setZoom(clamp(zoom() * 1.15, 0.1, 3));
$("zoom-value").onclick = () => setZoom(null);
$("wallpaper").onload = () => { $("wallpaper").hidden = false; };
$("wallpaper").onerror = () => { $("wallpaper").hidden = true; };
$("scroller").addEventListener("scroll", placeQuick);
$("scroller").addEventListener("click", ({ target }) => { if (!target.closest("button")) select(null); });

let resizing = null;
new ResizeObserver(() => {
  layout();
  clearTimeout(resizing);
  resizing = setTimeout(draw, 120);
}).observe($("stage"));

document.addEventListener("pointerdown", ({ target }) => { if (!target.closest("#menu, #add")) closeMenu(); });
document.addEventListener("contextmenu", (event) => { if (!event.target.closest("input, textarea")) event.preventDefault(); });
document.addEventListener("keydown", (event) => {
  const editing = event.target.closest("textarea, input:not([type=range], [type=checkbox], [type=color])");
  const key = event.key.toLowerCase();
  if (key === "escape") {
    if (!$("menu").hidden) { closeMenu(); $("add").focus(); } else if (!$("closing").open) select(null);
  } else if (event.ctrlKey && !editing && (key === "z" || key === "y")) {
    event.preventDefault();
    $(key === "y" || event.shiftKey ? "redo" : "undo").click();
  } else if (!$("menu").hidden && (key === "arrowdown" || key === "arrowup")) {
    event.preventDefault();
    const items = [...$("menu").querySelectorAll("button")];
    const next = items.indexOf(document.activeElement) + (key === "arrowdown" ? 1 : -1);
    items.at(next % items.length).focus();
  }
});

// ── The window, which has no frame ──────────────────────────────────────────

$("titlebar").addEventListener("mousedown", (event) => {
  if (event.button !== 0 || event.target.closest("button")) return;
  post(event.detail === 2 ? "maximize" : "drag");
});
document.querySelector("[data-window=minimize]").onclick = () => post("minimize");
document.querySelector("[data-window=maximize]").onclick = () => post("maximize");
document.querySelector("[data-window=close]").onclick = window.askToClose;
new MutationObserver(() => {
  $("maximize-icon").textContent = document.documentElement.classList.contains("maximized") ? "filter_none" : "crop_square";
}).observe(document.documentElement, { attributeFilter: ["class"] });

const EDGES = {
  n: ["ns", { top: 0, left: 8, right: 8, height: 4 }], s: ["ns", { bottom: 0, left: 8, right: 8, height: 4 }],
  w: ["ew", { left: 0, top: 8, bottom: 8, width: 4 }], e: ["ew", { right: 0, top: 8, bottom: 8, width: 4 }],
  nw: ["nwse", { top: 0, left: 0, width: 8, height: 8 }], ne: ["nesw", { top: 0, right: 0, width: 8, height: 8 }],
  sw: ["nesw", { bottom: 0, left: 0, width: 8, height: 8 }], se: ["nwse", { bottom: 0, right: 0, width: 8, height: 8 }],
};
for (const [side, [cursor, place]] of Object.entries(EDGES)) {
  const edge = h("div", { class: "edge", onmousedown: (event) => { if (event.button === 0) post(`resize-${side}`); } });
  edge.style.cursor = `${cursor}-resize`;
  for (const [key, value] of Object.entries(place)) edge.style[key] = `${value}px`;
  document.body.append(edge);
}

// ── Start ───────────────────────────────────────────────────────────────────

buildReadings();
show("desktop");
send({ op: "state" });
// WindUp may be stopped, or the file changed, from somewhere else.
setInterval(() => { if (!document.hidden && !busy && !pumping) send({ op: "state" }); }, 2000);
// The clock of the preview.
setInterval(() => { if (!document.hidden) draw(); }, 20000);
