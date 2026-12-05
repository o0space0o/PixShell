const STORAGE_KEY = "pixshell.shortcuts.v1";

const MOVEMENT = [
  ["right", "Fly right", ["KeyD"]],
  ["left", "Fly left", ["KeyA"]],
  ["up", "Fly up", ["KeyE"]],
  ["down", "Fly down", ["KeyQ"]],
  ["forward", "Fly forward", ["KeyW"]],
  ["backward", "Fly backward", ["KeyS"]],
  ["pitch-up", "Look up", ["ArrowUp"]],
  ["pitch-down", "Look down", ["ArrowDown"]],
  ["yaw-right", "Look right", ["ArrowRight"]],
  ["yaw-left", "Look left", ["ArrowLeft"]],
  ["roll-clockwise", "Roll clockwise", ["KeyC"]],
  ["roll-counterclockwise", "Roll counterclockwise", ["KeyZ"]],
  ["boost", "Boost", ["ShiftLeft", "ShiftRight"]],
  ["cruise", "Cruise", ["KeyR"]],
];

const COMMANDS = [
  ["journey", "Start or stop the journey", ["KeyJ", "Space"]],
  ["slower", "Slow down the journey", ["Minus"]],
  ["faster", "Speed up the journey", ["Equal"]],
  ["home", "Return home", ["Home"]],
];

const ACTIONS = [MOVEMENT, COMMANDS].flatMap((group, type) => group.map(
  ([id, label, defaults], value) => ({id, label, defaults, type, value}),
));
const ACTION_IDS = new Set(ACTIONS.map(({id}) => id));
const NAMED_KEYS = new Map([
  ["ArrowUp", "Up Arrow"], ["ArrowDown", "Down Arrow"],
  ["ArrowLeft", "Left Arrow"], ["ArrowRight", "Right Arrow"],
  ["ShiftLeft", "Left Shift"], ["ShiftRight", "Right Shift"],
  ["Space", "Space"], ["Home", "Home"], ["End", "End"],
  ["PageUp", "Page Up"], ["PageDown", "Page Down"],
  ["Minus", "Minus"], ["Equal", "Equals / Plus"],
  ["NumpadAdd", "Number Pad Plus"], ["NumpadSubtract", "Number Pad Minus"],
  ["BracketLeft", "Left Bracket"], ["BracketRight", "Right Bracket"],
  ["Backslash", "Backslash"], ["Semicolon", "Semicolon"], ["Quote", "Quote"],
  ["Backquote", "Backtick"], ["Comma", "Comma"], ["Period", "Period"],
  ["Slash", "Slash"],
]);

function keyName(code) {
  if (typeof code !== "string") return undefined;
  if (/^(Key[A-Z]|Digit[0-9])$/.test(code)) return code.at(-1);
  if (/^Numpad[0-9]$/.test(code)) return "Number Pad " + code.at(-1);
  return NAMED_KEYS.get(code);
}

function compile(overrides) {
  const index = new Map();
  for (const action of ACTIONS) {
    const code = overrides.get(action.id);
    for (const key of code === undefined ? action.defaults : [code]) {
      if (index.has(key)) return undefined;
      index.set(key, action);
    }
  }
  return index;
}

function load() {
  const defaults = new Map();
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw || raw.length > 2048) return defaults;
    const saved = JSON.parse(raw);
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) return defaults;
    const entries = Object.entries(saved);
    if (entries.some(([id, code]) => !ACTION_IDS.has(id) || !keyName(code))) return defaults;
    const overrides = new Map(entries);
    return compile(overrides) ? overrides : defaults;
  } catch {
    return defaults;
  }
}

export function createShortcuts({container, notice, reset, clearInputs, isActive}) {
  let overrides = load();
  let assigned = compile(overrides);
  let armed;
  const buttons = new Map();

  function caption(action) {
    const code = overrides.get(action.id);
    if (code !== undefined) return keyName(code);
    if (action.id === "boost") return "Shift";
    return action.defaults.map(keyName).join(" / ");
  }

  function refresh(action) {
    const button = buttons.get(action);
    const current = caption(action);
    const recording = action === armed;
    button.textContent = recording ? "Press a key" : current;
    button.setAttribute("aria-label", "Change shortcut for " + action.label + ", current key " + current);
    button.setAttribute("aria-pressed", String(recording));
  }

  function cancel(message = "") {
    if (!armed) return;
    const previous = armed;
    armed = undefined;
    refresh(previous);
    notice.textContent = message;
  }

  function save() {
    try {
      if (overrides.size) localStorage.setItem(STORAGE_KEY, JSON.stringify(Object.fromEntries(overrides)));
      else localStorage.removeItem(STORAGE_KEY);
      return "";
    } catch {
      return " Your browser will keep this change for the current page only.";
    }
  }

  function record(action) {
    if (armed === action) {
      cancel("Shortcut change canceled.");
      return;
    }
    cancel();
    clearInputs();
    armed = action;
    refresh(action);
    notice.textContent = "Press a key for " + action.label + ". Press Escape to cancel.";
  }

  for (const action of ACTIONS) {
    const term = document.createElement("dt");
    term.setAttribute("data-particle-text", "");
    term.textContent = action.label;
    const definition = document.createElement("dd");
    const button = document.createElement("button");
    button.type = "button";
    button.className = "quiet";
    button.setAttribute("data-particle-text", "");
    button.addEventListener("click", () => record(action));
    definition.append(button);
    container.append(term, definition);
    buttons.set(action, button);
    refresh(action);
  }

  reset.addEventListener("click", () => {
    cancel();
    clearInputs();
    overrides = new Map();
    assigned = compile(overrides);
    for (const action of ACTIONS) refresh(action);
    notice.textContent = "Default shortcuts restored." + save();
  });

  window.addEventListener("keydown", (event) => {
    if (!armed || !isActive()) return;
    if (event.code === "Tab") {
      cancel("Shortcut change canceled.");
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
    if (event.code === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
      cancel("Shortcut change canceled.");
      return;
    }
    const name = keyName(event.code);
    if (!name) {
      if (!event.repeat) notice.textContent = "Choose a letter, number, arrow, or another supported flight key.";
      if (event.code !== "Enter") return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!name || event.repeat) return;
    const existing = assigned.get(event.code);
    if (existing && existing !== armed) {
      notice.textContent = name + " is assigned to " + existing.label + ". Choose another key.";
      return;
    }
    const changed = armed;
    if (changed.defaults.length === 1 && changed.defaults[0] === event.code) overrides.delete(changed.id);
    else overrides.set(changed.id, event.code);
    assigned = compile(overrides);
    cancel(changed.label + " is now assigned to " + name + "." + save());
  }, {capture: true});

  window.addEventListener("blur", () => cancel("Shortcut change canceled."));
  return {
    movement(code) {
      const action = assigned.get(code);
      return action?.type === 0 ? action.value : undefined;
    },
    command(code) {
      const action = assigned.get(code);
      return action?.type === 1 ? action.value : undefined;
    },
    cancel,
  };
}
