import {exportBaseline, exportLibrary, readFormationPlan, readInspection, readStudioFiles} from "./Studio files.js";

const tabs = ["Library", "Catalog", "Shape", "Light", "Motion", "Variants", "View", "Universe"];
const families = {
  spiral: "Spiral",
  barred_spiral: "Barred spiral",
  elliptical: "Elliptical",
  globular_cluster: "Globular cluster",
  star: "Star",
  cloud: "Gas and dust cloud",
};
const layers = ["Rendered", "Skeleton", "Stars", "Gas", "Dust"];
const angles = [["Face-on", 0, 90], ["Oblique", 18.3346, 52.1392], ["Edge-on", 0, 0]];
const winding = {logarithmic: "Logarithmic", variable_pitch: "Variable pitch"};
const cloudShapes = {
  diffuse: "Diffuse cloud", shell: "Shell", nested_shell: "Nested shells", bipolar: "Bipolar lobes",
  quadrupolar: "Quadrupolar lobes", torus: "Torus", barrel: "Open barrel", bow_shock: "Bow shock",
  filaments: "Filaments", pillars: "Pillars", jets: "Collimated jets", filled_center: "Filled center",
};
const rowsPerPage = 4;
const libraryLimit = 32_768;
const defaultView = () => ({azimuth: 0, elevation: 90, exposure: 1, distance: 3.2, channels: "rendered", bounds: false, follow: true});
const defaultBatch = () => ({seed: "0000000000000001", count: 16, shape: .62, light: .5, motion: 0});
const number = (value) => Number(value.toPrecision(8)).toString();
const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const nextKey = (options, key) => {
  const keys = Object.keys(options);
  return keys[(keys.indexOf(key) + 1) % keys.length];
};
const title = (id) => id[0].toUpperCase() + id.slice(1).replace(/-+/g, " ");

const spiralRows = [
  ["Spiral arms", "shape.arms", "whole"], ["Pitch (degrees)", "shape.pitch_degrees"],
  ["Arm width", "shape.arm_width"], ["Disk height", "shape.disk_height"],
  ["Bulge radius", "shape.bulge_radius"], ["Disk warp", "shape.warp"], ["Arm asymmetry", "shape.asymmetry"],
];
const profileRows = {
  elliptical: [
    ["Axis ratio", "profile.axis_ratio"], ["Thickness", "profile.thickness"],
    ["Sérsic index", "profile.sersic_index"], ["Effective radius", "profile.effective_radius"],
  ],
  globular_cluster: [
    ["Stellar anchors", "profile.stars", "whole"], ["Core radius", "profile.core_radius"],
    ["Outer radius", "profile.outer_radius"], ["Giant fraction", "profile.giant_fraction"],
    ["Temperature scale", "profile.temperature_scale"],
  ],
  star: [
    ["Temperature (K)", "profile.temperature_kelvin"], ["Limb darkening", "profile.limb_darkening"],
    ["Granulation", "profile.granulation"], ["Active regions", "profile.activity"],
  ],
  cloud: [
    ["Cloud axis ratio", "profile.axis_ratio"], ["Cavity radius", "profile.cavity"],
    ["Shell thickness", "profile.thickness"], ["Density structure", "profile.structure"],
  ],
};
const motionBasics = [
  ["Spin (rad/s)", "motion.rotation_radians_per_second"], ["Orbit period (s)", "motion.orbit_period_seconds"],
  ["Orbit radius (ly)", "motion.orbit_radius_light_years"],
];
const motionDetails = [
  ["Orbit axis ratio", "motion.orbit_axis_ratio", "orbit-ratio", 1],
  ["Orbit tilt (degrees)", "motion.orbit_inclination_radians", "orbit-tilt", 0],
  ["Orbit heading (degrees)", "motion.orbit_ascending_node_radians", "orbit-heading", 0],
  ["Phase (radians)", "motion.phase_radians"],
  ["Duration (s)", "motion.duration_seconds"], ["Fade in (s)", "motion.fade_in_seconds"],
  ["Fade out (s)", "motion.fade_out_seconds"],
];
const starlight = ["Older starlight", "appearance.stellar_light"];
const stellarColor = ["Older stars RGB", "appearance.stellar_color", "rgb"];
const youngColor = ["Young stars RGB", "appearance.young_color", "rgb"];

function seed(value) {
  const digits = value.replace(/^0x/i, "").toLowerCase();
  if (!/^[\da-f]{1,16}$/.test(digits)) throw new Error("Enter up to 16 hexadecimal digits.");
  return digits.padStart(16, "0");
}

export function freshSeed() {
  const [noise] = crypto.getRandomValues(new BigUint64Array(1));
  return BigInt.asUintN(64, BigInt(Date.now()) << 18n ^ noise).toString(16).padStart(16, "0");
}

export function previewPixelSize({width: cssWidth, height: cssHeight}) {
  const density = Math.min(devicePixelRatio || 1, 5120 / cssWidth, 5120 / cssHeight,
    Math.sqrt(8_294_400 / (cssWidth * cssHeight)));
  return {
    width: Math.max(1, Math.floor(cssWidth * density)),
    height: Math.max(1, Math.floor(cssHeight * density)),
  };
}

function seedVariant(base, index) {
  if (index === 0) return base;
  const mask = (value) => BigInt.asUintN(64, value);
  let value = mask(BigInt("0x" + base) + BigInt(index) * 0x9e3779b97f4a7c15n);
  value = mask((value ^ value >> 30n) * 0xbf58476d1ce4e5b9n);
  value = mask((value ^ value >> 27n) * 0x94d049bb133111ebn);
  return (value ^ value >> 31n).toString(16).padStart(16, "0");
}

function decimal(text) {
  if (!/^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(text) || !Number.isFinite(Number(text))) {
    throw new Error("Enter a finite decimal value.");
  }
  return Number(text);
}

function numeric(text, min, max, whole = false) {
  const value = decimal(text);
  if (value < min || value > max || (whole && !Number.isInteger(value))) {
    throw new Error(`Enter ${whole ? "a whole number" : "a value"} from ${min} to ${max}.`);
  }
  return value;
}

function inputValue(text, kind) {
  if (kind === "seed") return seed(text);
  if (kind === "text" || kind === "query") return text;
  if (kind === "whole") return numeric(text, 0, Number.MAX_SAFE_INTEGER, true);
  if (kind === "orbit-ratio") return numeric(text, 0.1, 1);
  if (kind === "orbit-tilt") return numeric(text, 0, 180) * Math.PI / 180;
  if (kind === "orbit-heading") return numeric(text, -360, 360) * Math.PI / 180;
  if (kind === "rgb") {
    const values = text.split(",");
    if (values.length !== 3) throw new Error("Enter three linear RGB values separated by commas.");
    return values.map((value) => numeric(value.trim(), 0, 1));
  }
  return decimal(text);
}

function fieldHint(kind) {
  return {
    seed: "Enter up to 16 hexadecimal digits.",
    text: "Use lowercase letters, digits and hyphens.",
    query: "Enter part of a name or identifier. Clear it to show every type in the selected group.",
    whole: "Enter a whole number.",
    rgb: "Enter three linear RGB values from 0 to 1, separated by commas.",
    "orbit-ratio": "Enter 1 for a circle or a value down to 0.1 for a narrower ellipse.",
    "orbit-tilt": "Enter an angle from 0 to 180 degrees relative to the formation plane.",
    "orbit-heading": "Enter a heading from −360 to 360 degrees in the formation plane.",
  }[kind] ?? "Enter a finite decimal value.";
}

function particleText(tag, value) {
  const node = document.createElement(tag);
  node.dataset.particleText = "";
  node.textContent = value;
  return node;
}

function button(label, action, attrs = {}) {
  const node = particleText("button", label);
  node.type = "button";
  node.className = "quiet";
  node.dataset.studioAction = action;
  for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
  return node;
}

function headerMarkup() {
  return `
    <header class="studio-heading">
      <div>
        <h2 id="studio-title" tabindex="-1" aria-describedby="studio-travel-description" data-particle-text>Formation studio</h2>
        <p id="studio-travel-description" hidden>Travel pauses while Formation studio is visible.</p>
        <p id="studio-selection" data-particle-text></p>
      </div>
      <button class="quiet" type="button" data-studio-action="close" data-particle-text>‹ Universe</button>
    </header>
    <div id="studio-tabs" role="tablist" aria-label="Formation settings"></div>
    <div class="studio-workspace">
      <section id="studio-settings" role="tabpanel"></section>
      <section class="studio-preview" aria-label="Formation preview">
        <div class="studio-button-row">
          <button id="studio-angle" class="quiet" type="button" data-studio-action="angle" aria-label="Preview angle" data-particle-text>Face-on</button>
          <button id="studio-layer" class="quiet" type="button" data-studio-action="layer" aria-label="Preview layer" data-particle-text>Rendered</button>
          <button id="studio-bounds" class="quiet" type="button" data-studio-action="bounds" aria-pressed="false" data-particle-text>Bounds</button>
        </div>
        <div class="studio-preview-frame">
          <canvas id="studio-preview-image" aria-label="Procedural three-dimensional formation" role="img"></canvas>
          <p id="studio-preview-status" role="status" data-particle-text>Preparing formation…</p>
        </div>
        <div class="studio-timeline">
          <output id="studio-time" aria-label="Timeline time" data-particle-text></output>
          <div class="studio-button-row">
            <button class="quiet" type="button" data-studio-action="back-second" aria-label="Back one second" data-particle-text>−1 s</button>
            <button id="studio-play" class="quiet" type="button" data-studio-action="play" data-particle-text>Play</button>
            <button class="quiet" type="button" data-studio-action="next-second" aria-label="Forward one second" data-particle-text>+1 s</button>
          </div>
          <div id="studio-preview-actions" class="studio-button-row"></div>
        </div>
      </section>
    </div>
    <p id="studio-notice" role="status" data-particle-text></p>
    <input id="studio-file-input" type="file" accept=".deepfield,.json,.zip" multiple hidden>
    <input id="studio-plan-input" type="file" accept=".json,application/json" hidden>
  `;
}

export function createFormationStudio({panel, request, onClose, onUseField, onPlace, onClearPlacement, onNewUniverse, currentSeed}) {
  panel.innerHTML = headerMarkup();
  const element = (id) => panel.querySelector("#studio-" + id);
  const canvas = element("preview-image");
  const context = canvas.getContext("2d", {alpha: true});
  const fileInput = element("file-input");
  const planInput = element("plan-input");
  const settings = element("settings");
  const tabList = element("tabs");
  let library;
  let catalog;
  let catalogCategory = "";
  let catalogGroup = "";
  let catalogQuery = "";
  let catalogIndex = 0;
  let libraryEdited = false;
  let pendingReplacement;
  let presets;
  let selected = 0;
  let section = tabs[0];
  let page = 0;
  let view = defaultView();
  let batch = defaultBatch();
  let universeSeed = freshSeed();
  let angle = 0;
  let baseSeed;
  let study = 0;
  let removal;
  let placed = false;
  let active = false;
  let busy = false;
  let edit;
  let rowActions = new Map();
  let shownFrame;
  let generation = 0;
  let sequence = 0;
  let frameRequest = false;
  let renderPending = false;
  let time = 0;
  let playStart;
  let playOnReturn = false;
  let suspendedAt;
  let drag;

  const recipe = () => library?.formations[selected];
  const duration = () => recipe()?.motion.duration_seconds ?? 0;
  const tell = (message) => { element("notice").textContent = message; };
  const waiting = (message) => {
    element("preview-status").textContent = message;
    element("preview-status").hidden = !message;
  };
  const atTab = (name) => tabList.querySelector('[data-studio-action="tab-' + name + '"]');
  const inCatalogCategory = (entry) => !catalogCategory || entry.category === catalogCategory;
  const catalogMatches = () => {
    const query = catalogQuery.toLowerCase();
    return (catalog ?? []).filter((entry) => inCatalogCategory(entry)
      && (!catalogGroup || entry.subcategory === catalogGroup)
      && (!query || entry.id.includes(query) || entry.name.toLowerCase().includes(query)));
  };
  const catalogChoice = () => catalogMatches()[catalogIndex];
  const nextChoice = (choices, current) => choices[(choices.indexOf(current) + 1) % choices.length];

  for (const name of tabs) {
    const tab = button(name, "tab-" + name, {role: "tab", "aria-controls": settings.id});
    tab.id = "studio-tab-" + name.toLowerCase();
    tabList.append(tab);
  }

  function invalidate(clear = false) {
    generation += 1;
    renderPending = true;
    if (clear) {
      shownFrame = null;
      context?.clearRect(0, 0, canvas.width, canvas.height);
      waiting("Preparing formation…");
      updateStatus();
    }
    queueFrame();
  }

  function queueFrame() {
    if (!active || document.hidden || !canvas.getClientRects().length || frameRequest
        || !recipe() || (!renderPending && playStart === undefined)) return;
    frameRequest = true;
    requestAnimationFrame(draw);
  }

  function setTime(next, keepPlaying = false) {
    time = clamp(next, 0, duration());
    if (!keepPlaying) playStart = undefined;
    updatePlayback();
    invalidate();
  }

  function updatePlayback() {
    const text = time.toFixed(1) + " / " + duration().toFixed(1) + " s";
    if (element("time").textContent !== text) element("time").textContent = text;
    const label = playStart === undefined ? "Play" : "Pause";
    if (element("play").textContent !== label) element("play").textContent = label;
    element("play").setAttribute("aria-pressed", String(playStart !== undefined));
  }

  async function draw() {
    const requested = generation;
    try {
      if (!active || !recipe()) return;
      const {width: cssWidth, height: cssHeight} = canvas.getBoundingClientRect();
      if (cssWidth <= 0 || cssHeight <= 0) return;
      if (!context) throw new Error("The browser could not create the formation preview canvas.");
      const {width, height} = previewPixelSize({width: cssWidth, height: cssHeight});
      if (playStart !== undefined) {
        time = Math.min(duration(), (performance.now() - playStart) / 1000);
        if (time >= duration()) playStart = undefined;
        updatePlayback();
      }
      const appearance = {recipe: recipe(), view: {...view}, time, width, height};
      const ticket = ++sequence;
      renderPending = false;
      if (!shownFrame) waiting("Preparing formation…");
      const image = await request("preview", appearance);
      if (!active || requested !== generation || ticket !== sequence) return;
      if (canvas.width !== image.width) canvas.width = image.width;
      if (canvas.height !== image.height) canvas.height = image.height;
      context.putImageData(new ImageData(new Uint8ClampedArray(image.buffer), image.width, image.height), 0, 0);
      const first = !shownFrame;
      shownFrame = {recipe: appearance.recipe, view: appearance.view, time: appearance.time,
        spatialSamples: image.spatialSamples};
      if (first) {
        waiting("");
        updateStatus();
      }
    } catch (error) {
      if (!active || requested !== generation) return;
      playStart = undefined;
      renderPending = false;
      waiting(error.message);
      updatePlayback();
    } finally {
      frameRequest = false;
      queueFrame();
    }
  }

  async function transact(operation) {
    if (busy) return;
    busy = true;
    tell("");
    updateStatus();
    try {
      await operation();
    } catch (error) {
      tell(error.message);
    } finally {
      busy = false;
      updateStatus();
    }
  }

  function select(index, inspection = null) {
    selected = index;
    baseSeed = recipe()?.seed;
    study = 0;
    page = 0;
    edit = undefined;
    time = inspection?.time ?? 0;
    playStart = undefined;
    view = inspection?.view ?? {...view, channels: "rendered"};
    if (inspection) angle = -1;
    populate();
    invalidate(true);
  }

  function install(field, inspection = null) {
    if (!field.formations.length) throw new Error("A Studio library needs at least one formation.");
    library = field;
    libraryEdited = false;
    removal = undefined;
    select(0, inspection);
  }

  async function replace(next, resetView = false, resetSeed = false) {
    if (library.formations.some((formation, index) => index !== selected && formation.id === next.id)) {
      throw new Error("The library already contains " + next.id + ".");
    }
    const canonical = await request("validate-recipe", {recipe: next});
    library.formations[selected] = canonical;
    libraryEdited = true;
    if (resetSeed) {
      baseSeed = canonical.seed;
      study = 0;
    }
    if (resetView) {
      view.channels = "rendered";
      playStart = undefined;
      time = 0;
    }
    time = Math.min(time, duration());
    edit = undefined;
    populate(true);
    invalidate(true);
  }

  const valueField = (label, value, apply, kind = "decimal") => ({label, value, apply, kind});
  const choiceField = (label, value, choose) => ({label, value, choose});

  function recipeField([label, path, kind = "decimal", defaultValue]) {
    const [parent, child] = path.split(".");
    let value = (child ? recipe()[parent][child] : recipe()[parent]) ?? defaultValue;
    if (kind === "orbit-tilt" || kind === "orbit-heading") value *= 180 / Math.PI;
    return valueField(label, Array.isArray(value) ? value.map(number).join(", ") :
      typeof value === "number" ? number(value) : value, async (text) => {
      const next = structuredClone(recipe());
      const value = inputValue(text, kind);
      if (child) next[parent][child] = value;
      else next[parent] = value;
      await replace(next, false, path === "seed");
    }, kind);
  }

  function recipeFor(family, original) {
    const template = presets.formations.find((formation) => formation.family === family);
    return {...structuredClone(template), id: original.id, seed: original.seed, motion: structuredClone(original.motion)};
  }

  function tabFields() {
    const current = recipe();
    if (!current) return [];
    const from = (rows) => rows.map(recipeField);
    const viewField = (label, key, min, max) => valueField(label, number(view[key]), (text) => {
      view[key] = numeric(text, min, max);
      if (["azimuth", "elevation"].includes(key)) angle = -1;
      invalidate();
    });
    if (section === "Catalog") {
      if (!catalog) return [];
      const categories = ["", ...new Set(catalog.map((entry) => entry.category))];
      const groups = ["", ...new Set(catalog.filter(inCatalogCategory).map((entry) => entry.subcategory))];
      const matches = catalogMatches();
      const entry = matches[catalogIndex];
      return [
        choiceField("Category", catalogCategory || "All categories", () => {
          catalogCategory = nextChoice(categories, catalogCategory);
          catalogGroup = "";
          catalogIndex = 0;
        }),
        choiceField("Group", catalogGroup || "All groups", () => {
          catalogGroup = nextChoice(groups, catalogGroup);
          catalogIndex = 0;
        }),
        valueField("Find type", catalogQuery, (text) => {
          catalogQuery = text;
          catalogIndex = 0;
        }, "query"),
        choiceField("Formation type", entry ? `${entry.name} · ${catalogIndex + 1} / ${matches.length}` : "No matching types",
          () => moveCatalog(1)),
      ];
    }
    if (section === "Library") {
      const fields = [valueField("Formation number", String(selected + 1),
        (text) => select(numeric(text, 1, library.formations.length, true) - 1), "whole"),
      ...from([["Identifier", "id", "text"], ["Seed", "seed", "seed"]])];
      if (presets && current.generator_revision < presets.generator_version) {
        fields.push(choiceField("Upgrade a copy", current.generator_revision + " → " + presets.generator_version,
          () => addFormation(true, presets.generator_version)));
      }
      return fields;
    }
    if (section === "Shape") {
      const fields = presets ? [choiceField("Formation", families[current.family],
        () => replace(recipeFor(nextKey(families, current.family), current), true))] : [];
      if (current.family === "star" && presets) {
        const exemplars = presets.formations.filter((formation) => formation.family === "star");
        const position = exemplars.findIndex((formation) => formation.scale_light_years === current.scale_light_years
          && Object.keys(current.profile).every((key) => formation.profile[key] === current.profile[key]));
        fields.push(choiceField("Stellar preset", position < 0 ? "Custom" : title(exemplars[position].id), () => {
          const next = exemplars[(position + 1) % exemplars.length];
          return replace({...current, profile: next.profile, scale_light_years: next.scale_light_years}, true);
        }));
      }
      if (!current.profile) {
        fields.push(choiceField("Arm equation", winding[current.shape.winding], () => replace({
          ...current, shape: {...current.shape, winding: nextKey(winding, current.shape.winding)},
        })));
      }
      if (current.family === "cloud") {
        fields.push(choiceField("Cloud shape", cloudShapes[current.profile.shape], () => replace({
          ...current, profile: {...current.profile, shape: nextKey(cloudShapes, current.profile.shape)},
        })));
      }
      return [...fields, ...from(profileRows[current.family] ?? spiralRows), recipeField(["Radius (light-years)", "scale_light_years"])];
    }
    if (section === "Light") {
      const light = {
        elliptical: [stellarColor, starlight, ...(current.generator_revision >= 4 ? [["Dust extinction", "appearance.dust_density"]] : [])],
        globular_cluster: [stellarColor, youngColor, starlight],
        star: [["Photospheric light", "appearance.stellar_light"]],
        cloud: [
          ["Gas RGB", "appearance.gas_color", "rgb"], ["Gas emission", "appearance.gas_light"],
          ["Secondary emission RGB", "appearance.young_color", "rgb"],
          ["Secondary emission", "appearance.arm_light"], ["Dust extinction", "appearance.dust_density"],
        ],
      }[current.family] ?? [stellarColor, youngColor, ["Gas RGB", "appearance.gas_color", "rgb"], starlight,
        ["Arm starlight", "appearance.arm_light"], ["Gas emission", "appearance.gas_light"], ["Dust extinction", "appearance.dust_density"]];
      return [...from(light), viewField("Preview exposure", "exposure", .05, 8)];
    }
    if (section === "Motion") {
      const direction = choiceField("Orbit direction", current.motion.orbit_retrograde ? "Retrograde" : "Prograde",
        () => replace({...current, motion: {...current.motion, orbit_retrograde: !current.motion.orbit_retrograde}}));
      return [...from(motionBasics), direction, ...from(motionDetails), valueField("Timeline time (seconds)", number(time),
        (text) => setTime(numeric(text, 0, duration())))];
    }
    if (section === "Variants") {
      return [
        valueField("Variant count", String(batch.count), (text) => { batch.count = numeric(text, 1, libraryLimit, true); }, "whole"),
        valueField("Batch seed", batch.seed, (text) => { batch.seed = seed(text); }, "seed"),
        ...["shape", "light", "motion"].map((key) => valueField(title(key) + " spread", number(batch[key]),
          (text) => { batch[key] = numeric(text, 0, 1); })),
      ];
    }
    if (section === "View") {
      return [viewField("Camera distance (radii)", "distance", 1.5, 13), viewField("Camera azimuth (degrees)", "azimuth", -360, 360),
        viewField("Camera elevation (degrees)", "elevation", -90, 90),
        choiceField("Orbit framing", view.follow ? "Follow center" : "Fixed camera", () => {
          view.follow = !view.follow;
          invalidate();
        })];
    }
    return [valueField("Universe seed", universeSeed, (text) => { universeSeed = seed(text); }, "seed")];
  }

  function rowButton(field, index) {
    const id = "field-" + index;
    rowActions.set(id, () => {
      if (field.choose) return transact(async () => { await field.choose(); populate(true); });
      edit = {...field, id};
      populate();
      const input = element("edit-input");
      input.focus({preventScroll: true});
      input.select();
    });
    const node = button("", id);
    node.classList.add("studio-field");
    node.removeAttribute("data-particle-text");
    node.append(particleText("span", field.label), particleText("span", field.value + (field.choose ? " ›" : "")));
    node.setAttribute("aria-label", `${field.label}, ${field.value}`);
    return node;
  }

  function editableField() {
    const form = document.createElement("form");
    form.className = "studio-editor";
    const label = particleText("label", edit.label);
    label.htmlFor = "studio-edit-input";
    const input = document.createElement("input");
    input.id = label.htmlFor;
    input.value = edit.value;
    input.type = "text";
    input.maxLength = 160;
    input.autocomplete = "off";
    input.spellcheck = false;
    input.setAttribute("aria-describedby", "studio-edit-hint");
    const field = document.createElement("div");
    field.className = "studio-input-field";
    const display = document.createElement("span");
    display.className = "studio-input-display";
    display.setAttribute("aria-hidden", "true");
    const value = particleText("span", input.value);
    display.append(value);
    field.append(input, display);
    const updateValue = () => {
      value.style.translate = `-${input.scrollLeft}px 0`;
      value.textContent = input.value;
    };
    input.addEventListener("input", updateValue);
    input.addEventListener("scroll", updateValue);
    const hint = particleText("p", fieldHint(edit.kind));
    hint.id = "studio-edit-hint";
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      if (busy) return;
      const current = edit;
      void transact(async () => {
        await current.apply(input.value.trim());
        edit = undefined;
        populate();
        settings.querySelector('[data-studio-action="' + current.id + '"]')?.focus({preventScroll: true});
      });
    });
    form.addEventListener("keydown", (event) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      const id = edit.id;
      edit = undefined;
      populate();
      settings.querySelector('[data-studio-action="' + id + '"]')?.focus({preventScroll: true});
    });
    const controls = document.createElement("div");
    controls.className = "studio-button-row";
    const apply = button("Apply", "submit");
    apply.type = "submit";
    controls.append(apply, button("Cancel", "cancel-edit"));
    form.append(label, field, hint, controls);
    return form;
  }

  function populate(keepFocus = false) {
    const focus = keepFocus ? document.activeElement?.dataset.studioAction : undefined;
    for (const name of tabs) {
      atTab(name).setAttribute("aria-selected", String(name === section));
      atTab(name).tabIndex = name === section ? 0 : -1;
    }
    settings.setAttribute("aria-labelledby", atTab(section).id);
    settings.replaceChildren();
    rowActions = new Map();
    if (recipe()) {
      if (edit) settings.append(editableField());
      else {
        const fields = tabFields();
        page = Math.min(page, Math.max(0, Math.ceil(fields.length / rowsPerPage) - 1));
        const start = page * rowsPerPage;
        for (const [index, field] of fields.slice(start, start + rowsPerPage).entries()) {
          settings.append(rowButton(field, start + index));
        }
        if (fields.length > rowsPerPage) {
          const pager = document.createElement("div");
          pager.className = "studio-pager";
          pager.append(button("‹", "page-back", {"aria-label": "Previous settings page"}),
            particleText("output", `${page + 1} / ${Math.ceil(fields.length / rowsPerPage)}`),
            button("›", "page-next", {"aria-label": "Next settings page"}));
          pager.querySelector('[data-studio-action="page-back"]').disabled = page === 0;
          pager.querySelector('[data-studio-action="page-next"]').disabled = start + rowsPerPage >= fields.length;
          settings.append(pager);
        }
        const actions = document.createElement("div");
        actions.className = "studio-button-row studio-library-actions";
        const choices = {
          Library: [["Previous", "previous"], ["Next", "next"], ["New", "new"], ["Duplicate", "duplicate"],
            [removal ? "Undo removal" : "Remove", "remove"], ["Presets", "presets"], ["Import", "import"],
            ["Export", "export"], ["Use field", "use-field"], ["Seed ‹", "seed-back", "Previous seed study"],
            ["Seed ›", "seed-next", "Next seed study"]],
          Variants: [["Generate variants", "variants"], ["Open plan", "open-plan"]],
          Catalog: [["‹ Type", "catalog-back", "Previous formation type"],
            ["Type ›", "catalog-next", "Next formation type"], ["Add formation", "add-catalog-type"],
            ["Load first 40", "load-first-flight"]],
          Universe: [["New universe", "new-universe"]],
        }[section] ?? [];
        for (const [label, action, description] of choices) actions.append(button(label, action, description ? {"aria-label": description} : {}));
        if (choices.length) settings.append(actions);
      }
    }
    if (focus) panel.querySelector('[data-studio-action="' + focus + '"]')?.focus({preventScroll: true});
    updateStatus();
  }

  function updateStatus() {
    const formation = recipe();
    const activeLabel = formation ? `${title(formation.id)} · ${selected + 1} of ${library.formations.length}` : "";
    if (element("selection").textContent !== activeLabel) element("selection").textContent = activeLabel;
    const angleLabel = angles[angle]?.[0] ?? "Custom angle";
    const layerLabel = title(view.channels);
    if (element("angle").textContent !== angleLabel) element("angle").textContent = angleLabel;
    if (element("layer").textContent !== layerLabel) element("layer").textContent = layerLabel;
    element("angle").setAttribute("aria-label", "Preview angle, " + angleLabel);
    element("layer").setAttribute("aria-label", "Preview layer, " + layerLabel);
    element("bounds").setAttribute("aria-pressed", String(view.bounds));
    updatePlayback();
    panel.setAttribute("aria-busy", String(busy));
    for (const node of panel.querySelectorAll("button[data-studio-action]")) {
      const action = node.dataset.studioAction;
      if (action === "close" || action.startsWith("tab-") || action.startsWith("page-")) continue;
      if (busy && action.startsWith("field-")) {
        node.setAttribute("aria-disabled", "true");
        continue;
      }
      node.removeAttribute("aria-disabled");
      node.disabled = !formation || (["baseline", "place"].includes(action) && !shownFrame)
        || (["catalog-back", "catalog-next", "add-catalog-type"].includes(action) && !catalogChoice());
    }
  }

  function changeTab(next, focus = false) {
    section = next;
    page = 0;
    edit = undefined;
    populate();
    if (focus) atTab(section).focus({preventScroll: true});
    if (next === "Catalog" && !catalog) void transact(async () => {
      catalog = await request("catalog", {});
      if (section === "Catalog") {
        populate();
        tell(`${catalog.length} formation types.`);
      }
    });
  }

  function moveCatalog(offset) {
    const matches = catalogMatches();
    if (!matches.length) return;
    catalogIndex = (catalogIndex + matches.length + offset) % matches.length;
    populate(true);
    tell(matches[catalogIndex].description);
  }

  async function addFormation(inherit, revision) {
    if (library.formations.length >= libraryLimit) throw new Error("The library already has the maximum number of formations.");
    const current = recipe();
    const nonce = freshSeed();
    const id = current.family.replaceAll("_", "-") + "-" + nonce;
    const template = presets.formations.find((formation) => formation.family === current.family);
    const next = inherit ? {...current, id} : {...structuredClone(template), id, seed: nonce};
    if (revision !== undefined) next.generator_revision = revision;
    library.formations.push(await request("validate-recipe", {recipe: next}));
    libraryEdited = true;
    select(library.formations.length - 1);
  }

  async function variants() {
    if (library.formations.length + batch.count > libraryLimit) throw new Error("This batch exceeds the library capacity.");
    const field = await request("variants", {...batch, recipe: recipe()});
    const existing = new Set(library.formations.map((item) => item.id));
    const additions = field.formations.filter((item) => !existing.has(item.id));
    if (!additions.length) throw new Error("The library already contains this batch. Change the batch seed to add more variants.");
    const index = library.formations.length;
    library.formations.push(...additions);
    libraryEdited = true;
    select(index);
    tell(`Added ${additions.length} seeded variants.`);
  }

  async function importLibrary(field, metadata = null) {
    const canonical = await request("validate", field);
    install(canonical, readInspection(metadata, canonical));
    tell("Deep field loaded.");
  }

  async function baseline() {
    if (!shownFrame) return;
    const {recipe, view, time, spatialSamples} = shownFrame;
    await exportBaseline(canvas, {recipe, view, time}, library, spatialSamples);
    tell("Baseline downloaded.");
  }

  function allowReplacement(action, label) {
    if (libraryEdited && pendingReplacement !== action) {
      pendingReplacement = action;
      tell(`Export changes, or select ${label} again to replace them.`);
      return false;
    }
    pendingReplacement = undefined;
    return true;
  }

  const commands = {
    close: onClose,
    previous: () => select((selected - 1 + library.formations.length) % library.formations.length),
    next: () => select((selected + 1) % library.formations.length),
    new: () => transact(() => addFormation(false)),
    duplicate: () => transact(() => addFormation(true)),
    "catalog-back": () => moveCatalog(-1),
    "catalog-next": () => moveCatalog(1),
    "load-first-flight": () => {
      if (!allowReplacement("load-first-flight", "Load first 40")) return;
      return transact(async () => {
        const field = await request("catalog", {first_flight: true});
        changeTab("Library");
        install(field);
        libraryEdited = true;
        tell("Loaded the first 40 formation types.");
      });
    },
    "add-catalog-type": () => transact(async () => {
      const entry = catalogChoice();
      if (!entry) return;
      if (library.formations.length >= libraryLimit) throw new Error("The library already has the maximum number of formations.");
      const formation = await request("catalog", {id: entry.id, seed: freshSeed()});
      library.formations.push(formation);
      libraryEdited = true;
      select(library.formations.length - 1);
      changeTab("Shape");
      tell(`Added ${entry.name}.`);
    }),
    remove: () => transact(async () => {
      if (removal) {
        if (library.formations.some((item) => item.id === removal.item.id)) throw new Error("That identifier is in use.");
        library.formations.splice(removal.index, 0, removal.item);
        select(removal.index);
        removal = undefined;
      } else {
        if (library.formations.length === 1) throw new Error("Keep at least one formation in the library.");
        removal = {index: selected, item: library.formations.splice(selected, 1)[0]};
        select(Math.min(selected, library.formations.length - 1));
      }
      libraryEdited = true;
      populate();
    }),
    presets: () => { install(structuredClone(presets)); tell("Formation presets loaded."); },
    import: () => fileInput.click(),
    "open-plan": () => {
      if (allowReplacement("open-plan", "Open plan")) planInput.click();
    },
    export: () => transact(async () => {
      exportLibrary(await request("validate", library));
      libraryEdited = false;
      tell("Deep field downloaded.");
    }),
    "use-field": () => transact(async () => {
      const result = await request("use-field", {library});
      tell("Deep field ready.");
      onUseField?.(result);
    }),
    "new-universe": () => transact(async () => {
      const result = await request("new-universe", {seed: universeSeed});
      tell("Universe " + universeSeed + " is ready.");
      onNewUniverse?.(result);
    }),
    "seed-back": () => scrub(-1),
    "seed-next": () => scrub(1),
    "page-back": () => movePage(-1),
    "page-next": () => movePage(1),
    "cancel-edit": () => {
      const id = edit.id;
      edit = undefined;
      populate();
      settings.querySelector('[data-studio-action="' + id + '"]')?.focus({preventScroll: true});
    },
    angle: () => {
      angle = (angle + 1) % angles.length;
      [, view.azimuth, view.elevation] = angles[angle];
      updateStatus();
      invalidate();
    },
    layer: () => {
      const available = recipe().family === "cloud"
        ? ["Rendered", "Gas", "Dust"]
        : recipe().profile ? layers.slice(0, 3) : layers;
      view.channels = available[(available.indexOf(title(view.channels)) + 1) % available.length].toLowerCase();
      updateStatus();
      invalidate();
    },
    bounds: () => { view.bounds = !view.bounds; updateStatus(); invalidate(); },
    play: () => {
      if (playStart === undefined) {
        if (time >= duration()) time = 0;
        playStart = performance.now() - time * 1000;
      } else {
        playStart = undefined;
        time = shownFrame?.time ?? time;
      }
      updatePlayback();
      invalidate();
    },
    "back-second": () => setTime(time - 1),
    "next-second": () => setTime(time + 1),
    variants: () => transact(variants),
    baseline: () => transact(baseline),
    place: () => transact(async () => {
      const current = shownFrame;
      if (!current) return;
      const result = await request("place", {recipe: current.recipe, time: current.time});
      placed = true;
      updatePreviewActions();
      tell("Formation placed beside your route.");
      onPlace?.(result);
    }),
    "clear-placement": () => transact(async () => {
      await request("clear-placement");
      placed = false;
      updatePreviewActions();
      tell("Placement cleared.");
      onClearPlacement?.();
    }),
  };

  function scrub(offset) {
    void transact(async () => {
      const target = (study + 16 + offset) % 16;
      await replace({...recipe(), seed: seedVariant(baseSeed, target)});
      study = target;
      tell(`Seed study ${study + 1} of 16.`);
    });
  }

  function movePage(offset) {
    page = Math.max(0, page + offset);
    populate(true);
    if (document.activeElement?.dataset.studioAction?.startsWith("page-")) return;
    settings.querySelector(".studio-field")?.focus({preventScroll: true});
  }

  function updatePreviewActions() {
    const actions = element("preview-actions");
    actions.replaceChildren();
    if (onPlace) actions.append(button("Place", "place"));
    if (placed) actions.append(button("Clear", "clear-placement"));
    actions.append(button("Baseline", "baseline"));
    updateStatus();
  }

  panel.addEventListener("click", (event) => {
    const action = event.target.closest("button[data-studio-action]")?.dataset.studioAction;
    if (!action || (busy && action !== "close" && !action.startsWith("tab-"))) return;
    if (action !== pendingReplacement) pendingReplacement = undefined;
    if (action.startsWith("tab-")) changeTab(action.slice(4));
    else if (rowActions.has(action)) rowActions.get(action)();
    else commands[action]?.();
  });
  tabList.addEventListener("keydown", (event) => {
    const index = tabs.indexOf(section);
    const target = {
      ArrowLeft: tabs[(index + tabs.length - 1) % tabs.length],
      ArrowRight: tabs[(index + 1) % tabs.length],
      Home: tabs[0],
      End: tabs.at(-1),
    }[event.key];
    if (!target) return;
    event.preventDefault();
    event.stopPropagation();
    changeTab(target, true);
  });
  fileInput.addEventListener("change", () => {
    const files = [...fileInput.files];
    fileInput.value = "";
    if (!files.length) return;
    void transact(async () => {
      const {library, inspection} = await readStudioFiles(files);
      await importLibrary(library, inspection);
    });
  });
  planInput.addEventListener("change", () => {
    const [file] = planInput.files;
    planInput.value = "";
    if (!file) return;
    void transact(async () => {
      tell("Generating formations from the plan…");
      const field = await request("author", await readFormationPlan(file));
      changeTab("Library");
      install(field);
      libraryEdited = true;
      tell(`Generated ${field.formations.length} formations from the plan.`);
    });
  });
  canvas.addEventListener("pointerdown", (event) => {
    if (!recipe() || event.button !== 0 || drag) return;
    canvas.setPointerCapture(event.pointerId);
    drag = {id: event.pointerId, x: event.clientX, y: event.clientY};
  });
  canvas.addEventListener("pointermove", (event) => {
    if (drag?.id !== event.pointerId) return;
    view.azimuth = (view.azimuth + (event.clientX - drag.x) * .32) % 360;
    view.elevation = clamp(view.elevation + (event.clientY - drag.y) * .32, -90, 90);
    drag.x = event.clientX;
    drag.y = event.clientY;
    angle = -1;
    updateStatus();
    invalidate();
  });
  for (const event of ["pointerup", "pointercancel", "lostpointercapture"]) {
    canvas.addEventListener(event, ({pointerId}) => {
      if (drag?.id === pointerId) {
        drag = undefined;
        if (section === "View" && !edit) populate(true);
      }
    });
  }
  new ResizeObserver(() => { if (active) invalidate(); }).observe(canvas);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      suspendedAt = performance.now();
    } else {
      if (suspendedAt !== undefined && playStart !== undefined) playStart += performance.now() - suspendedAt;
      suspendedAt = undefined;
      queueFrame();
    }
  });

  populate();
  updatePreviewActions();
  return {
    show() {
      active = true;
      element("title").focus({preventScroll: true});
      if (!presets) {
        void transact(async () => {
          presets = await request("presets");
          universeSeed = currentSeed?.() ?? universeSeed;
          if (!library) install(structuredClone(presets));
          else populate();
        });
      } else {
        if (playOnReturn) playStart = performance.now() - time * 1000;
        invalidate();
      }
    },
    hide() {
      active = false;
      playOnReturn = playStart !== undefined;
      playStart = undefined;
      if (drag && canvas.hasPointerCapture(drag.id)) canvas.releasePointerCapture(drag.id);
      drag = undefined;
    },
    captureView() {
      if (!active || !shownFrame) return null;
      return {canvas, settings: {
        recipe: structuredClone(shownFrame.recipe), view: {...shownFrame.view},
        time: shownFrame.time, playing: playStart !== undefined, duration: shownFrame.recipe.motion.duration_seconds,
      }};
    },
    importLibrary,
    currentLibrary: () => library && structuredClone(library),
    setPlaced(value) {
      if (placed === value) return;
      placed = value;
      updatePreviewActions();
    },
    clearPlacementState() {
      if (!placed) return;
      placed = false;
      updatePreviewActions();
    },
  };
}
