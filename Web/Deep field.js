import {freshSeed, previewPixelSize} from "./Formation studio.js";
import {exportLibrary, readStudioFiles} from "./Studio files.js";

const view = {azimuth: 0, elevation: 67.0361, exposure: 1, distance: 3.8, channels: "rendered", bounds: false, follow: false};

function markup() {
  return `
    <div class="deep-field-workspace">
      <div class="deep-field-details">
        <p id="field-summary" role="status" data-particle-text>Built-in universe</p>
        <p id="field-selection" data-particle-text>Import a Deep field or generate a spiral.</p>
        <div class="studio-button-row studio-library-actions" aria-label="Deep field controls" role="group">
          <button type="button" class="quiet" data-field-action="import" data-particle-text>Import</button>
          <button type="button" class="quiet" data-field-action="generate" data-particle-text>Generate</button>
          <button type="button" class="quiet" data-field-action="previous" data-particle-text>Previous</button>
          <button type="button" class="quiet" data-field-action="next" data-particle-text>Next</button>
          <button type="button" class="quiet" data-field-action="export" data-particle-text>Export</button>
          <button type="button" class="quiet" data-field-action="use" data-particle-text>Use field</button>
          <button type="button" class="quiet" data-field-action="place" data-particle-text>Place</button>
          <button type="button" class="quiet" data-field-action="remove" data-particle-text>Remove</button>
          <button type="button" class="quiet" data-field-action="restore" data-particle-text>Restore built-in universe</button>
        </div>
        <p id="field-notice" role="status" data-particle-text></p>
        <input id="field-file" type="file" accept=".deepfield" hidden>
      </div>
      <div id="field-preview" class="studio-preview-frame" hidden>
        <canvas id="field-preview-image" aria-label="Selected formation preview" role="img"></canvas>
        <p id="field-preview-status" role="status" data-particle-text>Preparing formation…</p>
      </div>
    </div>
  `;
}

export function createDeepField({panel, request, onUseField, onPlace, onRemove}) {
  panel.innerHTML = markup();
  const byId = (id) => panel.querySelector("#field-" + id);
  const shell = panel.closest("#pixshell");
  const canvas = byId("preview-image");
  const context = canvas.getContext("2d", {alpha: true});
  const actions = [...panel.querySelectorAll("[data-field-action]")];
  const fileInput = byId("file");
  let presets;
  let library;
  let index = 0;
  let loaded;
  let placed = false;
  let active = false;
  let busy = false;
  let version = 0;
  let started;
  let elapsed = 0;
  let pending = false;
  let wanted = false;
  let shown;

  const recipe = () => library?.formations[index];
  const notice = (value) => { byId("notice").textContent = value; };
  const startClock = () => { if (!document.hidden) started = performance.now(); };
  function stopClock() {
    if (started === undefined) return;
    elapsed += performance.now() - started;
    started = undefined;
  }

  function update() {
    const formation = recipe();
    byId("preview").hidden = !formation;
    byId("summary").textContent = loaded
      ? `${loaded.name} · ${loaded.count.toLocaleString("en-US")} ${loaded.count === 1 ? "formation" : "formations"}`
      : "Built-in universe";
    byId("selection").textContent = formation
      ? `${library.name} · ${formation.id[0].toUpperCase()}${formation.id.slice(1).replace(/-+/g, " ")} · ${index + 1} of ${library.formations.length}`
      : "Import a Deep field or generate a spiral.";
    const available = {
      import: true, generate: true, export: formation, use: formation,
      place: shown, remove: placed, restore: loaded,
      previous: index > 0, next: index + 1 < (library?.formations.length ?? 0),
    };
    for (const action of actions) {
      const disabled = busy || !available[action.dataset.fieldAction];
      if (action.disabled !== disabled) action.disabled = disabled;
    }
  }

  async function run(label, action) {
    if (busy) return;
    busy = true;
    notice(label);
    update();
    try {
      await action();
    } catch (error) {
      notice(error.message);
    } finally {
      busy = false;
      update();
    }
  }

  function schedule() {
    if (!active || document.hidden || !recipe() || pending || !wanted || !canvas.getClientRects().length) return;
    pending = true;
    requestAnimationFrame(draw);
  }

  async function draw() {
    const requested = version;
    try {
      if (!active || !recipe()) return;
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      if (!context) throw new Error("The browser could not create the formation preview canvas.");
      const formation = recipe();
      const duration = formation.motion.duration_seconds;
      const time = Math.min(duration, (elapsed + performance.now() - started) / 1000);
      wanted = time < duration;
      const preview = await request("preview", {recipe: formation, view, time, ...previewPixelSize(rect)});
      if (!active || version !== requested) return;
      if (canvas.width !== preview.width) canvas.width = preview.width;
      if (canvas.height !== preview.height) canvas.height = preview.height;
      context.putImageData(new ImageData(new Uint8ClampedArray(preview.buffer), preview.width, preview.height), 0, 0);
      const first = !shown;
      shown = {recipe: formation, time, duration};
      if (first) {
        byId("preview-status").hidden = true;
        update();
      }
    } catch (error) {
      if (!active || version !== requested) return;
      wanted = false;
      byId("preview-status").textContent = error.message;
      byId("preview-status").hidden = false;
    } finally {
      pending = false;
      schedule();
    }
  }

  function select(next) {
    index = next;
    version += 1;
    elapsed = 0;
    startClock();
    shown = undefined;
    context?.clearRect(0, 0, canvas.width, canvas.height);
    byId("preview-status").textContent = "Preparing formation…";
    byId("preview-status").hidden = false;
    update();
    wanted = true;
    schedule();
  }

  function setLoaded(result) {
    loaded = result.name === null ? undefined : result;
    placed = false;
    update();
  }

  function setLibrary(field) {
    library = field;
    select(0);
  }

  async function apply(field, openTravel = false) {
    const result = await request("use-field", {library: field});
    setLoaded(result);
    onUseField?.(result, openTravel);
  }

  const controls = {
    import: () => fileInput.click(),
    generate: () => run("Generating a spiral volume…", async () => {
      if (library?.formations.length === 32_768) throw new Error("The library already has the maximum number of formations.");
      presets ??= await request("presets");
      const spiral = presets.formations.find((formation) => formation.family === "spiral");
      const seed = freshSeed();
      const newFormation = await request("validate-recipe", {recipe: {...spiral, id: "spiral-" + seed, seed}});
      library ??= {...presets, name: "My deep field", formations: []};
      library.formations.push(newFormation);
      select(library.formations.length - 1);
      notice("Spiral added to the library.");
    }),
    previous: () => select(index - 1),
    next: () => select(index + 1),
    export: () => run("Preparing Deep field export…", async () => {
      exportLibrary(await request("validate", library));
      notice("Deep field downloaded.");
    }),
    use: () => run("Loading the Deep field…", async () => {
      await apply(library, true);
      notice("Deep field ready.");
    }),
    place: () => run("Placing formation…", async () => {
      const frame = shown;
      if (!frame) return;
      const result = await request("place", {recipe: frame.recipe, time: frame.time});
      placed = true;
      notice("Formation placed beside your route.");
      onPlace?.(result);
    }),
    remove: () => run("Removing the placed formation…", async () => {
      await request("clear-placement");
      placed = false;
      notice("Placement cleared.");
      onRemove?.();
    }),
    restore: () => run("Restoring the built-in universe…", async () => {
      const result = await request("built-in-field");
      setLoaded(result);
      onUseField?.(result, false);
      notice("Returned to the built-in universe.");
    }),
  };

  panel.addEventListener("click", (event) => {
    controls[event.target.closest("[data-field-action]")?.dataset.fieldAction]?.();
  });
  fileInput.addEventListener("change", () => {
    const files = [...fileInput.files];
    fileInput.value = "";
    if (!files.length) return;
    void run("Loading and validating the Deep field…", async () => {
      const input = await readStudioFiles(files);
      const canonical = await request("validate", input.library);
      await apply(canonical);
      setLibrary(canonical);
      notice("Deep field loaded.");
    });
  });
  new ResizeObserver(() => {
    wanted = true;
    schedule();
  }).observe(canvas);
  document.addEventListener("visibilitychange", () => {
    if (!active) return;
    if (document.hidden) {
      stopClock();
      version += 1;
    } else {
      startClock();
      wanted = true;
      schedule();
    }
  });
  update();

  return {
    show() {
      if (active) return;
      active = true;
      shell.dataset.fieldActive = "true";
      startClock();
      wanted = true;
      schedule();
    },
    hide() {
      if (!active) return;
      active = false;
      delete shell.dataset.fieldActive;
      stopClock();
      version += 1;
    },
    setLoaded,
    setLibrary,
    setPlaced(value) { placed = value; update(); },
    captureView() {
      if (!active || !shown) return null;
      return {canvas, settings: {
        recipe: structuredClone(shown.recipe), view: {...view}, time: shown.time,
        playing: shown.time < shown.duration, duration: shown.duration, parked: false,
      }};
    },
  };
}
