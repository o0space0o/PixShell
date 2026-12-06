import {attachParticleLabels} from "./Particle labels.js";
import {createShortcuts} from "./Shortcuts.js";
import {createCapture} from "./Capture.js";
import {createCaptureView} from "./Capture view.js";
import {createFormationStudio} from "./Formation studio.js";
import {createDeepField} from "./Deep field.js";

const byId = (id) => document.getElementById(id);
const canvas = byId("universe");
const state = byId("state");
const journey = byId("journey");
const slower = byId("slower");
const faster = byId("faster");
const reset = byId("reset");
const travelSpeedReadout = byId("travel-speed-readout");
const coordinateNotices = document.querySelectorAll("[data-coordinate-limit]");
const startup = byId("startup");
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const labels = attachParticleLabels(byId("particle-text"));
const shell = byId("pixshell");
const reveal = byId("toggle-controls");
const root = document.documentElement;

const directPage = root.hasAttribute("data-direct-page");
const query = new URLSearchParams(location.search);
const embedded = query.get("embedded") === "1";
const nativeBridge = embedded && !directPage && location.pathname === "/" && query.get("caption") === "1"
  ? globalThis.chrome?.webview
  : undefined;
const nativeCaption = typeof nativeBridge?.postMessage === "function" && typeof nativeBridge?.addEventListener === "function";
if (embedded) {
  root.dataset.embedded = "true";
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
  "controls-visible": [
    ".........", ".#######.", ".........", ".........", ".#######.",
    ".........", ".........", ".#######.", ".........",
  ],
  "controls-hidden": [
    "........#", ".#######.", "......#..", ".....#...", ".#######.",
    "...#.....", "..#......", ".#######.", "#........",
  ],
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

const menuMarks = {
  "caption-return": {
    strokes: [[[7, 3.5], [2.5, 8], [7, 12.5]], [[2.5, 8], [13.5, 8]]],
  },
  "caption-minimize": {
    strokes: [[[3.5, 9.5], [12.5, 9.5]]],
  },
  "caption-maximize": {
    frame: [3, 3, 13, 13, 0],
    strokes: [],
  },
  "caption-restore": {
    frame: [1.8, 5.2, 10.8, 14.2, 0],
    strokes: [[[5.2, 5.2], [5.2, 1.8], [14.2, 1.8], [14.2, 10.8], [10.8, 10.8]]],
  },
  "caption-close": {
    strokes: [[[3.5, 3.5], [12.5, 12.5]], [[12.5, 3.5], [3.5, 12.5]]],
  },
  guide: {
    frame: [1, 1, 15, 15, 3.2],
    strokes: [[[4.6, 11.6], [6.8, 6.8], [11.6, 4.6], [9.4, 9.4], [4.6, 11.6]]],
  },
  flight: {
    strokes: [
      [[1, 7.7], [15.2, 1.3], [10.1, 14.7], [6.1, 10.1], [1, 7.7]],
      [[6.1, 10.1], [11.7, 4.9]],
    ],
  },
  universe: {
    rings: [[8, 8, 6.7]],
    strokes: [[[2.2, 8.3], [4.1, 5.2], [6.8, 3.2], [10.1, 2.4], [12.4, 3.8], [12.2, 6.7], [9.9, 9.5], [6.9, 11.6], [3.6, 12.4]]],
    points: [[8, 8]],
  },
  capture: {
    frame: [1, 4.5, 15, 13.8, 1.4],
    strokes: [[[4, 4.5], [5.4, 2.3], [10.6, 2.3], [12, 4.5]]],
    rings: [[8, 9, 2.6]],
  },
  studio: {
    rings: [[8, 8, 2.3]],
    strokes: [[[8, 1], [14, 4.5], [14, 11.5], [8, 15], [2, 11.5], [2, 4.5], [8, 1]], [[8, 1], [8, 5.7]], [[14, 11.5], [10, 9.1]], [[2, 11.5], [6, 9.1]]],
  },
  controls: {
    rings: [[4.25, 5.5, 1.7], [11.75, 10.5, 1.7]],
    strokes: [
      [[4.25, 1.1], [4.25, 3.8]], [[4.25, 7.2], [4.25, 14.9]],
      [[11.75, 1.1], [11.75, 8.8]], [[11.75, 12.2], [11.75, 14.9]],
    ],
  },
  display: {
    frame: [.65, 1.7, 15.35, 10.9, 1.35],
    strokes: [[[8, 10.9], [8, 14.35]], [[4.45, 14.35], [11.55, 14.35]]],
  },
  about: {
    rings: [[8, 8, 6.8]],
    strokes: [[[8, 7.65], [8, 11.5]]],
    points: [[8, 4.55]],
  },
  keyboard: {
    frame: [.6, 3.5, 15.4, 12.5, 1.2],
    strokes: [[[5.2, 9.5], [10.8, 9.5]]],
    points: [[3.3, 6.6], [6.4, 6.6], [9.6, 6.6], [12.7, 6.6], [3.3, 9.5], [12.7, 9.5]],
  },
  mouse: {
    frame: [3.6, 1.1, 12.4, 14.9, 4.4],
    strokes: [[[8, 4.2], [8, 6.5]]],
  },
  documentation: {
    strokes: [
      [[8, 3], [4, 2.2], [1.1, 3], [1.1, 12.8], [4.1, 12], [8, 13.4], [11.9, 12], [14.9, 12.8], [14.9, 3], [12, 2.2], [8, 3], [8, 13.4]],
    ],
  },
  community: {
    rings: [[5, 5, 2.2], [11.8, 5.7, 1.8]],
    strokes: [[[1, 13.1], [1.4, 10.4], [5, 9], [8.6, 10.4], [9, 13.1]], [[10, 9.2], [13.2, 9.5], [14.9, 11], [15, 13.1]]],
  },
  source: {
    strokes: [[[5.2, 3.7], [1, 8], [5.2, 12.3]], [[10.8, 3.7], [15, 8], [10.8, 12.3]], [[9.5, 2.7], [6.5, 13.3]]],
  },
  store: {
    frame: [2, 5.9, 14, 14.7, 1.2],
    strokes: [[[5, 5.9], [5, 3.4], [6.5, 1.9], [9.5, 1.9], [11, 3.4], [11, 5.9]]],
  },
};

const secondaryOrbits = {
  controls: {center: [160, 102], radius: 73, sectors: [[180, 0]]},
  universe: {center: [160, 102], radius: 78, sectors: [[180, 0]]},
  about: {center: [180, 138], radius: 110, sectors: [[-125, -235], [-55, 55]]},
};
const orbitAngles = new WeakMap();
for (const orbit of document.querySelectorAll("[data-orbit]")) {
  const {center, radius, sectors} = secondaryOrbits[orbit.dataset.orbit];
  const otherEdition = embedded ? ".community-external" : ".community-embedded";
  const angles = [];
  orbit.style.setProperty("--orbit-width", `${center[0] * 2}px`);
  orbit.style.setProperty("--orbit-height", `${center[1] * 2}px`);
  for (const [index, group] of [...orbit.querySelectorAll("[data-orbit-group]")].entries()) {
    const [start, end] = sectors[index];
    const options = [...group.querySelectorAll(".orbit-option")].filter((option) => !option.matches(otherEdition));
    options.forEach((option, slot) => {
      const degrees = options.length > 1 ? start + (end - start) * slot / (options.length - 1) : (start + end) / 2;
      const angle = degrees * Math.PI / 180;
      angles.push(angle);
      option.style.setProperty("--orbit-x", `${center[0] + radius * Math.cos(angle)}px`);
      option.style.setProperty("--orbit-y", `${center[1] + radius * Math.sin(angle)}px`);
    });
  }
  orbitAngles.set(orbit, angles);
}

function traceMark(points, emit, closed = false) {
  // Place particles at equal arc-length intervals across the whole stroke.
  const end = points.length - (closed ? 0 : 1);
  const segments = [];
  let length = 0;
  for (let i = 0; i < end; i += 1) {
    const [x, y] = points[i];
    const next = points[(i + 1) % points.length];
    const dx = next[0] - x;
    const dy = next[1] - y;
    segments.push({x, y, dx, dy, start: length});
    length += Math.hypot(dx, dy);
  }
  const intervals = Math.max(1, Math.round(length / 1.98));
  let segment = 0;
  for (let i = 0; i < intervals + (closed ? 0 : 1); i += 1) {
    const distance = i * length / intervals;
    while (segment + 1 < segments.length && distance >= segments[segment + 1].start) segment += 1;
    const {x, y, dx, dy, start} = segments[segment];
    const fraction = (distance - start) / ((segments[segment + 1]?.start ?? length) - start);
    emit(x + dx * fraction, y + dy * fraction);
  }
}

function paintMenuMark(mark, emit) {
  const placed = [];
  const point = (x, y) => {
    if (placed.some(([px, py]) => (x - px) ** 2 + (y - py) ** 2 < 1.25 ** 2)) return;
    placed.push([x, y]);
    emit(x, y);
  };
  if (mark.frame) {
    const [left, top, right, bottom, radius] = mark.frame;
    const corners = [[right - radius, top + radius], [right - radius, bottom - radius],
      [left + radius, bottom - radius], [left + radius, top + radius]];
    const outline = corners.flatMap(([x, y], i) => Array.from({length: 7}, (_, step) => {
      const angle = (i - 1 + step / 6) * Math.PI / 2;
      return [x + radius * Math.cos(angle), y + radius * Math.sin(angle)];
    }));
    traceMark(outline, point, true);
  }
  for (const [x, y, radius] of mark.rings ?? []) {
    const count = Math.round(Math.PI * 2 * radius / 1.98);
    for (let i = 0; i < count; i += 1) {
      const angle = Math.PI * 2 * i / count;
      point(x + radius * Math.cos(angle), y + radius * Math.sin(angle));
    }
  }
  for (const stroke of mark.strokes) traceMark(stroke, point);
  for (const [x, y] of mark.points ?? []) point(x, y);
}

const scaleKey = "pixshell.interface-scale";
const scaleOptions = [...document.querySelectorAll("[data-ui-scale]")];
const minimumViewport = {width: 384, height: 360};
let interfaceScale = 1;
let viewportLimited = false;

function layoutInterface(width, height) {
  const layoutWidth = width / interfaceScale;
  const layoutHeight = height / interfaceScale;
  const layout = [];
  if (layoutWidth <= 650) layout.push("narrow");
  if (layoutWidth <= 540) layout.push("stacked");
  if (layoutHeight <= 420 || (layoutWidth <= 540 && layoutHeight <= 575)) layout.push("compact");
  if (layoutWidth >= 710 && layoutHeight >= 690) layout.push("secondary-orbit");
  const arrangement = layout.join(" ");
  if (root.dataset.interfaceLayout !== arrangement) {
    root.dataset.interfaceLayout = arrangement;
    labels.invalidate();
  }
}

function applyInterfaceScale(value) {
  const option = scaleOptions.find((button) => button.dataset.uiScale === value);
  const percent = option?.dataset.uiScale ?? "100";
  interfaceScale = Number(percent) / 100;
  for (const button of scaleOptions) button.setAttribute("aria-pressed", String(button.dataset.uiScale === percent));
  root.dataset.interfaceScale = percent;
  const rect = canvas.getBoundingClientRect();
  layoutInterface(rect.width, rect.height);
  for (const node of document.querySelectorAll("[data-icon]")) paintMark(node, node.dataset.icon);
  labels.setInterfaceScale(viewportLimited ? 1 : interfaceScale);
}

function saveInterfaceScale(value) {
  applyInterfaceScale(value);
  const status = byId("interface-scale-status");
  try {
    if (value === "100") localStorage.removeItem(scaleKey);
    else localStorage.setItem(scaleKey, value);
    status.textContent = "Interface scale " + value + "%.";
  } catch {
    status.textContent = "Interface scale " + value + "% for this session. Browser storage is unavailable.";
  }
  const focused = document.activeElement;
  if (focused && focused.closest("#display-page")) focused.scrollIntoView({block: "nearest"});
}

function paintMark(node, name) {
  node.dataset.icon = name;
  const points = [];
  const point = (x, y, color = "currentColor", spread = 0, opacity = 1) => {
    points.push({
      x: Math.round(x * interfaceScale * 100) / 100,
      y: Math.round(y * interfaceScale * 100) / 100,
      color, spread: spread * interfaceScale, opacity,
    });
  };
  if (name === "orbit-arcs" || name === "galaxy") {
    if (name === "orbit-arcs") {
      const segment = Math.PI * 2 / 7;
      for (let arc = 0; arc < 7; arc += 1) {
        for (let i = 0; i <= 16; i += 1) {
          const angle = -.5 * Math.PI + arc * segment + .25 + i / 16 * (segment - .50);
          point(114 + Math.cos(angle) * 88, 114 + Math.sin(angle) * 88);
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
  } else if (name === "secondary-arcs") {
    const orbit = node.closest("[data-orbit]");
    const {center: [x, y], radius} = secondaryOrbits[orbit.dataset.orbit];
    const angles = orbitAngles.get(orbit);
    const steps = Math.round(2 * Math.PI * radius / 2.85);
    for (let i = 0; i < steps; i += 1) {
      const angle = i * Math.PI * 2 / steps;
      if (angles.some((target) => Math.cos(angle - target) > Math.cos(.20))) continue;
      point(x + radius * Math.cos(angle), y + radius * Math.sin(angle));
    }
  } else if (menuMarks[name]) {
    paintMenuMark(menuMarks[name], point);
  } else {
    marks[name].forEach((row, y) => Array.from(row).forEach((cell, x) => {
      if (cell === "#") point(x * 2, y * 2);
    }));
  }
  const shadows = points.map(({x, y, color, spread}) => x.toFixed(2) + "px " + y.toFixed(2) + "px 0 " + spread + "px " + color);
  node.style.setProperty("--particle-glyph", shadows.join(","));
  labels.registerMark(node, points);
}

let savedScale;
try {
  savedScale = localStorage.getItem(scaleKey);
} catch {
  // The current document still supports scale changes with storage disabled.
}
applyInterfaceScale(savedScale);
for (const button of scaleOptions) button.addEventListener("click", () => saveInterfaceScale(button.dataset.uiScale));
byId("reset-interface-scale").addEventListener("click", () => saveInterfaceScale("100"));
addEventListener("storage", (event) => {
  if (event.key === scaleKey || event.key === null) applyInterfaceScale(event.newValue);
});

const tips = [
  ["Travel through deep space", "The journey curves through newly generated regions. The guide loops while it is open. Pause it or step through the tour at your own pace."],
  ["Your navigation", "The circular menu opens Guide, Travel, Universe, Capture, Controls, Display, and About. Open Travel to start or stop the journey or return to your starting position."],
  ["Move in any direction", "Select the viewport for manual travel. Use W and S to move forward or backward, A and D to move sideways, and E and Q to rise or descend. Steering takes over the journey."],
  ["Look and roll", "Drag the viewport or use the default arrow keys to look. Z and C roll by default. On a touch screen, drag to look and hold the movement arrows to move."],
  ["Choose your route", "Open Travel → Navigation to choose how fast you move and where you look. Adjust travel optimization to spread formation selection work across frames. Hold Shift to boost manual travel, R for cruise, or both for long-range travel."],
  ["Pass through the field", "Distant stars fade smoothly as you pass their near limit. Galaxy formations fade before crossing the camera. Select Return home in Travel to reset your position."],
  ["Adjust your view", "Open Display for Interface scale and Render size. Interface scale changes the controls and text. Render size sets the universe resolution. Display also shows the physical viewport and drawn frame."],
  ["View space without controls", "Use the control icon in the title bar or the center of the circular menu to hide the interface while the journey continues. Restore it to resume the guide where you left it."],
  ["Use the guide your way", "Tab reaches the controls. Enter or Space activates a button. Back, Next and Replay let you steer this guide. It loops until you pause or skip it."],
  ["Find information and policies", "About opens a second menu. Project links to Documentation, Community, GitHub, and the Microsoft Store. Policies contains Privacy, Terms, and License. Both groups use rows when space is limited."],
  ["Choose your controls", "Controls opens a second menu for Keyboard and Mouse. Choose Keyboard, select a command, and press its new key. Escape cancels the change. Mouse explains how to steer with a mouse or touch."],
  ["Create and explore a library", "Open Universe → Formation studio to shape, color, and animate a formation. Save a Deep Field library, then load it into the universe to travel through it."],
  ["Capture your view", "Use Capture to take a PNG screenshot or generate a silent MP4. Choose whether to include the visible controls, and set video resolution, frame rate, duration, and quality."],
  ["Get the latest release", "The newest release arrives first at o0space0o.app. Open Live PixShell in the Windows app to use it, or Return to PixShell to use the installed release."],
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
const studioPanel = byId("studio-panel");
const hub = byId("toggle-menu");
const timeline = byId("tour-timeline");
const guideParts = [byId("tour-progress"), byId("tour-title"), byId("tour-text"), timeline];
const navButtons = [...document.querySelectorAll(".section-button")];
const stepMarks = tips.map(() => timeline.appendChild(document.createElement("span")));
const pageTitles = {
  about: "About PixShell", community: "PixShell community", controls: "Controls", keyboard: "Keyboard shortcuts",
  mouse: "Mouse and touch", documentation: "Documentation", display: "Display", privacy: "PixShell privacy notice",
  terms: "Terms", license: "License",
  store: "Microsoft Store",
  "travel-settings": "Navigation", universe: "Universe", "deep-field": "Deep field", capture: "Capture",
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
  if (currentPanel === tour && !tourPaused && !controlsHidden && !controlsShouldHide && !viewportLimited && !document.hidden) {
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
  if (currentPanel !== tour || controlsShouldHide || viewportLimited) return;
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
    updateInspectionVisibility();
    if (!panel && !controlsHidden && !viewportLimited) previousFocus?.focus({preventScroll: true});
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
    if (focus && !controlsHidden && !viewportLimited) byId("restart-tour").focus({preventScroll: true});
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
    ...(embedded && !nativeCaption ? [navigation.querySelector(".orbit"), byId("orbit-pages")] : [navigation]),
    ...(nativeCaption ? [] : [document.querySelector(".brand"), document.querySelector(".caption-rule")]),
    currentPanel,
    byId("flight-pad"), byId("retry"),
  ];
}

function toggleControls() {
  if (viewportLimited) return;
  controlsShouldHide = !controlsShouldHide;
  const hide = controlsShouldHide;
  stopTourClock();
  if (hide) {
    shortcuts.cancel();
    clearInputs();
    if ((!embedded || nativeCaption) && document.activeElement === hub) reveal.focus({preventScroll: true});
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
      updateInspectionVisibility();
      paintMark(reveal.querySelector(".particle-icon"), hide ? "controls-hidden" : "controls-visible");
      scheduleTour();
    },
  });
}

reveal.addEventListener("click", toggleControls);
hub.addEventListener("click", toggleControls);
if (embedded) addEventListener("pixshell-toggle-controls", toggleControls);

function installNativeCaption() {
  if (!nativeCaption) return;
  const brand = document.querySelector(".brand");
  brand.href = query.get("canvas") === "standard"
    ? "/?embedded=1&caption=1&canvas=standard"
    : "/?embedded=1&caption=1";
  brand.setAttribute("aria-label", "PixShell · o0space0o.app home");
  brand.querySelector(".brand-domain").hidden = false;
  document.title = "PixShell · o0space0o.app";
  const maximize = byId("native-maximize");
  for (const [id, request] of [
    ["native-return", "return"],
    ["native-minimize", "minimize"],
    ["native-maximize", "toggle-maximize"],
    ["native-close", "close"],
  ]) {
    byId(id).addEventListener("click", () => nativeBridge.postMessage("pixshell:" + request));
  }
  nativeBridge.addEventListener("message", ({data}) => {
    if (data !== "pixshell:maximized" && data !== "pixshell:restored") return;
    const maximized = data === "pixshell:maximized";
    const name = maximized ? "Restore window" : "Maximize";
    maximize.setAttribute("aria-label", name);
    maximize.title = name;
    paintMark(maximize.querySelector(".particle-icon"), maximized ? "caption-restore" : "caption-maximize");
  });
  byId("native-return").hidden = false;
  byId("native-window-controls").hidden = false;
  root.dataset.nativeCaption = "true";
  nativeBridge.postMessage("pixshell:caption-ready");
}

function showFlight() {
  const button = byId("open-flight");
  showPanel(flightPanel, button, () => {
    if (!controlsHidden && !viewportLimited) byId("flight-title").focus({preventScroll: true});
  });
}

function showPage(name, button, focus = button) {
  showPanel(libraryPanel, button, () => {
    byId("library-title").textContent = pageTitles[name];
    for (const page of Object.keys(pageTitles)) byId(page + "-page").hidden = page !== name;
    const back = byId("library-back");
    back.hidden = name === button.dataset.menu;
    if (!back.hidden) back.textContent = "Back to " + button.querySelector("[data-particle-text]").textContent;
    libraryPanel.scrollTop = 0;
    libraryScroll.scrollTop = 0;
    if (!controlsHidden && !viewportLimited) byId("library-title").focus({preventScroll: true});
  }, focus);
}

byId("open-flight").addEventListener("click", showFlight);
byId("open-travel-settings").addEventListener("click", () => showPage("travel-settings", byId("open-flight")));
byId("close-flight").addEventListener("click", closePanel);
byId("close-library").addEventListener("click", closePanel);
for (const button of navButtons.filter((button) => button.dataset.menu)) {
  button.addEventListener("click", () => showPage(button.dataset.menu, button));
}
byId("library-back").addEventListener("click", () => {
  if (currentButton === byId("open-flight")) showFlight();
  else showPage(currentButton.dataset.menu, currentButton);
});
for (const button of libraryPanel.querySelectorAll("[data-page]")) {
  const parent = byId(button.closest("[data-menu-parent]").dataset.menuParent);
  button.addEventListener("click", () => showPage(button.dataset.page, parent));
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

const storeListing = byId("store-page").dataset.storeListing;
if (/^https:\/\/apps\.microsoft\.com\/detail\/[a-z\d]{12}$/i.test(storeListing)) {
  byId("store-availability").textContent = embedded
    ? "PixShell for Windows is available for free. Choose Return to PixShell, then About → Microsoft Store to open the listing."
    : "PixShell for Windows is available for free on Microsoft Store.";
  if (!embedded) {
    const storeLink = byId("store-link");
    storeLink.href = storeListing;
    storeLink.target = "_blank";
    storeLink.rel = "noopener";
    storeLink.hidden = false;
  }
}

const activeActions = new Map();
const routeButton = byId("route-style");
const angleButton = byId("camera-angle");
const optimizationInput = byId("travel-optimization");
const optimizationStorageKey = "pixshell.high-speed-optimization";
const seedButton = byId("copy-field-seed");
const qualityOptions = {
  balanced: {pixels: 960 * 540, axis: 1920, description: "Limits the frame to 518,400 pixels to improve animation speed."},
  full: {pixels: 1920 * 1080, axis: 3840, description: "Uses up to 2,073,600 pixels, equivalent to 1920 × 1080."},
  maximum: {pixels: 3840 * 2160, axis: 5120, description: "Uses up to 8,294,400 pixels and 5,120 pixels per axis. Larger frames can reduce animation speed."},
};
const renderBudgetKey = "pixshell.render-budget";
const qualityButtons = [...document.querySelectorAll("[data-quality]")];
const qualityStorageStatus = byId("quality-storage-status");
const sessionBudgetNotice = "This render budget applies for this session. Browser storage is unavailable.";
let quality = "maximum";
let travelOptimization = 0;
try {
  const savedBudget = localStorage.getItem(renderBudgetKey);
  if (qualityButtons.some((button) => button.dataset.quality === savedBudget)) quality = savedBudget;
} catch {
  qualityStorageStatus.textContent = sessionBudgetNotice;
}
try {
  const saved = localStorage.getItem(optimizationStorageKey);
  if (saved === "on") {
    travelOptimization = 50;
    localStorage.setItem(optimizationStorageKey, String(travelOptimization));
  } else if (saved !== null && /^\d{1,3}$/.test(saved)) {
    travelOptimization = Math.min(100, Number(saved));
  }
} catch {
  // The default keeps full detail when a preference cannot be read.
}

function showQualitySelection() {
  for (const button of qualityButtons) button.setAttribute("aria-pressed", String(button.dataset.quality === quality));
  byId("quality-description").textContent = qualityOptions[quality].description;
}

showQualitySelection();
optimizationInput.value = String(travelOptimization);
showTravelOptimization();

let worker;
let engineReady = false;
let ready = false;
let startupTimer;
let startupDeadline;
let startupRemaining = 45_000;
let frameRequest;
let drawing = false;
let previousFrameTime;
let targetSize;
let presentedSize;
let displaySize;
let displayDensity;
let rejectedSize;
let standardContext;
let transferBuffer;
let journeyActive = false;
let coordinateLimitReached = false;
let route = 0;
let angle = 0;
let routeCount = 5;
let angleCount = 5;
let speedLabel = "Cruise";
let routeLabel = "Survey curve";
let angleLabel = "Forward";
let worldSeed;
let studioActive = false;
let studioFrameNeeded = false;
let deepFieldActive = false;
let drag;
const viewportNotice = byId("viewport-limit");
const viewportDocument = byId("viewport-document");
const directArticle = directPage ? byId(root.dataset.entry + "-page") : null;
const directParent = directArticle?.parentNode;
const directNext = directArticle?.nextSibling;
let directWasHidden;
let previousViewportFocus;

const requests = new Map();
let requestId = 0;

function engineRequest(command, payload = {}, transfer = [], signal) {
  return new Promise((resolve, reject) => {
    if (!ready || !worker) {
      reject(new Error("The PixShell engine is unavailable."));
      return;
    }
    signal?.throwIfAborted();
    const id = ++requestId;
    function finish(error, result) {
      requests.delete(id);
      signal?.removeEventListener("abort", cancel);
      if (error) reject(error);
      else resolve(result);
    }
    function cancel() {
      finish(signal.reason ?? new DOMException("Capture cancelled.", "AbortError"));
    }
    requests.set(id, finish);
    signal?.addEventListener("abort", cancel, {once: true});
    try {
      worker.postMessage({type: "studio", id, command, payload}, transfer);
    } catch (error) {
      finish(error);
    }
  });
}

function acceptEngineResult({id, error, result}) {
  requests.get(id)?.(error ? new Error(error) : undefined, result);
}

function showUniverse() {
  showPage("universe", byId("open-universe"));
}

const studio = createFormationStudio({
  panel: studioPanel,
  request: engineRequest,
  currentSeed: () => worldSeed,
  onClose: showUniverse,
  onUseField(result) {
    setField(result);
    deepField.setLibrary(studio.currentLibrary());
    showFlight();
  },
  onNewUniverse(result) {
    setField(result);
    showFlight();
  },
  onPlace() {
    deepField.setPlaced(true);
    byId("flight-notice").textContent = "Formation placed beside your route.";
    showFlight();
  },
  onClearPlacement() {
    deepField.setPlaced(false);
  },
});

const deepFieldPage = byId("deep-field-page");
const deepField = createDeepField({
  panel: deepFieldPage,
  request: engineRequest,
  onUseField(result, openTravel) {
    setField(result);
    if (openTravel) showFlight();
  },
  onPlace() {
    studio.setPlaced(true);
    byId("flight-notice").textContent = "Formation placed beside your route.";
    showFlight();
  },
  onRemove() {
    studio.clearPlacementState();
  },
});

byId("open-studio").addEventListener("click", () => {
  const action = byId("open-studio");
  showPanel(studioPanel, byId("open-universe"), () => {
    byId("studio-title")?.focus({preventScroll: true});
  }, action);
});

function setStudioActive(active) {
  if (studioActive === active) return;
  studioActive = active;
  studioFrameNeeded = active;
  shell.dataset.studioActive = String(active);
  clearInputs();
  resetFrameTime();
  worker?.postMessage({type: "park", active});
  if (active) studio.show();
  else studio.hide();
  scheduleFrame();
}

function updateInspectionVisibility() {
  const visible = !controlsHidden && !viewportLimited;
  setStudioActive(visible && currentPanel === studioPanel);
  const showDeepField = visible && currentPanel === libraryPanel && !deepFieldPage.hidden;
  if (showDeepField === deepFieldActive) return;
  deepFieldActive = showDeepField;
  if (showDeepField) deepField.show();
  else deepField.hide();
}

function setField(result) {
  studio.clearPlacementState();
  deepField.setLoaded(result);
  const description = result.name != null
    ? `${result.name} · ${result.count.toLocaleString("en-US")} formations`
    : "Built-in universe";
  byId("flight-notice").textContent = description;
}

function updateFieldControls() {
  byId("open-studio").disabled = !ready;
  byId("open-deep-field").disabled = !ready;
}

const captureOptions = byId("capture-settings");
const captureProgress = byId("capture-progress");
const captureJob = byId("capture-job");
const captureCancel = byId("cancel-capture");
const captureVideo = byId("export-mp4");
const captureScreenshot = byId("save-screenshot");
const progressMarks = Array.from({length: 40}, () => captureProgress.appendChild(document.createElement("span")));
const captureOptionButtons = [...captureOptions.querySelectorAll("[data-capture-setting]")];
const captureViews = createCaptureView({
  viewport: canvas, request: engineRequest, captureOverlay: labels.captureOverlay,
  studioView: () => studioActive ? studio.captureView() ?? {pending: true} : deepFieldActive ? deepField.captureView() : null,
});
let captureReturn;
const capture = createCapture({...captureViews, update: updateCapture});

function updateCapture(status) {
  const notice = byId("capture-notice");
  const message = status.notice || (status.videoAvailable ? "" : "This browser cannot encode H.264 MP4. PNG screenshots are available.");
  if (notice.textContent !== message) notice.textContent = message;
  const values = {
    controls: status.controls ? "Included" : "Space only",
    duration: status.durationLabel, resolution: status.resolutionLabel,
    "frame-rate": status.frameRateLabel, quality: status.qualityLabel,
  };
  for (const button of captureOptionButtons) {
    const value = button.querySelector("[data-capture-value]");
    const label = values[button.dataset.captureSetting];
    if (value.textContent !== label) value.textContent = label;
    button.disabled = status.busy;
  }
  const focused = document.activeElement;
  const returning = focused === captureCancel;
  if (status.busy && !captureOptions.hidden && captureOptions.contains(focused)) captureReturn = focused;
  captureOptions.hidden = status.busy;
  captureJob.hidden = !status.busy;
  captureScreenshot.disabled = !ready;
  captureVideo.disabled = !ready || !status.videoAvailable;
  if (status.busy && captureReturn && focused === captureReturn) captureCancel.focus({preventScroll: true});
  if (!status.busy && captureReturn) {
    if (returning) captureReturn.focus({preventScroll: true});
    captureReturn = undefined;
  }
  if (status.progress == null) {
    captureProgress.removeAttribute("aria-valuenow");
  } else {
    const percent = Math.floor(status.progress * 100);
    captureProgress.setAttribute("aria-valuenow", String(percent));
    progressMarks.forEach((mark, index) => mark.classList.toggle("reached", index < status.progress * progressMarks.length));
  }
}

for (const button of captureOptionButtons) {
  button.addEventListener("click", () => capture.configure(button.dataset.captureSetting));
}
captureScreenshot.addEventListener("click", () => capture.requestScreenshot());
captureVideo.addEventListener("click", () => capture.requestVideo());
captureCancel.addEventListener("click", () => capture.cancel());
updateCapture(capture.status());
updateFieldControls();

const shortcuts = createShortcuts({
  container: byId("shortcut-list"),
  notice: byId("shortcut-notice"),
  reset: byId("reset-shortcuts"),
  clearInputs,
  isActive: () => !viewportLimited && !controlsHidden && currentPanel === libraryPanel && !byId("keyboard-page").hidden,
});

function sameSize(a, b) {
  return a?.width === b?.width && a?.height === b?.height;
}

function updateSizeReadout(id, text) {
  const node = byId(id);
  if (node.textContent !== text) node.textContent = text;
}

function reportSizes() {
  if (!displaySize || !targetSize) return;
  const format = (size) => size.width + " × " + size.height;
  updateSizeReadout("display-size", format(displaySize));
  if (presentedSize) updateSizeReadout("render-size", format(presentedSize));
  let detail = "Updating the frame size.";
  if (sameSize(targetSize, rejectedSize)) detail = "This frame size is unavailable. Choose a smaller quality mode.";
  else if (sameSize(targetSize, presentedSize)) detail = sameSize(targetSize, displaySize)
    ? "Rendering at physical viewport size."
    : "This quality mode scales the frame to fit the display.";
  updateSizeReadout("render-size-status", detail);
}

function updateViewportLimit(width, height) {
  const limited = width < minimumViewport.width || height < minimumViewport.height;
  if (limited && !directArticle) {
    updateSizeReadout("viewport-actual", "Current viewport " + Math.floor(width) + " × " + Math.floor(height) + " CSS pixels.");
  }
  if (limited === viewportLimited) return;
  viewportLimited = limited;
  if (nativeCaption) reveal.disabled = limited;
  if (limited) {
    const active = document.activeElement;
    const hidesFocus = active === canvas || active?.closest(".navigation, .panel, .pad")
      || (!nativeCaption && active?.closest(".masthead")) || active === reveal;
    previousViewportFocus = hidesFocus ? active : null;
    stopTourClock();
    shortcuts.cancel();
    clearInputs();
    canvas.tabIndex = -1;
    // Settle any in-flight menu change before temporarily presenting a document.
    labels.setInterfaceScale(1);
    shell.dataset.viewportLimited = "true";
    updateInspectionVisibility();
    if (directArticle) {
      directWasHidden = directArticle.hidden;
      directArticle.hidden = false;
      byId("viewport-document-title").textContent = pageTitles[root.dataset.entry];
      viewportDocument.append(directArticle);
      viewportDocument.hidden = false;
      if (previousViewportFocus) viewportDocument.focus({preventScroll: true});
    } else {
      viewportNotice.hidden = false;
      if (previousViewportFocus && shell.dataset.rendererState !== "failed") {
        viewportNotice.focus({preventScroll: true});
      }
    }
    return;
  }

  if (directArticle) {
    directParent.insertBefore(directArticle, directNext);
    directArticle.hidden = directWasHidden;
    viewportDocument.hidden = true;
  }
  viewportNotice.hidden = true;
  delete shell.dataset.viewportLimited;
  canvas.tabIndex = 0;
  labels.setInterfaceScale(interfaceScale);
  updateInspectionVisibility();
  if (previousViewportFocus?.getClientRects().length) previousViewportFocus.focus({preventScroll: true});
  previousViewportFocus = null;
  scheduleTour();
}

function observeDisplay(physicalBox) {
  const rect = canvas.getBoundingClientRect();
  updateViewportLimit(rect.width, rect.height);
  if (rect.width <= 0 || rect.height <= 0) {
    displaySize = undefined;
    resetFrameTime();
    pauseStartupClock();
    return;
  }
  layoutInterface(rect.width, rect.height);
  const ratio = window.devicePixelRatio || 1;
  if (displayDensity !== ratio) labels.invalidate();
  displayDensity = ratio;
  const width = Math.max(1, Math.round(rect.width * ratio));
  const height = Math.max(1, Math.round(rect.height * ratio));
  const credibleBox = physicalBox
    && Math.abs(physicalBox.inlineSize - width) <= 1
    && Math.abs(physicalBox.blockSize - height) <= 1;
  displaySize = {
    width: credibleBox ? Math.max(1, physicalBox.inlineSize) : width,
    height: credibleBox ? Math.max(1, physicalBox.blockSize) : height,
  };
  selectSize();
}

function selectSize() {
  if (!displaySize) return;
  const {width, height} = displaySize;
  const {pixels, axis} = qualityOptions[quality];
  if (width <= axis && height <= axis && width * height <= pixels) {
    targetSize = displaySize;
  } else {
    const scale = Math.min(Math.sqrt(pixels / (width * height)), axis / width, axis / height);
    targetSize = {width: Math.max(1, Math.floor(width * scale)), height: Math.max(1, Math.floor(height * scale))};
  }
  reportSizes();
  scheduleFrame();
  scheduleStartupClock();
}

function pauseStartupClock() {
  if (startupTimer === undefined) return;
  clearTimeout(startupTimer);
  startupTimer = undefined;
  startupRemaining = Math.max(0, startupDeadline - performance.now());
}

function scheduleStartupClock() {
  if (!worker || ready || !displaySize || document.hidden || startupTimer !== undefined) return;
  startupDeadline = performance.now() + startupRemaining;
  startupTimer = setTimeout(() => {
    startupTimer = undefined;
    if (worker && !ready && displaySize && !document.hidden) {
      rendererFailure("PixShell did not draw its first frame in time. Reload to try again.", false);
    }
  }, startupRemaining);
}

function scheduleFrame() {
  const needsFrame = !studioActive || studioFrameNeeded || !sameSize(targetSize, presentedSize);
  if (needsFrame && engineReady && displaySize && !sameSize(targetSize, rejectedSize) && !document.hidden && !drawing && frameRequest === undefined) {
    frameRequest = requestAnimationFrame(requestFrame);
  }
}

function requestFrame(time) {
  frameRequest = undefined;
  if (!worker || !displaySize || document.hidden) return;
  drawing = true;
  // Some browser scale changes update DPR without delivering a layout or media event.
  if (displayDensity !== (window.devicePixelRatio || 1)) observeDisplay();
  if (!displaySize || sameSize(targetSize, rejectedSize)) {
    drawing = false;
    return;
  }
  const seconds = studioActive || previousFrameTime === undefined ? 0 : Math.min(1, Math.max(0, (time - previousFrameTime) / 1000));
  studioFrameNeeded = false;
  previousFrameTime = time;
  const buffer = transferBuffer;
  transferBuffer = undefined;
  worker.postMessage({type: "draw", seconds, ...targetSize, buffer}, buffer ? [buffer] : []);
}

function rejectFrame({width, height}) {
  rejectedSize = {width, height};
  drawing = false;
  resetFrameTime();
  clearInputs();
  reportSizes();
  scheduleFrame();
}

function acceptFrame({width, height, buffer, fieldReady}) {
  if (buffer) {
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    standardContext.putImageData(new ImageData(new Uint8ClampedArray(buffer), width, height), 0, 0);
    transferBuffer = buffer;
  }
  const actual = {width, height};
  if (!sameSize(actual, presentedSize)) {
    presentedSize = actual;
    reportSizes();
  }
  drawing = false;
  if (!ready && fieldReady) {
    ready = true;
    pauseStartupClock();
    startup.hidden = true;
    shell.dataset.rendererState = "ready";
    updateControls();
    if (!directPage && !motion.matches && !currentPanel) openTour(false);
  }
  scheduleFrame();
}

function resetFrameTime() {
  if (frameRequest !== undefined) cancelAnimationFrame(frameRequest);
  frameRequest = undefined;
  previousFrameTime = undefined;
}

function monitorDisplay() {
  if (typeof ResizeObserver === "function") {
    const observer = new ResizeObserver(([entry]) => observeDisplay(entry.devicePixelContentBoxSize?.[0]));
    try {
      observer.observe(canvas, {box: "device-pixel-content-box"});
    } catch {
      observer.observe(canvas);
    }
  }
  function watchDensity() {
    observeDisplay();
    const density = matchMedia("(resolution: " + window.devicePixelRatio + "dppx)");
    function onChange() {
      if (density.removeEventListener) density.removeEventListener("change", onChange);
      else density.removeListener(onChange);
      watchDensity();
    }
    if (density.addEventListener) density.addEventListener("change", onChange);
    else density.addListener(onChange);
  }
  watchDensity();
  addEventListener("resize", () => observeDisplay(), {passive: true});
}

function updateControls() {
  journey.disabled = !ready;
  slower.disabled = !ready;
  faster.disabled = !ready;
  reset.disabled = !ready;
  routeButton.disabled = !ready;
  angleButton.disabled = !ready;
  optimizationInput.disabled = !ready;
  travelSpeedReadout.hidden = !ready;
  for (const notice of coordinateNotices) notice.hidden = !ready || !coordinateLimitReached;
  for (const pad of document.querySelectorAll("[data-flight]")) pad.disabled = !ready;
  updateFieldControls();
  updateCapture(capture.status());
  if (!ready) return;
  state.textContent = journeyActive ? "Journey active" : "Manual travel";
  state.dataset.active = String(journeyActive);
  travelSpeedReadout.textContent = speedLabel;
  byId("gear").textContent = speedLabel;
  byId("route-value").textContent = routeLabel;
  byId("angle-value").textContent = angleLabel;
  seedButton.hidden = !worldSeed;
  byId("travel-seed").textContent = worldSeed ?? "";
  journey.textContent = journeyActive ? "Stop journey" : "Start journey";
}

function showTravelOptimization() {
  const percentage = optimizationInput.value + "%";
  optimizationInput.setAttribute("aria-valuetext", percentage);
  byId("travel-optimization-value").textContent = percentage;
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
  const padPointers = [...activeActions.keys()].filter((source) => source.startsWith("pad:"))
    .map((source) => Number(source.slice(4)));
  activeActions.clear();
  if (drag && canvas.hasPointerCapture(drag.id)) canvas.releasePointerCapture(drag.id);
  drag = undefined;
  for (const pad of document.querySelectorAll("[data-flight]")) {
    for (const pointer of padPointers) {
      if (pad.hasPointerCapture(pointer)) pad.releasePointerCapture(pointer);
    }
    pad.dataset.held = "false";
  }
  sendCommand(4);
}

function failure(message) {
  ready = false;
  engineReady = false;
  pauseStartupClock();
  resetFrameTime();
  worker?.terminate();
  worker = undefined;
  for (const finish of requests.values()) finish(new Error(message));
  drawing = false;
  clearInputs();
  state.textContent = "Unavailable";
  state.dataset.active = "false";
  startup.hidden = false;
  shell.dataset.rendererState = "failed";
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
routeButton.addEventListener("click", () => {
  if (ready) worker.postMessage({type: "travel-profile", profile: "route", index: (route + 1) % routeCount});
});
angleButton.addEventListener("click", () => {
  if (ready) worker.postMessage({type: "travel-profile", profile: "angle", index: (angle + 1) % angleCount});
});
optimizationInput.addEventListener("input", showTravelOptimization);
optimizationInput.addEventListener("change", () => {
  if (!ready) return;
  travelOptimization = optimizationInput.valueAsNumber;
  showTravelOptimization();
  worker.postMessage({type: "travel-optimization", level: travelOptimization});
  const notice = byId("travel-notice");
  try {
    localStorage.setItem(optimizationStorageKey, String(travelOptimization));
    notice.textContent = "";
  } catch {
    notice.textContent = "This setting applies for this session. Browser storage is unavailable.";
  }
});
seedButton.addEventListener("click", async () => {
  const notice = byId("travel-notice");
  try {
    await navigator.clipboard.writeText(worldSeed);
    notice.textContent = "World seed copied.";
  } catch {
    notice.textContent = "The browser could not copy the world seed. Select the displayed seed to copy it manually.";
  }
});
for (const button of qualityButtons) {
  button.addEventListener("click", () => {
    rejectedSize = undefined;
    quality = button.dataset.quality;
    showQualitySelection();
    try {
      localStorage.setItem(renderBudgetKey, quality);
      qualityStorageStatus.textContent = "Render budget saved in this browser.";
    } catch {
      qualityStorageStatus.textContent = sessionBudgetNotice;
    }
    selectSize();
  });
}
addEventListener("blur", clearInputs);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    clearInputs();
    resetFrameTime();
    pauseStartupClock();
  } else {
    observeDisplay();
    scheduleFrame();
  }
  scheduleTour();
});
document.addEventListener("keydown", (event) => {
  if (viewportLimited || event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
  if (event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && ["F8", "F9"].includes(event.code) && ready) {
    event.preventDefault();
    if (event.repeat) return;
    if (capture.status().busy) {
      if (event.code === "F9") {
        if (controlsHidden) toggleControls();
        showPage("capture", byId("open-capture"));
      }
    } else if (event.code === "F8") capture.requestScreenshot();
    else capture.requestVideo();
    return;
  }
  if ((event.code === "Escape" || event.key === "Escape") && !controlsHidden && currentPanel) {
    if (studioActive) showUniverse();
    else closePanel();
    return;
  }
  if (!event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && ["F1", "F2"].includes(event.code)) {
    event.preventDefault();
    if (event.repeat) return;
    if (event.code === "F1") {
      if (controlsHidden) toggleControls();
      openTour(true);
    } else toggleControls();
    return;
  }
  if (studioActive) return;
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
  if (viewportLimited || !ready || event.button !== 0 || drag) return;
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
for (const name of ["pointercancel", "lostpointercapture"]) {
  canvas.addEventListener(name, (event) => {
    if (drag?.id === event.pointerId) drag = undefined;
  });
}

for (const pad of document.querySelectorAll("[data-flight]")) {
  const action = Number(pad.dataset.flight);
  const keySource = "pad-key:" + action;
  pad.addEventListener("pointerdown", (event) => {
    if (viewportLimited || !ready || event.button !== 0) return;
    event.preventDefault();
    pad.setPointerCapture(event.pointerId);
    pad.dataset.held = "true";
    press("pad:" + event.pointerId, action);
  });
  for (const name of ["pointercancel", "lostpointercapture"]) {
    pad.addEventListener(name, (event) => {
      pad.dataset.held = "false";
      release("pad:" + event.pointerId);
    });
  }
  pad.addEventListener("keydown", (event) => {
    if (viewportLimited || event.isComposing || (event.key !== " " && event.key !== "Enter" && event.code !== "Space" && event.code !== "Enter")) return;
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

const standardCanvas = byId("standard-canvas");
const canTransfer = typeof canvas.transferControlToOffscreen === "function";
const requestedCanvas = new URLSearchParams(location.search).get("canvas");
const useStandard = requestedCanvas === "standard" || (!canTransfer && requestedCanvas !== "worker");
standardCanvas.addEventListener("click", () => {
  const url = new URL(location.href);
  url.searchParams.set("canvas", "standard");
  location.replace(url);
});

function rendererFailure(message, allowStandard) {
  failure(message);
  standardCanvas.hidden = !allowStandard || useStandard;
}

installNativeCaption();
monitorDisplay();
shell.dataset.rendererState = "starting";
if (useStandard) byId("startup-title").textContent = "Loading the Deep Field with Standard canvas";
try {
  if (typeof Worker !== "function" || typeof WebAssembly !== "object") {
    rendererFailure("PixShell requires WebAssembly and module workers.", false);
  } else if (!canTransfer && !useStandard) {
    rendererFailure("This browser does not transfer a canvas to a worker. Choose Standard canvas to run the same PixShell renderer.", true);
  } else {
    let detached;
    if (useStandard) {
      standardContext = canvas.getContext("2d", {alpha: false});
      if (!standardContext) throw new Error("This browser could not create the standard canvas.");
    } else {
      detached = canvas.transferControlToOffscreen();
    }
    byId("render-presentation").textContent = useStandard ? "Standard canvas" : "Worker canvas";
    worker = new Worker(new URL("./Engine worker.js", import.meta.url), {type: "module"});
    worker.addEventListener("error", () => rendererFailure("The browser could not run the PixShell worker.", false));
    worker.addEventListener("message", ({data}) => {
      try {
        if (data.type === "error") rendererFailure(data.message, Boolean(data.allowStandard));
        else if (data.type === "initialized") {
          setField(data.field);
          engineReady = true;
          scheduleFrame();
        } else if (data.type === "frame") acceptFrame(data);
        else if (data.type === "size-rejected") rejectFrame(data);
        else if (data.type === "studio-result") acceptEngineResult(data);
        else if (data.type === "controls") {
          journeyActive = data.journey;
          coordinateLimitReached = data.coordinateLimitReached;
          route = data.route;
          angle = data.angle;
          ({speedLabel, routeLabel, angleLabel} = data);
          routeCount = data.styleCount ?? routeCount;
          angleCount = data.angleCount ?? angleCount;
          worldSeed = data.seed;
          updateControls();
        }
      } catch (error) {
        rendererFailure(error.message, false);
      }
    });
    worker.postMessage({
      type: "initialize",
      canvas: detached,
      reducedMotion: motion.matches,
      travelOptimization,
    }, detached ? [detached] : []);
    scheduleStartupClock();
  }
} catch (error) {
  rendererFailure(error.message, !useStandard);
}

fetch(new URL("./release.json", document.baseURI))
  .then((response) => response.ok ? response.json() : null)
  .then((build) => {
    if (build?.product === "PixShell Web" && /^[0-9]+\.[0-9]+\.[0-9]+$/.test(build.version)) {
      byId("edition").textContent = "Web " + build.version;
    }
  })
  .catch(() => {});
