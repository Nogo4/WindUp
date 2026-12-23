// The languages of the editor.
//
// The English text is also the key of its translations, in `lang/<code>.json`: what has none yet
// shows in English. A word that is translated in two ways says which one it is before a bar, as in
// `WindUp|Start`; the bar and what is before it never show.
//
// To add a language: its name in `LANGUAGES`, its file in `lang`, and that file in `file` of
// `src/main.rs`, which puts it in the program.

/** Each in its own language. */
export const LANGUAGES = { en: "English", fr: "Français" };

const STORED = "language";
let current = "en";
let texts = {};

export const language = () => current;

const fill = (text, values) => text.replace(/\{(\w+)\}/g, (whole, name) => values[name] ?? whole);
const plain = (text) => text.slice(text.indexOf("|") + 1);

/** A text in the language of the editor, with `{name}` replaced by `values.name`. */
export const t = (text, values = {}) => fill(texts[text] ?? plain(text), values);

/** The same for a text that changes with `{count}`. Its translations are by plural category. */
export function plural(count, one, other, values = {}) {
  const forms = texts[other] ?? { one, other };
  const category = new Intl.PluralRules(texts[other] ? current : "en").select(count);
  return fill(forms[category] ?? forms.other, { count, ...values });
}

/** The language chosen before or else the first one of Windows that there is. */
function preferred() {
  const wanted = [localStorage.getItem(STORED), ...navigator.languages];
  return wanted.map((code) => code?.split("-")[0]).find((code) => Object.hasOwn(LANGUAGES, code)) ?? "en";
}

async function load(code) {
  let next = {};
  if (code !== "en") {
    const response = await fetch(`/lang/${code}.json`);
    if (!response.ok) throw new Error(`no ${code}.json`);
    next = await response.json();
  }
  current = code;
  texts = next;
  translatePage();
}

/** Changes the language, and keeps it for the next time. What scripts wrote is up to them. */
export async function setLanguage(code) {
  await load(code);
  localStorage.setItem(STORED, code);
}

// ── The page itself ─────────────────────────────────────────────────────────

/** What puts each text of `index.html` in place. The name of an icon is not a text. */
const written = [];
for (const node of document.body.querySelectorAll(":not(.icon)")) {
  for (const name of ["title", "aria-label"]) {
    const text = node.getAttribute(name);
    if (text) written.push(() => node.setAttribute(name, t(text)));
  }
  for (const child of node.childNodes) {
    const text = child.nodeType === Node.TEXT_NODE && child.data.trim();
    if (text) written.push(() => { child.data = t(text); });
  }
}

function translatePage() {
  document.documentElement.lang = current;
  for (const write of written) write();
}

// Before the other scripts, which wait for this one, write anything.
await load(preferred()).catch((error) => console.error(error));
