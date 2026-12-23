// The interface. What is in the file, and everything done to it, belongs to the program: each
// operation sent to `/api` answers with the whole new state, which is then shown.

import { $, app, at, button, css, edit, endTrial, h, icon, pumping, resolve, send, setDemo, settleTrial, settled, toast, trying, view } from "./core.js";
import { ELEMENTS, KINDS } from "./fields.js";
import { LANGUAGES, language, plural, setLanguage, t } from "./i18n.js";
import { DEFAULT_PLACE, base, contentOf, elements, freeOffset, kindOf, look, pictureOf, target, title, whereabouts } from "./elements.js";
import { closeFonts, closePaint, eye, pickPicture, row, segmented, updatePaint } from "./controls.js";
import { draw, layout, play, renderWallpaper, showPopup } from "./canvas.js";
import { renderTree, reveal, shift } from "./tree.js";

const post = (message) => window.ipc?.postMessage(message);

app.draw = draw;
app.receive = (next) => {
  const before = app.state;
  app.state = next;
  if (!next.monitors.some(({ number }) => number === view.monitor)) view.monitor = 1;
  if (view.selected && next.raw && !elements().some(({ id }) => id === view.selected)) view.selected = view.panel = null;
  const tried = settleTrial();
  app.render();
  if (tried || !before || before.text !== next.text || JSON.stringify(before.monitors) !== JSON.stringify(next.monitors)) draw();
};

app.select = (id, panel) => {
  // The sample notification is only there while they are selected.
  const shown = ["notifications", "launcher"];
  const other = id !== view.selected && (shown.includes(id) || shown.includes(view.selected));
  if (id !== view.selected) {
    closePaint();
    showPopup(null);
    setDemo(null);
  }
  view.selected = id;
  view.panel = id && (panel ?? (ELEMENTS[kindOf(id)].quick ? (view.panel ?? "quick") : "all"));
  if (id && !ELEMENTS[kindOf(id)].quick) view.panel = "all";
  if (id) reveal(id);
  if (app.state) app.render();
  if (other) draw();
};

// ── Panels ──────────────────────────────────────────────────────────────────

const panels = { quick: { key: null, rows: [] }, all: { key: null, rows: [] } };
/** The sections folded or unfolded by hand, by title. */
const folds = new Map();

/** Builds a panel again only when it shows something else. */
function panel(name, node, build) {
  const current = panels[name];
  const id = view.panel === name ? view.selected : null;
  node.hidden = !id;
  if (!id) { current.key = null; return; }
  const { raw, monitors } = app.state;
  const own = at(raw, base(id));
  const key = JSON.stringify([
    language(), id, contentOf(id), monitors.length, app.fonts.length, Object.entries(raw.vars ?? {}).map(([variable, value]) => [variable, typeOf(resolve(value))]), Object.keys(raw.styles ?? {}),
    raw.wallpapers?.length, own?.when?.length, own?.levels?.length, own?.children?.length, id === "bar" && raw.bar?.override?.length,
  ]);
  if (key !== current.key) {
    const top = current.id === id ? (node.querySelector(".fields")?.scrollTop ?? 0) : 0;
    Object.assign(current, { key, id });
    const { nodes, rows } = build(id);
    current.rows = rows;
    node.replaceChildren(...nodes);
    if (node.querySelector(".fields")) node.querySelector(".fields").scrollTop = top;
  }
  for (const each of current.rows) each.update();
}

const isEntry = (id) => /^(widgets|cards)\./.test(id);

function header(id) {
  const name = h("h2");
  const place = h("p");
  const small = (glyph, label, onclick) => h("button", { type: "button", class: "plain", title: label, "aria-label": label, onclick }, icon(glyph));
  return {
    node: h("header", {}, h("div", {}, name, place), h("span", {},
      isEntry(id) && view.panel === "all" && [small("arrow_upward", t("Earlier (Alt+Up in the list)"), () => shift(id, -1)), small("arrow_downward", t("Later (Alt+Down in the list)"), () => shift(id, 1))],
      small("close", t("Close"), () => app.select(null)))),
    update() {
      name.textContent = title(id);
      const shown = !ELEMENTS[kindOf(id)].quick || pictureOf(id) || !app.pictures.size;
      place.textContent = shown ? whereabouts(id) : t("Not on display {number}", { number: view.monitor });
    },
  };
}

function buildQuick(id) {
  const top = header(id);
  const content = contentOf(id);
  const rows = ELEMENTS[kindOf(id)].quick(content).map((field) => row(target(id), field, true));
  return {
    nodes: [top.node, ...rows.map(({ node }) => node), h("footer", {},
      button("tune", t("All settings"), () => app.select(id, "all")),
      content === "group" && button("add", t("Block"), (event) => openMenu(event.currentTarget, blockItems(id))),
      !id.startsWith("bar.") && button("delete", t("Remove"), () => removeElement(id)))],
    rows: [top, ...rows],
  };
}

/** A part of the panel that folds. */
function fold(name, closed, ...inside) {
  const key = name.replace(/ \d+$/, "");
  const node = h("details", { open: folds.get(key) ?? !closed, ontoggle: () => folds.set(key, node.open) }, h("summary", {}, icon("chevron_right"), name), ...inside);
  return node;
}
const hint = (text) => h("p", { class: "hint" }, text);

function buildAll(id) {
  const top = header(id);
  const { sections, note } = ELEMENTS[kindOf(id)];
  const rows = [top];
  const fields = h("div", { class: "fields" });
  const content = contentOf(id);
  if (note) fields.append(h("div", { class: "note" }, hint(t(note))));
  if (id === "wallpaper") fields.append(...wallpapers(rows));
  if (id === "vars") fields.append(...variables(rows));
  for (const section of sections) {
    if (section.for && !section.for.includes(content)) continue;
    if (section.styles && !Object.keys(app.state.raw?.styles ?? {}).some((name) => id !== `styles.${name}`)) continue;
    const build = (from) => {
      const built = section.fields.map((field) => row(from, field, false));
      rows.push(...built);
      return built.map(({ node }) => node);
    };
    if (!section.list) {
      const part = fold(t(section.title), section.closed, build(target(id)),
        section.blocks && h("div", { class: "row" }, button("add", t("Add a block"), (event) => openMenu(event.currentTarget, blockItems(id)))), section.plays && h("div", { class: "row" }, button("play_arrow", t("Play"), () => play(id))), section.note && hint(t(section.note)));
      if (section.plays) part.addEventListener("change", () => play(id));
      // Open in the panel, open in the picture.
      if (section.opens) part.open = view.open === section.opens;
      if (section.opens) part.addEventListener("toggle", () => {
        if (part.open === (view.open === section.opens) || !part.isConnected) return;
        showPopup(part.open ? section.opens : null);
      });
      fields.append(part);
      continue;
    }
    const path = [...base(id), ...section.list];
    const count = at(app.state.raw, path)?.length ?? 0;
    const name = (index) => `${t(section.name)} ${index + 1}`;
    const shows = (index) => {
      const show = eye(JSON.stringify([path, index]), name(index), () => section.holds(path, index));
      rows.push(show);
      return show.node;
    };
    const entries = Array.from({ length: count }, (_, index) => h("div", { class: "group" },
      h("h3", {}, h("span", {}, name(index)), shows(index), h("button", { type: "button", class: "plain", title: t("Remove"), "aria-label": t(section.remove, { number: index + 1 }), onclick: () => { setDemo(null); edit([[...path, index], undefined]); } }, icon("close"))),
      build(target(id, [...path, index]))));
    fields.append(fold(t(section.title), section.closed && !count, entries,
      h("div", { class: "row" }, button("add", t(section.add), () => { folds.set(t(section.title), true); send({ op: "insert", list: path, entry: section.entry }); })), section.note && hint(t(section.note))));
  }
  if (id === "bar") {
    fields.append(h("div", { class: "note" }, button("monitor", t("Another bar for some displays"), async () => {
      const entry = { monitors: app.state.monitors.length > 1 ? "others" : "primary", height: look(target("bar"), ["height"]).value ?? 48 };
      if (await send({ op: "insert", list: ["bar", "override"], entry })) app.select(`bar.override.${app.state.raw.bar.override.length - 1}`, "all");
    }), hint(t("It starts like this one, and keeps what you change on it."))));
  }
  const footer = h("footer", {},
    isEntry(id) && button("content_copy", t("Duplicate"), () => duplicate(id)),
    !["wallpaper", "behaviour", "vars", "bar.tasks", "bar.workspaces"].includes(id) && button("delete", t("Remove"), () => removeElement(id), "secondary danger"));
  return { nodes: [top.node, fields, footer.childNodes.length ? footer : ""], rows };
}

function wallpapers(rows) {
  const list = app.state.raw?.wallpapers ?? [];
  const sections = list.map((_, index) => {
    const from = target("wallpaper", ["wallpapers", index]);
    const fields = [
      row(from, { path: ["file"], label: "File", type: "picture", or: "" }, false),
      row(from, { path: ["monitors"], label: "Displays", type: "monitors", or: "all" }, false),
    ];
    rows.push(...fields);
    return fold(t("Picture {number}", { number: index + 1 }), false, fields.map(({ node }) => node), h("div", { class: "row" }, button("delete", t("Remove"), () => edit([["wallpapers", index], undefined]), "secondary danger")));
  });
  return [...sections, h("div", { class: "note" },
    button("add", t("Add a picture…"), () => pickPicture(null)),
    hint(t("A display without a picture here keeps its Windows wallpaper. When two pictures are for the same display, the last one wins.")))];
}

// ── The theme ───────────────────────────────────────────────────────────────

function typeOf(value) {
  if (css(value)) return "paint";
  if (typeof value === "number") return "number";
  if (typeof value === "string") return "text";
  return "other";
}

function variables(rows) {
  const vars = Object.entries(app.state.raw.vars ?? {});
  const groups = { paint: [t("Colors"), []], number: [t("Numbers"), []], text: [t("Texts"), []], other: [t("Others"), []] };
  for (const [name, raw] of vars) {
    const type = typeOf(resolve(raw));
    const field = { path: [name], label: name, type: type === "other" ? "text" : type, or: "", min: 0, max: 100 };
    const line = row(target("vars", ["vars"]), field, true);
    const label = h("input", {
      type: "text", class: "variable", value: name, spellcheck: false, "aria-label": t("Name of {name}", { name }), title: t("Rename"),
      onkeydown: (event) => { if (event.key === "Enter") label.blur(); },
      onchange: async () => { if (!(await send({ op: "rename-variable", old: name, new: label.value.trim() }))) label.value = name; },
    });
    line.node.querySelector(".name").replaceWith(label);
    const uses = app.state.text.split(`$${name}`).slice(1).filter((rest) => !/^[\w-]/.test(rest)).length;
    line.node.append(h("button", {
      type: "button", class: "plain", title: uses ? plural(uses, "Used {count} time", "Used {count} times") : t("Remove"), "aria-label": t("Remove {name}", { name }),
      onclick: () => (uses ? toast(plural(uses, "“{name}” is used {count} time: give it another value there first.", "“{name}” is used {count} times: give these another value first.", { name })) : edit([["vars", name], undefined])),
    }, icon("close")));
    rows.push(line);
    groups[type][1].push(line.node);
  }
  const free = (name) => { let next = name; for (let count = 2; app.state.raw.vars?.[next] !== undefined; count += 1) next = `${name}-${count}`; return next; };
  return [
    ...Object.values(groups).filter(([, nodes]) => nodes.length).map(([name, nodes]) => fold(name, false, nodes)),
    h("div", { class: "note" }, h("div", { class: "row" },
      button("add", t("Color"), () => edit([["vars", free("color")], "#58d3ee"])), button("add", t("Number"), () => edit([["vars", free("number")], 12])), button("add", t("Text"), () => edit([["vars", free("text")], "Segoe UI"]))),
    hint(t("Use one in any setting by writing its name with a $, such as $color. In a color, click the swatch to pick it."))),
  ];
}

// ── Adding and removing ─────────────────────────────────────────────────────

function removeElement(id) {
  const [parent] = id.includes("/") ? [id.slice(0, id.lastIndexOf("/"))] : [null];
  const path = base(id);
  app.select(parent, view.panel);
  edit([path, undefined]);
}

async function duplicate(id) {
  const path = base(id);
  const index = path.pop();
  const entry = structuredClone(at(app.state.raw, [...path, index]));
  if (!entry) return;
  if (entry.name) entry.name += " copy";
  // On top of the first one, nobody would see it.
  if (kindOf(id) !== "block") entry.offset = (look(target(id), ["offset"]).value ?? [0, 0]).map((value) => value + 16);
  if (await send({ op: "insert", list: path, index: index + 1, entry })) app.select(id.replace(/\d+$/, String(index + 1)));
}

/** An item of the menu that adds an entry, shown under the pointer. The place of a new card is
 * known when the menu opens: later, the picture has the card itself. */
function adding(name, label, list, entry, id) {
  const offset = !id && freeOffset(entry.position ?? DEFAULT_PLACE[list]);
  const placed = offset ? { ...entry, offset } : entry;
  return [name, label, () => add(list, placed, id), () => ({ insert: { list: id ? [...base(id), "children"] : [list], entry: placed } })];
}

async function add(list, entry, id) {
  const path = base(id ?? list);
  const place = id ? [...path, "children"] : path;
  if (!(await send({ op: "insert", list: place, entry }))) return;
  const index = at(app.state.raw, place).length - 1;
  app.select(id ? `${id}/${index}` : `${list}.${index}`);
}

const GLYPHS = { family: "Segoe Fluent Icons", size: 18, weight: 400 };
const blockItems = (id) => [[t("In {name}", { name: title(id).toLowerCase() }), [
  ["text_fields", t("Text"), { text: t("Text") }], ["memory", t("Reading"), { text: "{cpu.usage}%" }], ["star", t("Icon"), { text: "\ue735", font: GLYPHS }],
  ["linear_scale", t("Gauge"), { gauge: "cpu", width: 100, height: 6, radius: 3 }], ["donut_large", t("Ring"), { ring: "cpu", width: 44, height: 44 }],
  ["image", t("Picture"), { image: "media.cover", width: 48, height: 48, radius: 8 }], ["grid_view", t("Group"), { layout: "column", gap: 4, children: [{ text: t("Title") }, { text: t("Text"), font: { size: 12, weight: 400 } }] }],
  ["crop_square", t("Shape"), { width: 40, height: 40, radius: 8, background: "#ffffff26" }], ["align_horizontal_center", t("Stretching space"), { width: "fill" }],
].map(([name, label, entry]) => adding(name, label, "children", entry, id))]];

const BOX = { padding: 14, gap: 12, radius: 14, background: "#1e1e2ecc", foreground: "#ffffff" };
// In the middle, where the menu that adds them does not hide them.
const cards = () => [
  ["speed", t("Card with a reading"), { name: "processor", position: "top-center", ...BOX, children: [{ ring: "cpu", width: 40, height: 40 }, { layout: "column", align: "start", children: [{ text: t("Processor"), font: { size: 12, weight: 400 } }, { text: "{cpu.usage}%", font: { size: 18 } }] }] }],
  ["schedule", t("Card with the time"), { name: "clock", position: "top-center", ...BOX, children: [{ text: "{time.hour}:{time.minute}", font: { size: 34 } }, { layout: "column", align: "start", children: [{ text: "{time.weekday}" }, { text: "{time.day} {time.month_name}", font: { size: 13, weight: 400 } }] }] }],
  ["music_note", t("Card with the music"), { name: "music", position: "top-center", ...BOX, children: [{ image: "media.cover", width: 48, height: 48, radius: 8 }, { layout: "column", align: "start", children: [{ text: "{media.title}" }, { text: "{media.artist}", font: { size: 13, weight: 400 } }] }] }],
  ["crop_square", t("Empty card"), { name: "card", position: "top-center", ...BOX, children: [] , width: 160, height: 80 }],
];

function openAdd(anchor) {
  const { config } = app.state;
  if (!config) return;
  if (view.tab === "look") {
    return openMenu(anchor, [[t("Theme"), [["style", t("Style"), async () => {
      let name = "style";
      for (let count = 2; app.state.raw.styles?.[name]; count += 1) name = `style-${count}`;
      if (await edit([["styles", name], { radius: 12 }])) app.select(`styles.${name}`);
    }], ["palette", t("Color"), () => { app.select("vars"); edit([["vars", `color-${Object.keys(app.state.raw.vars ?? {}).length + 1}`], "#58d3ee"]); }]]]]);
  }
  const single = ["bar", "clock", "notifications", "launcher"].filter((id) => !config[id])
    .map((id) => [ELEMENTS[id].icon, t(ELEMENTS[id].label), async () => { if (await edit([[id], {}])) app.select(id); }, () => ({ edits: [[[id], {}]] })]);
  const selected = view.selected && ["group", "shape"].includes(contentOf(view.selected)) ? blockItems(view.selected) : [];
  openMenu(anchor, [
    ...selected, ...(single.length ? [[t("Elements"), single]] : []),
    [t("Cards"), cards().map(([name, label, entry]) => adding(name, label, "cards", entry))],
    [t("Widgets"), Object.entries(KINDS).map(([kind, [label, name]]) => adding(name, t(label), "widgets", { kind }))],
  ]);
}

function openMenu(anchor, groups) {
  const menu = $("menu");
  if (!menu.hidden) return closeMenu();
  menu.replaceChildren(...groups.flatMap(([name, items]) => [h("h3", {}, name), ...items.map(([glyph, label, action, what]) => {
    const item = h("button", { type: "button", role: "menuitem", onclick: () => { hideMenu(); action(); } }, icon(glyph), label);
    return what ? trying(item, what) : item;
  })]));
  menu.hidden = false;
  menu.anchor = anchor;
  const near = anchor.getBoundingClientRect();
  menu.style.left = `${Math.min(near.left, innerWidth - menu.offsetWidth - 8)}px`;
  menu.style.top = `${Math.max(54, Math.min(near.bottom + 4, innerHeight - menu.offsetHeight - 8))}px`;
  menu.querySelector("button").focus();
}
const hideMenu = () => { $("menu").hidden = true; };
const closeMenu = () => { hideMenu(); endTrial(); };

// ── Everything around ───────────────────────────────────────────────────────

/** Replaces what is in `node`, unless it already looks like that: the focus stays. */
function fill(node, key, build) {
  const text = JSON.stringify([language(), key]);
  if (node.shown === text) return;
  node.shown = text;
  const focused = node.contains(document.activeElement) ? [...node.querySelectorAll("button")].indexOf(document.activeElement) : -1;
  node.replaceChildren(...build().filter(Boolean));
  if (focused >= 0) node.querySelectorAll("button")[focused]?.focus();
}

app.render = () => {
  const { state, busy } = app;
  if (!state) return;
  $("file-name").textContent = state.path.split(/[\\/]/).pop();
  $("file-name").title = state.path;
  $("undo").disabled = !state.canUndo;
  $("redo").disabled = !state.canRedo;
  const apply = $("apply");
  apply.disabled = Boolean(busy) || !state.changes || !state.raw;
  apply.textContent = busy === "apply" ? t("Applying…") : state.changes ? plural(state.changes, "Apply {count} change", "Apply {count} changes") : t("Apply");
  apply.title = !state.raw ? t("The file has a mistake to fix first") : state.running ? t("Saves the file and restarts WindUp") : t("Saves the file and starts WindUp");
  renderStatus();
  renderNotices();
  renderDisplays();
  renderTree();
  renderText();
  if (view.tab === "file" || !state.raw) {
    $("quick").hidden = $("inspector").hidden = true;
    panels.quick.key = panels.all.key = null;
    closePaint();
    return;
  }
  const narrow = $("inspector").hidden;
  panel("quick", $("quick"), buildQuick);
  panel("all", $("inspector"), buildAll);
  updatePaint();
  renderWallpaper();
  layout();
  // The inspector takes room from the canvas.
  if (narrow !== $("inspector").hidden) draw();
};

function renderStatus() {
  const { state, busy } = app;
  fill($("status"), [state.running, busy], () => {
    const working = { apply: t("Applying…"), start: t("Starting…"), stop: t("Stopping…"), restart: t("Restarting…") }[busy];
    const act = (op, label) => h("button", { class: "secondary", type: "button", disabled: Boolean(busy), onclick: () => run(op) }, label);
    return [
      h("h3", {}, h("span", { class: `dot ${state.running ? "on" : ""}` }), working ?? (state.running ? t("WindUp is running") : t("WindUp is stopped"))),
      h("p", {}, state.running ? t("Applying restarts it. Your windows stay open.") : t("Applying starts it with your changes.")),
      h("div", {}, state.running ? [act("restart", t("Restart")), act("stop", t("Stop"))] : act("start", t("WindUp|Start"))),
      h("label", { title: t("Changes at once, without Apply. Uses the config file that is open here.") }, t("Start with Windows"),
        h("input", { type: "checkbox", class: "switch", role: "switch", id: "startup", onchange: async ({ target }) => {
          await send({ op: "start-with-windows", on: target.checked });
          renderStatus();
        } })),
    ];
  });
  // Task Manager can change it too. Not part of the key: made again, the switch would lose the focus.
  $("startup").checked = state.startsWithWindows;
}

function renderNotices() {
  const { state } = app;
  const build = () => [
    state.changedOutside && h("div", { class: "notice" }, icon("info"),
      h("span", {}, state.changes ? t("Something else has changed the file. Reload it to go on: your own changes will be lost.") : t("Something else has changed the file.")),
      h("button", { type: "button", onclick: () => send({ op: "reload" }) }, t("Reload"))),
    state.errors.length > 0 && h("div", { class: "notice error" }, icon("error"), h("span", { class: state.errors.some((error) => error.trim().includes("\n")) && "mono" }, state.errors.join("\n").trimEnd()),
      view.tab !== "file" && h("button", { type: "button", onclick: () => show("file") }, t("Open the file"))),
  ];
  for (const id of ["notices", "file-notices"]) fill($(id), [state.changedOutside, state.changes > 0, state.errors, view.tab], build);
}

function renderDisplays() {
  const { monitors } = app.state;
  fill($("displays"), [monitors, view.monitor], () => monitors.map(({ number }) =>
    h("button", { type: "button", "aria-pressed": String(number === view.monitor), onclick: () => { view.monitor = number; app.pictures = new Map(); app.render(); draw(); } }, icon("monitor"), t("Display {number}", { number }))));
}

function buildReadings() {
  const levels = [["cpu", t("Processor")], ["memory", t("Memory")], ["volume", t("Volume")]].map(([key, label]) => {
    const value = h("output");
    const range = h("input", { type: "range", min: 0, max: 100, value: view.readings[key], oninput: () => { view.readings[key] = range.valueAsNumber; update(); draw(); } });
    const update = () => { value.textContent = `${range.value}%`; range.style.setProperty("--part", `${range.value}%`); };
    update();
    return h("label", {}, label, range, value);
  });
  const media = segmented(t("Media"), { playing: t("Playing"), idle: t("Idle") }, (value) => { view.readings.playing = value === "playing"; media.update(value); draw(); });
  media.update(view.readings.playing ? "playing" : "idle");
  $("readings").replaceChildren(h("h2", {}, t("Try the readings")), ...levels, h("div", { class: "media" }, t("Media"), media.node));
}

// ── The File tab ────────────────────────────────────────────────────────────

let typing = null;
let session = 0;

function renderText() {
  $("file-path").textContent = app.state.path;
  const area = $("text");
  // What is being typed is newer than the answer.
  if (typing === null && area.value !== app.state.text) area.value = app.state.text;
  const lines = area.value.split("\n").length;
  fill($("lines"), lines, () => [Array.from({ length: lines }, (_, index) => index + 1).join("\n")]);
  $("lines").scrollTop = area.scrollTop;
}

/** Sends what was typed, now. */
function flush() {
  if (typing === null) return settled();
  clearTimeout(typing);
  typing = null;
  return send({ op: "text", text: $("text").value, gesture: `typing ${session}` });
}

$("text").addEventListener("input", () => { clearTimeout(typing); typing = setTimeout(flush, 350); });
$("text").addEventListener("focus", () => { session += 1; });
$("text").addEventListener("blur", flush);
$("text").addEventListener("scroll", () => { $("lines").scrollTop = $("text").scrollTop; });

// ── Actions ─────────────────────────────────────────────────────────────────

/** What was selected in each tab. */
const kept = { desktop: null, look: "vars" };

function show(tab) {
  flush();
  if (view.tab !== tab) {
    if (view.tab in kept) kept[view.tab] = view.selected;
    view.tab = tab;
    closePaint();
    showPopup(null);
    setDemo(null);
    if (tab in kept) { view.selected = kept[tab]; view.panel = tab === "look" ? "all" : kept[tab] && "quick"; }
  }
  $("desktop-view").hidden = tab === "file";
  $("file-view").hidden = tab !== "file";
  for (const node of document.querySelectorAll("[data-tab]")) node.setAttribute("aria-selected", String(node.dataset.tab === tab));
  $("list-title").textContent = tab === "look" ? t("Theme") : t("On this desktop");
  if (!app.state) return;
  if (view.selected && !elements().some(({ id }) => id === view.selected)) view.selected = view.panel = null;
  app.render();
  if (tab !== "file") draw();
}
app.show = show;

function openLanguages(anchor) {
  openMenu(anchor, [[t("Language of the editor"), Object.entries(LANGUAGES).map(([code, name]) => [code === language() ? "check_circle" : "language", name, async () => {
    try {
      await setLanguage(code);
    } catch (error) {
      return toast(String(error.message ?? error));
    }
    // What the scripts wrote; the rest of it notices by itself that the language is another one.
    closePaint();
    setDemo(null);
    buildReadings();
    show(view.tab);
  }])]]);
}

async function run(op) {
  if (app.busy) return false;
  await flush();
  app.busy = op;
  app.render();
  const done = await send({ op });
  app.busy = null;
  app.render();
  return done;
}

/** Also called by the program, for Alt+F4 and the taskbar. */
window.askToClose = async () => {
  await flush();
  if (!app.state?.changes) return post("quit");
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
$("language").onclick = (event) => openLanguages(event.currentTarget);
$("add").onclick = (event) => openAdd(event.currentTarget);
for (const tab of document.querySelectorAll("[data-tab]")) tab.onclick = () => show(tab.dataset.tab);

document.addEventListener("pointerdown", ({ target }) => {
  if (!$("menu").hidden && !target.closest("#menu") && !$("menu").anchor.contains(target)) closeMenu();
  if (!target.closest("#paint, .swatch, #toast")) closePaint();
  if (!target.closest("#fonts, [role=combobox]")) closeFonts();
});
document.addEventListener("contextmenu", (event) => { if (!event.target.closest("input, textarea")) event.preventDefault(); });
document.addEventListener("keydown", (event) => {
  if ($("closing").open) return;
  const editing = event.target.closest("textarea, select, input:not([type=range], [type=checkbox], [type=color])");
  const key = event.key.toLowerCase();
  if (key === "escape") {
    if (!$("menu").hidden) { closeMenu(); $("menu").anchor.focus(); } else if (!$("fonts").hidden) closeFonts(); else if (!$("paint").hidden) closePaint(); else app.select(null);
  } else if (event.ctrlKey && !editing && (key === "z" || key === "y")) {
    event.preventDefault();
    $(key === "y" || event.shiftKey ? "redo" : "undo").click();
  } else if (!editing && view.tab === "desktop" && view.selected && isEntry(view.selected) && (key === "delete" || (event.ctrlKey && key === "d"))) {
    event.preventDefault();
    if (key === "delete") removeElement(view.selected); else duplicate(view.selected);
  } else if (!$("menu").hidden && (key === "arrowdown" || key === "arrowup")) {
    event.preventDefault();
    const items = [...$("menu").querySelectorAll("button")];
    items.at((items.indexOf(document.activeElement) + (key === "arrowdown" ? 1 : -1)) % items.length).focus();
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

$("inspector").addEventListener("scroll", closeFonts, { capture: true });
buildReadings();
show("desktop");
send({ op: "state" });
fetch("/fonts").then((response) => (response.ok ? response.json() : [])).then((fonts) => { app.fonts = fonts; app.render(); });
// WindUp may be stopped, or the file changed, from somewhere else.
setInterval(() => { if (!document.hidden && !app.busy && !pumping) send({ op: "state" }); }, 2000);
// The clock of the preview.
setInterval(() => { if (!document.hidden) draw(); }, 20000);
