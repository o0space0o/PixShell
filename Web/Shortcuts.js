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
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === null) return new Map();
    if (!raw || raw.length > 2048) return undefined;
    const saved = JSON.parse(raw);
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) return undefined;
    const entries = Object.entries(saved);
    if (entries.some(([id, code]) => !ACTION_IDS.has(id) || !keyName(code))) return undefined;
    const overrides = new Map(entries);
    return compile(overrides) ? overrides : undefined;
  } catch {
    return undefined;
  }
}

export function createShortcuts({container, notice, reset, clearInputs, isActive}) {
  let overrides = load() ?? new Map();
  let assigned = compile(overrides);
  let sessionOnly = false;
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
    const recording = action === armed?.action;
    button.textContent = recording ? "Press a key" : current;
    button.setAttribute("aria-label", "Change shortcut for " + action.label + ", current key " + current);
    button.setAttribute("aria-pressed", String(recording));
  }

  function cancel(message = "") {
    if (!armed) return;
    const {action} = armed;
    armed = undefined;
    refresh(action);
    notice.textContent = message;
  }

  function save(resetDefaults = false) {
    const unavailable = " Your browser will keep this change for the current page only.";
    if (sessionOnly && !resetDefaults) return unavailable;
    try {
      if (overrides.size) localStorage.setItem(STORAGE_KEY, JSON.stringify(Object.fromEntries(overrides)));
      else localStorage.removeItem(STORAGE_KEY);
      sessionOnly = false;
      return "";
    } catch {
      sessionOnly = true;
      return unavailable;
    }
  }

  function adopt(saved) {
    if (!saved || (saved.size === overrides.size
      && [...saved].every(([id, code]) => overrides.get(id) === code))) return;
    overrides = saved;
    assigned = compile(overrides);
    clearInputs();
    for (const action of ACTIONS) refresh(action);
  }

  function changeSaved(change) {
    const locks = globalThis.navigator?.locks;
    let started = false;
    function run() {
      started = true;
      if (!sessionOnly) adopt(load());
      change();
    }
    if (!locks) {
      run();
      return;
    }
    // Serialize the read and write across tabs. Keep working in contexts
    // where the browser denies access to Web Locks or persistent storage.
    locks.request(STORAGE_KEY, run).catch(error => {
      if (started) throw error;
      run();
    });
  }

  function record(action) {
    if (armed?.action === action) {
      cancel("Shortcut change canceled.");
      return;
    }
    cancel();
    clearInputs();
    buttons.get(action).focus({preventScroll: true});
    armed = {action, pending: false};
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
    button.addEventListener("blur", () => {
      if (armed?.action === action) cancel("Shortcut change canceled.");
    });
    definition.append(button);
    container.append(term, definition);
    buttons.set(action, button);
    refresh(action);
  }

  reset.addEventListener("click", () => {
    cancel();
    clearInputs();
    changeSaved(() => {
      adopt(new Map());
      notice.textContent = "Default shortcuts restored." + save(true);
    });
  });

  window.addEventListener("keydown", (event) => {
    if (!armed || !isActive()) return;
    if (event.isComposing || event.keyCode === 229) return;
    if (event.code === "Tab" || event.key === "Tab") {
      cancel("Shortcut change canceled.");
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.code === "Escape" || event.key === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
      cancel("Shortcut change canceled.");
      return;
    }
    const name = keyName(event.code);
    if (!name) {
      if (!event.repeat) notice.textContent = "Choose a letter, number, arrow, or another supported flight key.";
      if (event.code !== "Enter" && event.code !== "NumpadEnter" && event.key !== "Enter") return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!name || event.repeat || armed.pending) return;
    const capture = armed;
    const {action} = capture;
    const {code} = event;
    capture.pending = true;
    changeSaved(() => {
      if (armed !== capture || !isActive()) return;
      capture.pending = false;
      const existing = assigned.get(code);
      if (existing && existing !== action) {
        notice.textContent = name + " is assigned to " + existing.label + ". Choose another key.";
        return;
      }
      if (action.defaults.length === 1 && action.defaults[0] === code) overrides.delete(action.id);
      else overrides.set(action.id, code);
      assigned = compile(overrides);
      cancel(action.label + " is now assigned to " + name + "." + save());
    });
  }, {capture: true});

  window.addEventListener("blur", () => cancel("Shortcut change canceled."));
  window.addEventListener("storage", (event) => {
    if (!sessionOnly && (event.key === STORAGE_KEY || event.key === null)) adopt(load());
  });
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
