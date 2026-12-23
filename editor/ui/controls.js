// The controls of the panels.
//
// A control is `{ node, update(value, raw) }`. It is built once and then updated, so that an
// answer of the program never takes away the slider or the text the user is holding.

import { CONTENTS, READINGS } from "./fields.js";
import {
  $, VARIABLE, app, at, clamp, css, edit, gesture, h, icon, isTable, paintNames, paintOn, parseColor, resolve, same, send, toast, trying, withOpacity, writeColor, demo, endTrial, keepTrial, setDemo, startTrial, tried,
} from "./core.js";
import { t } from "./i18n.js";
import { contentOf, frameOf, look, modules, parts, placeName } from "./elements.js";

const set = (target, key, value) => edit([[...target.path, ...key], value]);
const unset = (target, key) => edit([[...target.path, ...key], undefined]);
const focused = (input) => document.activeElement === input;
const leave = (event) => { if (event.key === "Enter") event.target.blur(); };

// ── Numbers ─────────────────────────────────────────────────────────────────

function slide(range, value) {
  range.value = value;
  range.style.setProperty("--part", `${clamp(((value - range.min) / (range.max - range.min)) * 100, 0, 100)}%`);
}

const SIDES = {
  box: [["top", "Top"], ["right", "Right"], ["bottom", "Bottom"], ["left", "Left"]],
  corners: [["top_left", "Top left"], ["top_right", "Top right"], ["bottom_left", "Bottom left"], ["bottom_right", "Bottom right"]],
};

function number(target, field, compact) {
  const live = gesture();
  const path = [...target.path, ...field.path];
  const range = h("input", {
    type: "range", min: field.min, max: field.max, step: field.step ?? 1, "aria-label": field.label,
    oninput: () => { show(range.valueAsNumber); live.move([path, range.valueAsNumber]); },
    onchange: () => live.end(),
  });
  const exact = h("input", {
    type: "number", class: "number", step: "any", "aria-label": t("{name}, exact value", { name: field.label }), onkeydown: leave,
    onchange: () => { if (Number.isFinite(exact.valueAsNumber)) set(target, field.path, exact.valueAsNumber); },
  });
  const show = (value, automatic) => {
    range.max = Math.max(field.max, value);
    slide(range, value);
    if (focused(exact)) return;
    exact.value = automatic ? "" : value;
    exact.placeholder = automatic ? "auto" : "";
  };
  const sides = SIDES[field.sides]?.map(([side, name]) => [side, t(name)]);
  const single = h("div", { class: "together" }, range, exact);
  if (!sides) return { node: [single], update };

  const each = sides.map(([side, name]) => {
    const input = h("input", {
      type: "number", min: 0, step: "any", title: name, "aria-label": `${field.label}, ${name.toLowerCase()}`, onkeydown: leave,
      onchange: () => set(target, field.path, Object.fromEntries(each.map(([key, other]) => [key, other.valueAsNumber || 0]))),
    });
    return [side, input];
  });
  const apart = h("div", { class: `apart ${field.sides}` }, each.map(([, input]) => input));
  let now = 0;
  const split = h("button", {
    type: "button", class: "split", onclick: () => set(target, field.path, isTable(now) ? Math.max(0, ...Object.values(now)) : Object.fromEntries(sides.map(([side]) => [side, now]))),
  }, icon("crop_free"));
  return {
    node: [single, apart, split],
    update(value, raw) {
      now = value;
      const many = isTable(value);
      single.hidden = many;
      apart.hidden = !many;
      split.title = many ? t("The same everywhere") : field.sides === "box" ? t("Each side on its own") : t("Each corner on its own");
      split.setAttribute("aria-label", `${field.label}: ${split.title.toLowerCase()}`);
      split.setAttribute("aria-pressed", String(many));
      if (many) for (const [side, input] of each) { if (!focused(input)) input.value = value[side] ?? 0; } else update(value, raw);
    },
  };

  function update(value) {
    if (range.matches(":active")) return;
    if (typeof value === "number") return show(value);
    const frame = frameOf(target.id);
    show(frame ? Math.round(field.path[0] === "width" ? frame[2] : frame[3]) : field.min, true);
  }
}

function amount(target, field) {
  const input = h("input", {
    type: "number", step: "any", placeholder: field.hint, "aria-label": field.label, onkeydown: leave,
    onchange: () => (Number.isFinite(input.valueAsNumber) ? set(target, field.path, input.valueAsNumber) : unset(target, field.path)),
  });
  return { node: [input], update(value) { if (!focused(input)) input.value = value ?? ""; } };
}

function offset(target, field) {
  const inputs = [["right", "Moved right"], ["down", "Moved down"]].map(([way, name]) => h("input", {
    type: "number", title: t(way), "aria-label": t(name), onkeydown: leave,
    onchange: () => {
      const values = inputs.map((input) => input.valueAsNumber || 0);
      if (values.some(Boolean)) set(target, field.path, values); else unset(target, field.path);
    },
  }));
  return {
    node: inputs,
    accepts: (value) => Array.isArray(value) && value.length === 2,
    update(value) { inputs.forEach((input, index) => { if (!focused(input)) input.value = value[index]; }); },
  };
}

// ── Texts ───────────────────────────────────────────────────────────────────

let lists = 0;
function suggestions(input, values) {
  const list = h("datalist", { id: `list-${++lists}` }, values.map((value) => h("option", { value })));
  input.setAttribute("list", list.id);
  return list;
}

function text(target, field, compact, parse = (typed) => typed) {
  const input = h("input", {
    type: "text", placeholder: field.hint ?? "", class: field.glyph && "glyph", spellcheck: false, "aria-label": field.label, onkeydown: leave, onchange: commit,
  });
  function commit() {
    const typed = parse(input.value);
    // An empty text is one too; elsewhere it means the default.
    if (typed === "" && field.path[0] !== "text" && field.path[0] !== "placeholder") unset(target, field.path);
    else if (typed !== look(target, field.path).raw) set(target, field.path, typed);
  }
  const extra = [];
  if (field.suggest) extra.push(suggestions(input, field.suggest));
  if (field.fonts) fontList(target, field, input);
  if (field.readings) {
    extra.push(insertReading(target, (reading) => {
      const place = input.selectionStart ?? input.value.length;
      input.value = input.value.slice(0, place) + reading + input.value.slice(input.selectionEnd ?? place);
      commit();
    }));
  }
  return { node: [input, ...extra], update(value) { if (!focused(input)) input.value = value ?? ""; } };
}

let fontsOf = null;
export function closeFonts(chosen) {
  if (!fontsOf) return;
  fontsOf.setAttribute("aria-expanded", "false");
  fontsOf = null;
  $("fonts").hidden = true;
  if (chosen === true) keepTrial(); else endTrial();
}

/** The installed fonts under the input, each with a sample. The focus stays in the input. */
function fontList(target, field, input) {
  const list = $("fonts");
  let current = null;
  const choose = (name) => { input.value = name; closeFonts(true); set(target, field.path, name); };
  const edits = (name) => ({ edits: [[[...target.path, ...field.path], name]] });
  const mark = (option) => {
    current?.setAttribute("aria-selected", "false");
    current = option;
    current?.setAttribute("aria-selected", "true");
    current?.scrollIntoView({ block: "nearest" });
  };
  const open = (typed = "") => {
    const names = app.fonts.filter((name) => name.toLowerCase().includes(typed.toLowerCase()));
    if (!names.length) return closeFonts();
    current = null;
    list.replaceChildren(...names.map((name) => {
      const sample = h("span", { class: "sample" }, "Aa 12:45");
      sample.style.fontFamily = `"${name.replaceAll('"', "")}"`;
      // The input keeps the focus.
      const option = h("div", { role: "option", onpointerdown: (event) => event.preventDefault(), onclick: () => choose(name) }, h("span", {}, name), sample);
      option.name = name;
      return trying(option, () => edits(name));
    }));
    list.hidden = false;
    fontsOf = input;
    input.setAttribute("aria-expanded", "true");
    const near = input.getBoundingClientRect();
    list.style.left = `${clamp(near.right - list.offsetWidth, 8, innerWidth)}px`;
    list.style.top = `${near.bottom + 4 + list.offsetHeight > innerHeight - 8 ? near.top - 4 - list.offsetHeight : near.bottom + 4}px`;
    mark([...list.children].find(({ name }) => name === (typed || input.value)));
  };
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-expanded", "false");
  input.setAttribute("aria-controls", "fonts");
  input.addEventListener("click", () => { if (fontsOf !== input) open(); });
  input.addEventListener("input", () => open(input.value));
  input.addEventListener("blur", closeFonts);
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (fontsOf !== input) return open();
      const all = [...list.children];
      mark(all.at((all.indexOf(current) + (event.key === "ArrowDown" ? 1 : current ? -1 : 0)) % all.length));
      startTrial(() => edits(current.name));
    } else if (fontsOf === input && event.key === "Enter" && current) {
      event.stopImmediatePropagation();
      choose(current.name);
    }
    // Before the one that leaves the input on Enter.
  }, { capture: true });
}

/** What an input of the kind `size` holds: a number, or `auto`, `fill`, `50%`. */
const size = (target, field, compact) => text(target, field, compact, (typed) => (/^\d+(\.\d+)?$/.test(typed.trim()) ? Number(typed) : typed.trim()));

/** Names of readings, for a card or for the one reading of a widget. */
function insertReading(target, insert) {
  const widget = target.path[0] === "widgets" && (look(target, ["kind"]).value ?? "cpu");
  const groups = Object.entries(READINGS).filter(([kind]) => !widget || kind === widget).map(([kind, names]) =>
    h("optgroup", { label: kind }, names.map((name) => h("option", { value: widget ? `{${name}}` : `{${kind === "disk" ? "disk.C" : kind}.${name}}` }, name.replace("_", " ")))));
  const select = h("select", {
    class: "insert", title: t("Insert a reading"), "aria-label": t("Insert a reading"),
    onchange: () => { insert(select.value); select.value = ""; },
  }, h("option", { value: "" }, "+"), groups);
  return select;
}

/** Asks for a file, to write at `path` or as another wallpaper. */
export const pickPicture = (path) => send({ op: "pick-picture", path, title: t("Choose a wallpaper"), pictures: t("Pictures") });

function picture(target, field) {
  const control = text(target, field);
  const choose = h("button", { type: "button", class: "square", title: t("Choose a file"), "aria-label": t("Choose a file"), onclick: () => pickPicture([...target.path, ...field.path]) }, icon("folder"));
  return { node: [...control.node, choose], update: control.update };
}

// ── Choices ─────────────────────────────────────────────────────────────────

/** `edits` tells what a choice would write, to show it under the pointer. */
export function segmented(label, options, choose, edits) {
  const buttons = Object.entries(options).map(([value, name]) => [value, h("button", { type: "button", onclick: () => choose(value) }, name)]);
  if (edits) for (const [value, node] of buttons) trying(node, () => ({ edits: edits(value) }));
  return {
    node: h("div", { class: "segmented", role: "group", "aria-label": label }, buttons.map(([, each]) => each)),
    update(value) { for (const [each, node] of buttons) node.setAttribute("aria-pressed", String(each === value)); },
  };
}

function dropdown(label, options, choose) {
  const select = h("select", { "aria-label": label, onchange: () => choose(select.value) }, Object.entries(options).map(([value, name]) => h("option", { value }, name)));
  return { node: [select], update(value) { select.value = value; } };
}

function choice(target, field) {
  const names = Array.isArray(field.options) ? field.options.map((option) => [option, option[0].toUpperCase() + option.slice(1)]) : Object.entries(field.options);
  const options = Object.fromEntries(names.map(([value, name]) => [value, t(name)]));
  if (Object.values(options).join("").length <= 20) {
    const group = segmented(field.label, options, (value) => set(target, field.path, value), (value) => [[[...target.path, ...field.path], value]]);
    return { node: [group.node], update: group.update };
  }
  return dropdown(field.label, options, (value) => set(target, field.path, value));
}

function monitors(target, field) {
  const names = { all: t("All displays"), primary: t("The main one"), others: t("All but the main one") };
  for (const { number } of app.state.monitors) names[number] = t("Display {number}", { number });
  const control = dropdown(field.label, names, (value) => set(target, field.path, /^\d+$/.test(value) ? Number(value) : value));
  return { node: control.node, accepts: (value) => String(value) in names, update: (value) => control.update(String(value)) };
}

function position(target, field) {
  const all = ["top", "bottom"].flatMap((y) => ["left", "center", "right"].map((x) => `${y}-${x}`));
  // From one corner to another, what it was moved by makes no sense.
  const edits = (place) => [[[...target.path, ...field.path], place], [[...target.path, "offset"], undefined]];
  const cells = all.map((place) => trying(h("button", {
    type: "button", title: placeName(place), "aria-label": placeName(place), onclick: () => edit(...edits(place)),
  }), () => ({ edits: edits(place) })));
  return {
    node: [h("div", { class: "places", role: "group", "aria-label": field.label }, cells)],
    update(value) { cells.forEach((cell, index) => cell.setAttribute("aria-pressed", String(all[index] === value))); },
  };
}

const toggleInput = (label, onchange) => h("input", { type: "checkbox", class: "switch", role: "switch", "aria-label": label, onchange });

function flag(target, field) {
  const input = toggleInput(field.label, () => set(target, field.path, input.checked));
  return { node: [input], update(value) { input.checked = value === true; } };
}

/** A table that is there or not. */
function toggle(target, field) {
  const input = toggleInput(field.label, () => (input.checked ? set(target, field.path, field.on) : unset(target, field.path)));
  return { node: [input], update(value) { input.checked = isTable(value); } };
}

function module(target, field) {
  const other = field.module === "tasks" ? "workspaces" : "tasks";
  const bar = () => ({ ...app.state.config.bar, ...at(app.state.config, target.path) });
  const moved = (part) => {
    const edits = [];
    for (const [name, list] of Object.entries(parts(bar()))) {
      let next = list.filter((each) => each !== field.module);
      // The workspaces come first when both share a part.
      if (name === part) next = next.includes(other) && field.module === "tasks" ? [...next, "tasks"] : [field.module, ...next];
      if (!same(next, list)) edits.push([[...target.path, name], next]);
    }
    return edits;
  };
  const control = segmented(field.label, { off: t("Off"), left: t("Left"), center: t("Center"), right: t("Right") }, (part) => {
    const edits = moved(part);
    if (edits.length) edit(...edits);
  }, moved);
  return { node: [control.node], update() { control.update(modules(bar())[field.module] ?? "off"); } };
}

/** What a block shows. The text or the picture it had goes in the group it becomes. */
function contents(target) {
  const START = { text: { text: t("Text") }, image: { image: "media.cover", width: 48, height: 48 }, gauge: { gauge: "cpu", width: 100, height: 6, radius: 3 }, ring: { ring: "cpu", width: 44, height: 44 }, shape: { width: 40, height: 40 } };
  const control = dropdown(t("Shows"), Object.fromEntries(Object.entries(CONTENTS).map(([key, name]) => [key, t(name)])), (to) => {
    const from = contentOf(target.id);
    const old = look(target, [from]).raw;
    const values = to === "group" ? { children: old === undefined ? [] : [{ [from]: old }] } : START[to];
    const gone = ["text", "image", "gauge", "ring", "children"].filter((key) => !(key in values));
    // The size it was given for what it showed goes too, unless it was changed since.
    const SHAPE = ["width", "height", "radius"];
    gone.push(...SHAPE.filter((key) => key in (START[from] ?? {}) && START[from][key] === look(target, [key]).raw && !(key in values)));
    const kept = (key) => look(target, [key]).value !== undefined && START[from]?.[key] !== look(target, [key]).raw;
    const edits = Object.entries(values).filter(([key]) => !SHAPE.includes(key) || !kept(key));
    edit(...gone.map((key) => [[...target.path, key], undefined]), ...edits.map(([key, value]) => [[...target.path, key], value]));
  });
  return { node: control.node, update() { control.update(contentOf(target.id)); } };
}

function styles(target, field) {
  const names = Object.keys(app.state.raw?.styles ?? {}).filter((name) => !(target.path[0] === "styles" && target.path[1] === name));
  let used = [];
  const edits = (name) => {
    const next = used.includes(name) ? used.filter((each) => each !== name) : [...used, name];
    return [[[...target.path, ...field.path], next.length > 1 ? next : next[0]]];
  };
  const chips = names.map((name) => trying(h("button", { type: "button", class: "chip", onclick: () => edit(...edits(name)) }, name), () => ({ edits: edits(name) })));
  return {
    node: [h("div", { class: "chips" }, chips)],
    update(_, raw) {
      used = [raw ?? []].flat();
      chips.forEach((chip, index) => chip.setAttribute("aria-pressed", String(used.includes(names[index]))));
    },
  };
}

// ── Paints ──────────────────────────────────────────────────────────────────

function opacityInput(label, change) {
  const input = h("input", {
    type: "number", class: "number", min: 0, max: 100, title: t("Opacity, in percent"), "aria-label": t("{name}, opacity in percent", { name: label }), onkeydown: leave,
    onchange: () => { if (Number.isFinite(input.valueAsNumber)) change(clamp(input.valueAsNumber, 0, 100)); },
  });
  return input;
}

function paint(target, field) {
  let raw;
  const swatch = h("button", { type: "button", class: "swatch", title: t("Edit"), "aria-label": t("{name}: edit the color", { name: field.label }), onclick: () => openPaint(swatch, target, field) });
  const name = h("input", {
    type: "text", spellcheck: false, "aria-label": t("{name}, as text", { name: field.label }), onkeydown: leave,
    onchange: () => {
      const typed = name.value.trim();
      const color = parseColor(typed);
      // The opacity has its own box, and stays unless it is typed too.
      if (!typed) unset(target, field.path);
      else if (color && typed.length <= 7) set(target, field.path, writeColor(color.hex, opacity.hidden ? 100 : opacity.valueAsNumber));
      else if (color || css(resolve(typed))) set(target, field.path, typed);
      else { toast(t("“{text}” is not a color: write it as #1e1e2e, or as $name for a variable.", { text: typed })); app.render(); }
    },
  });
  const opacity = opacityInput(field.label, (value) => set(target, field.path, withOpacity(raw ?? look(target, field.path).value ?? field.or, value)));
  return {
    node: [swatch, name, opacity],
    update(value, written) {
      raw = written;
      paintOn(swatch, value);
      const color = parseColor(value);
      if (!focused(name)) name.value = typeof written === "string" && written.startsWith("$") ? written : color ? color.hex : "";
      name.placeholder = isTable(value) ? t("Gradient") : t("None");
      opacity.hidden = !color;
      if (color && !focused(opacity)) opacity.value = color.opacity;
    },
  };
}

/** The paints of the theme, and any other. */
function swatches(target, field) {
  // One row of them, the one in use included.
  const now = look(target, field.path).value;
  const inUse = (name) => same(resolve(`$${name}`), now);
  const names = paintNames().sort((a, b) => inUse(b) - inUse(a)).slice(0, 5);
  const buttons = names.map((name) => trying(h("button", { class: "swatch", type: "button", title: name, "aria-label": name, onclick: () => set(target, field.path, `$${name}`) }),
    () => ({ edits: [[[...target.path, ...field.path], `$${name}`]] })));
  const other = h("button", { class: "swatch any", type: "button", title: t("Another color"), "aria-label": t("Another color"), onclick: () => openPaint(other, target, field) });
  return {
    node: [h("div", { class: "swatches" }, buttons, other)],
    update(value) {
      let known = false;
      buttons.forEach((each, index) => {
        paintOn(each, resolve(`$${names[index]}`));
        const chosen = !known && value !== null && same(value, resolve(`$${names[index]}`));
        each.setAttribute("aria-pressed", String(chosen));
        known ||= chosen;
      });
      const own = !known && Boolean(css(value));
      other.classList.toggle("any", !own);
      if (own) paintOn(other, value); else other.style.background = "";
      other.setAttribute("aria-pressed", String(own));
    },
  };
}

let popover = null;

export function closePaint() {
  popover = null;
  $("paint").hidden = true;
}

/** Called after each answer of the program. */
export function updatePaint() {
  if (!popover) return;
  if (!popover.anchor.isConnected) return closePaint();
  const { target, field } = popover;
  const { raw, value } = look(target, field.path);
  const now = value ?? field.or;
  const mode = parseColor(now) ? "color" : css(now) ? "gradient" : "none";
  const key = JSON.stringify([mode, mode === "gradient" && now.gradient.length, paintNames(field.plain), typeof raw === "string"]);
  if (key !== popover.key) {
    popover.key = key;
    popover.parts = buildPaint(mode, now);
  }
  for (const update of popover.parts) update(now, raw ?? now);
}

export function openPaint(anchor, target, field) {
  if (popover?.anchor === anchor) return closePaint();
  popover = { anchor, target, field };
  const node = $("paint");
  node.hidden = false;
  updatePaint();
  const near = anchor.getBoundingClientRect();
  const panel = anchor.closest("#quick, #inspector").getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = node;
  // Beside the panel, on the side that has room.
  const x = panel.right + width + 16 < innerWidth ? panel.right + 8 : panel.left - width - 8;
  node.style.left = `${clamp(x, 8, innerWidth - width - 8)}px`;
  node.style.top = `${clamp(near.top - 40, 54, innerHeight - height - 8)}px`;
}

/** Fills the popover; returns what updates its parts. */
function buildPaint(mode, first) {
  const { target, field } = popover;
  const path = [...target.path, ...field.path];
  const live = gesture();
  const updates = [];
  const current = () => { const { raw, value } = look(target, field.path); return raw ?? value ?? field.or; };
  const write = (value) => edit([path, value]);

  /** A color, its opacity and, in a gradient, its place. */
  const colorBox = (read, change, more = []) => {
    const input = h("input", { type: "color", "aria-label": t("Color"), oninput: () => change(writeColor(input.value, parseColor(resolve(read()))?.opacity || 100), true), onchange: () => live.end() });
    const swatch = h("label", { class: "swatch wide", title: t("Pick a color") }, input);
    const range = h("input", { type: "range", min: 0, max: 100, title: t("Opacity"), "aria-label": t("Opacity"), oninput: () => change(withOpacity(read(), range.valueAsNumber), true), onchange: () => live.end() });
    const exact = opacityInput(t("Color"), (value) => change(withOpacity(read(), value), false));
    updates.push(() => {
      const value = resolve(read());
      const color = parseColor(value) ?? { hex: "#ffffff", opacity: 100 };
      paintOn(swatch, value);
      if (!focused(input)) input.value = color.hex;
      if (!range.matches(":active")) slide(range, color.opacity);
      if (!focused(exact)) exact.value = color.opacity;
    });
    return h("div", { class: "color" }, swatch, range, exact, more);
  };

  const modes = segmented(t("Kind"), { ...(field.or === null && { none: t("None") }), color: t("Color"), ...(!field.plain && { gradient: t("Gradient") }) }, (to) => {
    if (to === mode) return;
    const base = resolve(current());
    if (to === "none") write(undefined);
    else if (to === "color") write((typeof base?.gradient?.[0] === "string" ? base.gradient[0] : base?.gradient?.[0]?.color) ?? "#58d3ee");
    else write({ gradient: [parseColor(base) ? base : "#58d3ee", "#c79bff"], angle: 90 });
  });
  modes.update(mode);
  const nodes = [h("header", {}, h("h2", {}, field.label), h("button", { type: "button", class: "plain", "aria-label": t("Close"), onclick: closePaint }, icon("close"))), modes.node];

  if (mode === "color") {
    nodes.push(colorBox(current, (value, moving) => { if (moving) live.move([path, value]); else write(value); }));
  }
  if (mode === "gradient") {
    /** Written out: a variable is not changed from here. */
    const own = () => { const value = current(); return isTable(value) ? value : resolve(value); };
    const stops = () => own().gradient.map((stop) => (typeof stop === "string" ? { color: stop } : stop));
    const change = (next, moving) => {
      const value = { ...own(), gradient: next.map((stop) => (stop.at === undefined ? stop.color : { color: stop.color, at: stop.at })) };
      if (moving) live.move([path, value]); else write(value);
    };
    const bar = h("div", { class: "strip" });
    updates.push((value) => paintOn(bar, { ...value, angle: 90, shape: "linear" }));
    nodes.push(bar);
    const count = first.gradient.length;
    const spread = (list) => list.map((stop, index) => ({ ...stop, at: stop.at ?? Math.round((index / (list.length - 1)) * 100) }));
    for (let index = 0; index < count; index += 1) {
      const place = h("input", {
        type: "number", class: "number", min: 0, max: 100, title: t("Place, in percent"), "aria-label": t("Place of color {number}, in percent", { number: index + 1 }), onkeydown: leave,
        onchange: () => change(spread(stops()).map((stop, other) => (other === index ? { ...stop, at: clamp(place.valueAsNumber || 0, 0, 100) } : stop))),
      });
      updates.push(() => { if (!focused(place)) place.value = spread(stops())[index]?.at ?? 0; });
      const remove = h("button", { type: "button", class: "plain", disabled: count <= 2, title: t("Remove"), "aria-label": t("Remove color {number}", { number: index + 1 }), onclick: () => change(stops().filter((_, other) => other !== index)) }, icon("close"));
      nodes.push(colorBox(() => stops()[index]?.color, (color, moving) => change(stops().map((stop, other) => (other === index ? { ...stop, color } : stop)), moving), [place, remove]));
    }
    const angle = h("input", { type: "range", min: 0, max: 360, step: 5, "aria-label": t("Angle"), oninput: () => live.move([path, { ...own(), angle: angle.valueAsNumber }]), onchange: () => live.end() });
    const degrees = h("output");
    const angles = h("div", { class: "row" }, h("span", { class: "name" }, t("Angle")), angle, degrees);
    const shape = segmented(t("Shape"), { linear: t("Straight"), radial: t("Round") }, (value) => write({ ...own(), shape: value }));
    updates.push((value) => {
      if (!angle.matches(":active")) slide(angle, value.angle ?? 90);
      degrees.textContent = `${value.angle ?? 90}°`;
      angles.hidden = value.shape === "radial";
      shape.update(value.shape ?? "linear");
    });
    nodes.push(h("div", { class: "row" },
      h("button", { type: "button", class: "secondary", disabled: count >= 8, onclick: () => change([...stops().map(({ color }) => ({ color })), { color: "#ffffff" }]) }, icon("add"), t("Color")), shape.node), angles);
  }

  const names = paintNames(field.plain).filter((name) => !(target.path[0] === "vars" && field.path[0] === name));
  if (names.length) {
    const buttons = names.map((name) => trying(h("button", { class: "swatch", type: "button", title: `$${name}`, "aria-label": name, onclick: () => write(`$${name}`) }), () => ({ edits: [[path, `$${name}`]] })));
    updates.push((_, raw) => buttons.forEach((each, index) => {
      paintOn(each, resolve(`$${names[index]}`));
      each.setAttribute("aria-pressed", String(typeof raw === "string" && VARIABLE.exec(raw)?.[1] === names[index]));
    }));
    nodes.push(h("h3", {}, t("From the theme")), h("div", { class: "swatches" }, buttons));
  }
  if (mode !== "none" && target.path[0] !== "vars" && !(typeof look(target, field.path).raw === "string" && look(target, field.path).raw.startsWith("$"))) {
    const name = h("input", { type: "text", placeholder: t("Name"), spellcheck: false, "aria-label": t("Name in the theme"), onkeydown: (event) => { if (event.key === "Enter") keep(); } });
    const keep = () => {
      const typed = name.value.trim();
      if (!/^[a-z][\w-]*$/i.test(typed)) toast(t("A name starts with a letter and has only letters, digits, - and _."));
      else if (app.state.raw?.vars?.[typed] !== undefined) toast(t("“{name}” is already in the theme.", { name: typed }));
      else edit([["vars", typed], current()], [path, `$${typed}`]);
    };
    nodes.push(h("div", { class: "row" }, name, h("button", { type: "button", class: "secondary", onclick: keep }, icon("palette"), t("Add to theme"))));
  }
  $("paint").replaceChildren(...nodes);
  return updates;
}

/** Keeps something in sight that only shows at times. */
export function eye(key, label, edits) {
  const node = h("button", {
    type: "button", class: "eye", title: t("Show it in the picture"), "aria-label": t("{name}: show it in the picture", { name: label }),
    onclick: () => { if (demo.key === key) setDemo(null); else setDemo(key, edits); app.render(); },
  });
  return {
    node,
    update() {
      const on = demo.key === key;
      if (node.on === on) return;
      node.on = on;
      node.setAttribute("aria-pressed", String(on));
      node.replaceChildren(icon(on ? "visibility" : "visibility_off"));
    },
  };
}

// ── Rows ────────────────────────────────────────────────────────────────────

const CONTROLS = { number, amount, offset, text, size, picture, choice, monitors, position, flag, toggle, module, content: contents, styles, paint, swatches };

/** What a control can show. Anything else is left to the File tab. */
function fits(field, control, value) {
  if (control.accepts) return control.accepts(value);
  if (field.type === "number") return typeof value === "number" || value === "auto" || value === "fill" || (isTable(value) && Boolean(field.sides));
  if (["text", "size", "picture"].includes(field.type)) return !isTable(value) && !Array.isArray(value);
  return true;
}

export function row(target, written, compact) {
  // A variable has the name that the user gave it.
  const field = target.path[0] === "vars" ? written : { ...written, label: t(written.label), hint: written.hint && t(written.hint) };
  const control = CONTROLS[field.type](target, field, compact);
  const holder = h("div", { class: "control" }, control.node);
  const elsewhere = h("button", { type: "button", class: "elsewhere", onclick: () => app.show("file") }, t("Set in the file"));
  const reset = !compact && field.path.length > 0
    ? h("button", { type: "button", class: "reset", title: t("Back to the default"), "aria-label": t("{name}: back to the default", { name: field.label }), onclick: () => unset(target, field.path) }, icon("undo"))
    : null;
  const own = [...target.path, ...field.path];
  const show = field.as && !compact && eye(JSON.stringify(own), field.label, () => {
    const value = tried(own) ?? look(target, field.path).value ?? field.or;
    return value === null ? [] : [[[...target.path, field.as], value]];
  });
  const node = h("div", { class: "row" }, h("span", { class: "name" }, field.label), holder, elsewhere, show && show.node, reset);
  return {
    node,
    update() {
      if (field.inside) {
        node.hidden = !isTable(look(target, field.inside).value);
        if (node.hidden) return;
      }
      if (show) show.update();
      const { raw, value } = field.path.length ? look(target, field.path) : {};
      const now = value ?? field.or;
      const fit = fits(field, control, now);
      holder.hidden = !fit;
      elsewhere.hidden = fit;
      node.classList.toggle("set", raw !== undefined);
      if (fit) control.update(now, raw);
    },
  };
}
