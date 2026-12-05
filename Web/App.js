import {attachParticleLabels} from "./Particle labels.js";
import {createShortcuts} from "./Shortcuts.js";

const byId = (id) => document.getElementById(id);
const canvas = byId("universe");
const state = byId("state");
const journey = byId("journey");
const slower = byId("slower");
const faster = byId("faster");
const reset = byId("reset");
const startup = byId("startup");
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const labels = attachParticleLabels(byId("particle-text"));
const shell = byId("pixshell");
const reveal = byId("toggle-controls");

const directPage = document.documentElement.hasAttribute("data-direct-page");
const embedded = new URLSearchParams(location.search).get("embedded") === "1";
if (embedded) {
  document.documentElement.dataset.embedded = "true";
  for (const link of document.querySelectorAll("[data-entry-home]")) link.href = "/?embedded=1";
}

const marks = {
  star: [
    "....#....", "....#....", "..#.#.#..", "...###...", "#########",
    "...###...", "..#.#.#..", "....#....", "....#....",
  ],
  pause: [
    ".........", "..##.##..", "..##.##..", "..##.##..", "..##.##..",
    "..##.##..", "..##.##..", "..##.##..", ".........",
  ],
  play: [
    ".........", "..##.....", "..####...", "..######.", "..#######",
    "..######.", "..####...", "..##.....", ".........",
  ],
  minus: [
    ".........", ".........", ".........", ".........", "..#####..",
    ".........", ".........", ".........", ".........",
  ],
  plus: [
    ".........", ".........", "....#....", "....#....", "..#####..",
    "....#....", "....#....", ".........", ".........",
  ],
  reset: [
    ".........", "..#...#..", ".#####...", "...#..#..", ".......#.",
    ".#.....#.", "..#...#..", "...###...", ".........",
  ],
  close: [
    ".........", ".#.....#.", "..#...#..", "...#.#...", "....#....",
    "...#.#...", "..#...#..", ".#.....#.", ".........",
  ],
  about: [
    ".........", "...###...", "..#...#..", ".#..#..#.", ".#.....#.",
    ".#..#..#.", "..#.#.#..", "...###...", ".........",
  ],
  controls: [
    ".........", "..#...#..", "..#...#..", ".###..#..", "..#..###.",
    "..#...#..", "..#...#..", "..#...#..", ".........",
  ],
  "controls-visible": [
    ".........", ".#######.", ".........", ".........", ".#######.",
    ".........", ".........", ".#######.", ".........",
  ],
  "controls-hidden": [
    "........#", ".#######.", "......#..", ".....#...", ".#######.",
    "...#.....", "..#......", ".#######.", "#........",
  ],
  guide: ["..#####..", ".#.....#.", "#.....#.#", "#....##.#", "#...#...#", "#..##...#", "#.#.....#", ".#.....#.", "..#####.."],
  flight: ["........#", "......###", "....##.#.", "..##..#..", ".#...#...", "..#.#....", "..##.....", ".#.......", "........."],
  keys: [".........", ".#######.", ".#.....#.", ".#.#.#.#.", ".#.....#.", ".#.###.#.", ".#######.", ".........", "........."],
  privacy: [
    ".........", "...###...", "..#...#..", "..#...#..", "..#####..",
    "..#.#.#..", "..#...#..", "..#####..", ".........",
  ],
  terms: [
    ".........", "..#####..", "..#...#..", "..#.###..", "..#...#..",
    "..#.###..", "..#...#..", "..#####..", ".........",
  ],
  license: [
    ".........", "..#####..", ".#.....#.", ".#..##.#.", ".#.#...#.",
    ".#..##.#.", ".#.....#.", "..#####..", ".........",
  ],
  left: [
    ".........", ".........", "...#.....", "..#......", ".#######.",
    "..#......", "...#.....", ".........", ".........",
  ],
  up: [
    ".........", "....#....", "...###...", "..#.#.#..", "....#....",
    "....#....", "....#....", "....#....", ".........",
  ],
  down: [
    ".........", "....#....", "....#....", "....#....", "....#....",
    "..#.#.#..", "...###...", "....#....", ".........",
  ],
  right: [
    ".........", ".........", ".....#...", "......#..", ".#######.",
    "......#..", ".....#...", ".........", ".........",
  ],
};

function paintMark(node, name) {
  const points = [];
  const point = (x, y, color = "currentColor", spread = 0, opacity = 1) => points.push({x, y, color, spread, opacity});
  if (name === "orbit-arcs" || name === "galaxy") {
    if (name === "orbit-arcs") {
      for (let quarter = 0; quarter < 4; quarter += 1) {
        for (let i = 0; i <= 25; i += 1) {
          const angle = quarter * Math.PI / 2 + .42 + i / 25 * (Math.PI / 2 - .84);
          point(100 + Math.cos(angle) * 70, 102 + Math.sin(angle) * 70);
        }
      }
    } else {
      const soft = "color-mix(in srgb, currentColor 52%, transparent)";
      for (let i = 0; i < 22; i += 1) {
        const angle = i * Math.PI * 2 / 22;
        point(12 + Math.cos(angle) * 6.7, 12 + Math.sin(angle) * 6.7, soft, 0, .52);
      }
      for (let i = 0; i < 18; i += 1) {
        const angle = i * Math.PI * 2 / 18;
        const x = 11 * Math.cos(angle);
        const y = 11 * .39 * Math.sin(angle);
        point(12 + .8 * x + .6 * y, 12 - .6 * x + .8 * y, "currentColor", i === 2 ? .54 : 0);
      }
      point(12, 12, "var(--light)", .62);
    }
  } else {
    marks[name].forEach((row, y) => Array.from(row).forEach((cell, x) => {
      if (cell === "#") point(x * 2, y * 2);
    }));
  }
  const shadows = points.map(({x, y, color, spread}) => x.toFixed(2) + "px " + y.toFixed(2) + "px 0 " + spread + "px " + color);
  node.style.setProperty("--particle-glyph", shadows.join(","));
  labels.registerMark(node, points);
}

for (const node of document.querySelectorAll("[data-icon]")) paintMark(node, node.dataset.icon);

const tips = [
  ["Flight through deep space", "The journey curves through newly generated regions. The guide loops while it is open. Pause it or step through the tour at your own pace."],
  ["Your navigation", "The circular menu opens Guide, Flight, Keys and About. Use Flight to start or stop the journey. Choose a faster or slower speed, or use Return home to reset position and orientation."],
  ["Fly in any direction", "Select the viewport to fly. The default W and S fly forward or backward. A and D move left and right. E and Q raise or lower the camera. Manual steering takes over the journey."],
  ["Look and roll", "Drag the viewport or use the default arrow keys to look. Z and C roll by default. On a touch screen, drag to look and hold the flight arrows to move."],
  ["Choose your speed", "In Flight, choose Slower or Faster to switch between Survey, Cruise and Deep travel. By default, hold Shift for a boost, R for cruise, or both for long-range travel in manual flight."],
  ["Pass through the field", "Distant stars fade smoothly as you pass their near limit. Galaxy formations fade before crossing the camera. Use Return home in Flight to reset your position in manual flight."],
  ["Choose a render size", "Open Render size in Keys to choose Balanced, Full detail or Maximum pixels. The page shows the exact internal frame size. Larger frames can draw more slowly."],
  ["Fly with a clear view", "Use the control icon in the title bar or the center of the circular menu to hide the interface while the journey continues. Restore it to resume the guide where you left it."],
  ["Use the guide your way", "Tab reaches the controls. Enter or Space activates a button. Back, Next and Replay let you steer this guide. It loops until you pause or skip it."],
  ["Find information and policies", "Open Keys to change shortcuts, or About for documentation and the Privacy, Terms, and License pages. About also links to the developer’s GitHub account."],
  ["Customize the keyboard", "In Keys, select a command and press the key you want to use. Escape cancels the change. Reset shortcuts restores the defaults. Your browser saves changes on this device."],
  ["Explore in your browser", "WebAssembly generates the survey around your view as you travel. The Windows edition preloads its complete finite starting catalog and offers Direct3D acceleration."],
];
const guideStepMilliseconds = 10_000;
let tip = 0;
let requestedTip = 0;
let tourVisited = false;
let tourPaused = false;
let tourTimer;
let tourDeadline;
let tourRemaining = guideStepMilliseconds;
let controlsHidden = false;
let controlsShouldHide = false;
const tour = byId("tour");
const flightPanel = byId("flight-panel");
const libraryPanel = byId("library-panel");
const libraryScroll = libraryPanel.querySelector(".library-scroll");
const hub = byId("toggle-menu");
const timeline = byId("tour-timeline");
const guideParts = [byId("tour-progress"), byId("tour-title"), byId("tour-text"), timeline];
const navButtons = [...document.querySelectorAll(".section-button")];
const stepMarks = tips.map(() => timeline.appendChild(document.createElement("span")));
const pageTitles = {
  about: "About PixShell", community: "PixShell community", controls: "Keyboard shortcuts", documentation: "Documentation",
  quality: "Rendering quality", privacy: "PixShell privacy notice", terms: "Terms", license: "License",
  support: "Support on Microsoft Store",
};
let currentPanel = directPage ? libraryPanel : undefined;
let currentButton = directPage ? byId("open-about") : undefined;
let returnFocus;
if (currentButton) currentButton.setAttribute("aria-expanded", "true");

function stopTourClock() {
  if (tourTimer === undefined) return;
  clearTimeout(tourTimer);
  tourTimer = undefined;
  tourRemaining = Math.max(0, tourDeadline - performance.now());
}

function scheduleTour() {
  stopTourClock();
  if (currentPanel === tour && !tourPaused && !controlsHidden && !controlsShouldHide && !document.hidden) {
    tourDeadline = performance.now() + tourRemaining;
    tourTimer = setTimeout(() => {
      tourTimer = undefined;
      changeTip(1);
    }, tourRemaining);
  }
}

function singularityCenter(ratio) {
  const orbit = hub.getBoundingClientRect();
  const rect = orbit.width && orbit.height ? orbit : reveal.getBoundingClientRect();
  return {x: (rect.left + rect.width / 2) * ratio, y: (rect.top + rect.height / 2) * ratio};
}

function showTip() {
  byId("tour-progress").textContent = String(tip + 1) + " / " + tips.length;
  byId("tour-title").textContent = tips[tip][0];
  byId("tour-text").textContent = tips[tip][1];
  stepMarks.forEach((mark, index) => mark.classList.toggle("reached", index <= tip));
  scheduleTour();
}

function changeTip(offset) {
  showGuideStep((requestedTip + offset + tips.length) % tips.length);
}

function showGuideStep(next, replay = false) {
  if (currentPanel !== tour || controlsShouldHide) return;
  stopTourClock();
  requestedTip = next;
  const parts = () => currentPanel === tour ? guideParts : [];
  labels.exchange({
    outgoing: parts,
    incoming: parts,
    anchor: singularityCenter,
    update: () => {
      if (currentPanel !== tour) return;
      tip = next;
      tourRemaining = guideStepMilliseconds;
      if (replay) {
        tourPaused = motion.matches;
        updateTourPause();
      }
      showTip();
    },
  });
}

function showPanel(panel, button, render, focus = button) {
  stopTourClock();
  shortcuts.cancel();
  const commit = () => {
    const previousFocus = returnFocus ?? currentButton;
    if (currentPanel && currentPanel !== panel) currentPanel.hidden = true;
    currentPanel = panel;
    currentButton = button;
    returnFocus = focus;
    for (const nav of navButtons) nav.setAttribute("aria-expanded", String(nav === button));
    if (panel) panel.hidden = false;
    if (render) render();
    if (!panel && !controlsHidden) previousFocus?.focus({preventScroll: true});
  };
  labels.exchange({
    outgoing: () => [currentPanel], update: commit, incoming: () => [panel], anchor: singularityCenter,
  });
}

function closePanel() {
  showPanel();
}

function updateTourPause() {
  byId("pause-tour").textContent = tourPaused ? "Resume" : "Pause";
}

function openTour(focus) {
  const guideButton = byId("open-tour");
  showPanel(tour, guideButton, () => {
    if (!tourVisited) {
      tourVisited = true;
      tourPaused = motion.matches;
    }
    requestedTip = tip;
    updateTourPause();
    showTip();
    if (focus && !controlsHidden) byId("restart-tour").focus({preventScroll: true});
  });
}

byId("open-tour").addEventListener("click", () => openTour(true));
byId("close-tour").addEventListener("click", showFlight);
byId("previous-tip").addEventListener("click", () => changeTip(-1));
byId("next-tip").addEventListener("click", () => changeTip(1));
byId("restart-tour").addEventListener("click", () => showGuideStep(0, true));
byId("pause-tour").addEventListener("click", () => {
  tourPaused = !tourPaused;
  updateTourPause();
  scheduleTour();
});
byId("retry").addEventListener("click", () => location.reload());

function controlScopes() {
  const navigation = byId("flight-navigation");
  return [
    ...(embedded ? [navigation.querySelector(".orbit"), byId("orbit-pages")] : [navigation]),
    document.querySelector(".brand"), document.querySelector(".caption-rule"), currentPanel,
    byId("flight-pad"), byId("retry"),
  ];
}

function toggleControls() {
  controlsShouldHide = !controlsShouldHide;
  const hide = controlsShouldHide;
  stopTourClock();
  if (hide) {
    shortcuts.cancel();
    clearInputs();
    if (!embedded && document.activeElement === hub) reveal.focus({preventScroll: true});
  }
  labels.exchange({
    outgoing: () => hide && !controlsHidden ? controlScopes() : [],
    incoming: () => hide ? [] : controlScopes(),
    anchor: singularityCenter,
    update: () => {
      controlsHidden = hide;
      shell.dataset.controlsHidden = String(hide);
      for (const control of [reveal, hub]) {
        control.setAttribute("aria-label", hide ? "Show controls" : "Hide controls");
        control.setAttribute("aria-expanded", String(!hide));
      }
      paintMark(reveal.querySelector(".particle-icon"), hide ? "controls-hidden" : "controls-visible");
      scheduleTour();
    },
  });
}

reveal.addEventListener("click", toggleControls);
hub.addEventListener("click", toggleControls);
if (embedded) addEventListener("pixshell-toggle-controls", toggleControls);

function showFlight() {
  const button = byId("open-flight");
  showPanel(flightPanel, button, () => {
    if (!controlsHidden) byId("flight-title").focus({preventScroll: true});
  });
}

function showPage(name, button, focus = button) {
  showPanel(libraryPanel, button, () => {
    byId("library-title").textContent = pageTitles[name];
    for (const page of Object.keys(pageTitles)) byId(page + "-page").hidden = page !== name;
    byId("library-back").hidden = name === "about" || button !== byId("open-about");
    libraryScroll.scrollTop = 0;
    if (!controlsHidden) byId("library-title").focus({preventScroll: true});
  }, focus);
}

const keysButton = byId("open-keys");
const aboutButton = byId("open-about");
byId("open-flight").addEventListener("click", showFlight);
byId("close-flight").addEventListener("click", closePanel);
byId("close-library").addEventListener("click", closePanel);
keysButton.addEventListener("click", () => showPage("controls", keysButton));
aboutButton.addEventListener("click", () => showPage("about", aboutButton));
byId("library-back").addEventListener("click", () => showPage("about", aboutButton));
byId("open-quality").addEventListener("click", () => showPage("quality", keysButton));
for (const button of libraryPanel.querySelectorAll("[data-page]")) {
  button.addEventListener("click", () => showPage(button.dataset.page, aboutButton));
}

if (embedded) {
  const address = byId("community-address");
  const status = byId("community-copy-status");
  byId("copy-community-address").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(address.textContent.trim());
      status.textContent = "Address copied.";
    } catch {
      const selection = document.getSelection();
      const range = document.createRange();
      range.selectNodeContents(address);
      selection.removeAllRanges();
      selection.addRange(range);
      status.textContent = "Address selected. Press Ctrl+C, then paste it into your browser.";
    }
    status.scrollIntoView({block: "nearest"});
  });
}

const storeListing = byId("support-page").dataset.storeListing;
if (/^https:\/\/apps\.microsoft\.com\/detail\/[a-z\d]{12}$/i.test(storeListing)) {
  byId("store-support-status").textContent = embedded
    ? "PixShell for Windows is available for free. Return to the Windows app and choose About, then Support on Store to open the listing."
    : "PixShell for Windows is available for free on Microsoft Store.";
  if (!embedded) {
    const checkout = byId("store-checkout");
    checkout.href = storeListing;
    checkout.target = "_blank";
    checkout.rel = "noopener";
    checkout.hidden = false;
  }
}

const activeActions = new Map();
const speeds = ["Survey", "Cruise", "Deep travel"];
const qualityOptions = {
  balanced: {pixels: 960 * 540, axis: 1920, description: "Reduces the number of pixels drawn to improve software rendering speed."},
  full: {pixels: 1920 * 1080, axis: 3840, description: "Uses physical display pixels up to 2.1 million pixels."},
  maximum: {pixels: 3840 * 2160, axis: 5120, description: "Uses physical display pixels up to 8.3 million pixels and 5,120 pixels per axis. The larger frame can reduce animation speed."},
};
let quality = "full";
const qualityButtons = [...document.querySelectorAll("[data-quality]")];
byId("quality-description").textContent = qualityOptions[quality].description;

let worker;
let ready = false;
let journeyActive = false;
let gear = 1;
let drag;
const shortcuts = createShortcuts({
  container: byId("shortcut-list"),
  notice: byId("shortcut-notice"),
  reset: byId("reset-shortcuts"),
  clearInputs,
  isActive: () => !controlsHidden && currentPanel === libraryPanel && !byId("controls-page").hidden,
});

function dimensions() {
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(1, rect.width);
  const h = Math.max(1, rect.height);
  const {pixels, axis} = qualityOptions[quality];
  const scale = Math.min(
    devicePixelRatio,
    Math.sqrt(pixels / (w * h)),
    axis / w,
    axis / h,
  );
  return {width: Math.max(1, Math.floor(w * scale)), height: Math.max(1, Math.floor(h * scale))};
}

function reportSize() {
  if (ready) worker.postMessage({type: "resize", ...dimensions()});
}

function updateControls() {
  journey.disabled = !ready;
  slower.disabled = !ready || gear === 0;
  faster.disabled = !ready || gear === speeds.length - 1;
  reset.disabled = !ready;
  for (const pad of document.querySelectorAll("[data-flight]")) pad.disabled = !ready;
  if (!ready) return;
  state.textContent = journeyActive ? "Journey active" : "Manual flight";
  state.dataset.active = String(journeyActive);
  byId("gear").textContent = speeds[gear];
  journey.textContent = journeyActive ? "Stop journey" : "Start journey";
}

function sendCommand(command) {
  if (ready) worker.postMessage({type: "command", command});
}

function press(source, action) {
  if (!ready || activeActions.has(source)) return;
  if (![...activeActions.values()].includes(action)) {
    worker.postMessage({type: "key", action, pressed: true});
  }
  activeActions.set(source, action);
}

function release(source) {
  const action = activeActions.get(source);
  if (action === undefined) return;
  activeActions.delete(source);
  if (![...activeActions.values()].includes(action)) {
    worker.postMessage({type: "key", action, pressed: false});
  }
}

function clearInputs() {
  activeActions.clear();
  drag = undefined;
  for (const pad of document.querySelectorAll("[data-flight]")) pad.dataset.held = "false";
  sendCommand(4);
}

function failure(message) {
  ready = false;
  worker?.terminate();
  worker = undefined;
  activeActions.clear();
  state.textContent = "Unavailable";
  state.dataset.active = "false";
  startup.hidden = false;
  byId("startup-title").textContent = "PixShell could not start";
  byId("startup-detail").textContent = message;
  byId("startup-detail").hidden = false;
  byId("retry").hidden = false;
  updateControls();
}

function canSteerFrom(element) {
  return element === canvas || element === document.body || element === document.documentElement;
}

for (const [command, button] of [journey, slower, faster, reset].entries()) {
  button.addEventListener("click", () => sendCommand(command));
}
for (const button of qualityButtons) {
  button.addEventListener("click", () => {
    quality = button.dataset.quality;
    for (const option of qualityButtons) option.setAttribute("aria-pressed", String(option === button));
    byId("quality-description").textContent = qualityOptions[quality].description;
    reportSize();
  });
}
addEventListener("resize", reportSize, {passive: true});
addEventListener("blur", clearInputs);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) clearInputs();
  worker?.postMessage({type: "visibility", visible: !document.hidden});
  scheduleTour();
});
document.addEventListener("keydown", (event) => {
  if (event.code === "Escape" && !controlsHidden && currentPanel) {
    closePanel();
    return;
  }
  if (!ready || !canSteerFrom(event.target) || event.ctrlKey || event.metaKey || event.altKey) return;
  const movement = shortcuts.movement(event.code);
  const command = shortcuts.command(event.code);
  if (movement !== undefined) {
    event.preventDefault();
    press(event.code, movement);
  } else if (command !== undefined) {
    event.preventDefault();
    if (!event.repeat) sendCommand(command);
  }
});
document.addEventListener("keyup", (event) => release(event.code));

canvas.addEventListener("pointerdown", (event) => {
  if (!ready || event.button !== 0 || drag) return;
  canvas.focus({preventScroll: true});
  canvas.setPointerCapture(event.pointerId);
  drag = {id: event.pointerId, x: event.clientX, y: event.clientY};
});
canvas.addEventListener("pointermove", (event) => {
  if (!ready || !drag || drag.id !== event.pointerId) return;
  const x = event.clientX - drag.x;
  const y = event.clientY - drag.y;
  worker.postMessage({type: "look", yaw: x * 0.003, pitch: -y * 0.003});
  drag.x = event.clientX;
  drag.y = event.clientY;
});
canvas.addEventListener("lostpointercapture", (event) => {
  if (drag?.id === event.pointerId) drag = undefined;
});

for (const pad of document.querySelectorAll("[data-flight]")) {
  const action = Number(pad.dataset.flight);
  const keySource = "pad-key:" + action;
  pad.addEventListener("pointerdown", (event) => {
    if (!ready || event.button !== 0) return;
    event.preventDefault();
    pad.setPointerCapture(event.pointerId);
    pad.dataset.held = "true";
    press("pad:" + event.pointerId, action);
  });
  pad.addEventListener("lostpointercapture", (event) => {
    pad.dataset.held = "false";
    release("pad:" + event.pointerId);
  });
  pad.addEventListener("keydown", (event) => {
    if (event.code !== "Space" && event.code !== "Enter") return;
    event.preventDefault();
    pad.dataset.held = "true";
    press(keySource, action);
  });
  for (const event of ["keyup", "blur"]) {
    pad.addEventListener(event, () => {
      pad.dataset.held = "false";
      release(keySource);
    });
  }
}

startup.hidden = false;
try {
  if (typeof canvas.transferControlToOffscreen !== "function" || typeof WebAssembly !== "object") {
    throw new Error("Use a current browser with WebAssembly and OffscreenCanvas support.");
  }
  worker = new Worker(new URL("./Engine worker.js", import.meta.url), {type: "module"});
  worker.addEventListener("error", () => failure("The browser could not start the renderer."));
  worker.addEventListener("message", ({data}) => {
    if (data.type === "error") failure(data.message);
    else if (data.type === "size") {
      byId("render-size").textContent = String(data.width) + " × " + data.height;
    } else if (data.type === "controls") {
      journeyActive = data.journey;
      gear = data.gear;
      updateControls();
    } else if (data.type === "ready") {
      ready = true;
      startup.hidden = true;
      updateControls();
      reportSize();
      if (!directPage && !motion.matches && !currentPanel) openTour(false);
    }
  });
  const detached = canvas.transferControlToOffscreen();
  worker.postMessage({
    type: "initialize",
    canvas: detached,
    reducedMotion: motion.matches,
    visible: !document.hidden,
    ...dimensions(),
  }, [detached]);
} catch (error) {
  failure(error.message);
}

fetch(new URL("./release.json", document.baseURI))
  .then((response) => response.ok ? response.json() : null)
  .then((build) => {
    if (build?.product === "PixShell Web" && /^[0-9]+\.[0-9]+\.[0-9]+$/.test(build.version)) {
      byId("edition").textContent = "Web " + build.version;
    }
  })
  .catch(() => {});
