import assert from "node:assert/strict";
import {readFile, stat} from "node:fs/promises";
import {createServer} from "node:http";
import {extname, resolve, sep} from "node:path";
import {pathToFileURL} from "node:url";

const [releasePath, ...requestedBrowsers] = process.argv.slice(2);
if (!releasePath) {
  throw new Error('Usage: node "Tools/Check web browsers.mjs" <release directory> [edge chromium firefox webkit]');
}
const release = resolve(releasePath);
const modulePath = process.env.PIXSHELL_PLAYWRIGHT_MODULE;
const {chromium, firefox, webkit} = await import(modulePath ? pathToFileURL(resolve(modulePath)).href : "playwright");
const engines = {edge: chromium, chromium, firefox, webkit};
const requested = requestedBrowsers.length ? requestedBrowsers : Object.keys(engines);
for (const name of requested) if (!Object.hasOwn(engines, name)) throw new Error(`Unknown browser ${name}.`);

const types = new Map([
  [".html", "text/html; charset=utf-8"], [".css", "text/css; charset=utf-8"],
  [".js", "application/javascript"], [".wasm", "application/wasm"], [".json", "application/json"], [".gz", "application/gzip"],
]);
const entries = new Map([["/", "index.html"], ["/community", "community.html"], ["/pixshell-privacy", "pixshell-privacy.html"]]);
await stat(resolve(release, "index.html"));
const releaseHeaders = await readFile(resolve(release, "_headers"), "utf8");
const headerRules = releaseHeaders.trim().split(/\r?\n\s*\r?\n/).map((block) => block.split(/\r?\n/));

function headersFor(path) {
  const headers = new Headers();
  for (const [pattern, ...lines] of headerRules) {
    if (pattern.endsWith("*") ? !path.startsWith(pattern.slice(0, -1)) : pattern !== path) continue;
    for (const line of lines.map((value) => value.trim())) {
      if (line.startsWith("! ")) headers.delete(line.slice(2));
      else {
        const separator = line.indexOf(":");
        headers.append(line.slice(0, separator), line.slice(separator + 1).trim());
      }
    }
  }
  return headers;
}

const releaseIndex = await readFile(resolve(release, "index.html"), "utf8");
const appAsset = releaseIndex.match(/"\.(\/assets\/[a-f0-9]{64}\/App\.js)"/)?.[1];
assert.ok(appAsset, "App.js must use the fingerprinted build directory");
const fieldAsset = appAsset.replace(/App\.js$/, "default-deep-field.gz");
await stat(resolve(release, fieldAsset.slice(1)));
const expectedCache = new Map([
  ["/", "no-cache"], ["/community", "no-cache"], ["/pixshell-privacy", "no-cache"],
  ["/release.json", "no-store"], [appAsset, "public, max-age=31536000, immutable"],
  [fieldAsset, "public, max-age=31536000, immutable"],
  ["/assets/other/App.js", "no-cache"],
]);
for (const [path, policy] of expectedCache) {
  const headers = headersFor(path);
  assert.equal(headers.get("cache-control"), policy, path);
  assert.ok(headers.has("content-security-policy"), "Missing release CSP for " + path);
}

async function serve({wasmAvailable = true} = {}) {
  const server = createServer(async (request, response) => {
    try {
      const requestPath = decodeURIComponent(new URL(request.url, "http://127.0.0.1").pathname);
      const file = resolve(release, entries.get(requestPath) ?? requestPath.slice(1));
      const extension = extname(file);
      if (!file.startsWith(`${release}${sep}`) || !types.has(extension) || (!wasmAvailable && extension === ".wasm")) {
        response.writeHead(404).end();
        return;
      }
      const body = await readFile(file);
      const headers = headersFor(requestPath);
      headers.set("Content-Type", types.get(extension));
      response.writeHead(200, Object.fromEntries(headers)).end(body);
    } catch (error) {
      response.writeHead(error.code === "ENOENT" ? 404 : 500).end();
    }
  });
  await new Promise((ready, fail) => server.once("error", fail).listen(0, "127.0.0.1", ready));
  return {server, origin: `http://127.0.0.1:${server.address().port}`};
}

async function ready(page) {
  await page.locator("#startup").waitFor({state: "hidden", timeout: 20_000});
  await page.waitForFunction(() => /\d+\s*×\s*\d+/.test(document.getElementById("render-size").textContent));
}

async function openAbout(page) {
  await page.locator("#open-about").click();
  await page.getByRole("heading", {name: "About PixShell", exact: true}).waitFor();
}

async function openDisplay(page) {
  await page.locator("#open-display").click();
  await page.getByRole("heading", {name: "Display", exact: true}).waitFor();
}

async function extendedTravelSettings(browser, origin) {
  const context = await browser.newContext({viewport: {width: 900, height: 640}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    const openNavigation = async () => {
      await page.goto(origin);
      await ready(page);
      await page.locator("#open-flight").click();
      await page.locator("#travel-speed-readout").waitFor();
      await page.getByRole("button", {name: "Navigation", exact: true}).click();
      await page.getByRole("heading", {name: "Navigation", exact: true}).waitFor();
    };
    const optimization = page.getByRole("slider", {name: "Travel optimization", exact: true});
    const slower = page.getByRole("button", {name: "Slower", exact: true});
    const faster = page.getByRole("button", {name: "Faster", exact: true});
    const speedStep = async (control) => {
      const previous = await page.locator("#gear").textContent();
      await control.press("Enter");
      await page.waitForFunction(label => document.getElementById("gear").textContent !== label, previous);
    };
    await openNavigation();
    assert.equal(await optimization.inputValue(), "0");
    for (let step = 0; step < 5; step += 1) await speedStep(faster);
    assert.match(await page.locator("#gear").textContent(), /^\d.*× cruise$/);
    assert.ok(await faster.isEnabled());
    for (let step = 0; step < 12; step += 1) await speedStep(slower);
    assert.match(await page.locator("#gear").textContent(), /^\d.*× cruise$/);
    assert.ok(await slower.isEnabled());
    const speed = await page.locator("#gear").textContent();
    await page.getByRole("button", {name: "Back to Travel", exact: true}).click();
    const readout = page.locator("#travel-speed-readout");
    await readout.waitFor();
    assert.equal(await readout.textContent(), speed);
    await page.getByRole("button", {name: "Navigation", exact: true}).click();
    await page.evaluate(() => localStorage.setItem("pixshell.high-speed-optimization", "on"));
    await openNavigation();
    assert.equal(await optimization.inputValue(), "50");
    assert.equal(await optimization.getAttribute("aria-valuetext"), "50%");
    await optimization.press("ArrowRight");
    assert.equal(await optimization.inputValue(), "51");
    assert.equal(await page.locator("#travel-optimization-value").textContent(), "51%");
    await openNavigation();
    assert.equal(await optimization.inputValue(), "51");
    await optimization.press("End");
    assert.equal(await optimization.inputValue(), "100");
    await optimization.press("Home");
    assert.equal(await optimization.inputValue(), "0");
  } finally {
    await context.close();
  }
}

async function checkPrimaryNavigation(page) {
  const links = await page.locator("#orbit-pages .section-button").evaluateAll((buttons) =>
    buttons.map((button) => {
      const {left, top, right, bottom} = button.getBoundingClientRect();
      const text = button.querySelector("[data-particle-text]");
      const label = text.getBoundingClientRect();
      return {text: text.textContent, left, top, right, bottom, label: {left: label.left, right: label.right}, width: innerWidth};
    }),
  );
  assert.deepEqual(links.map(({text}) => text), ["Guide", "Travel", "Universe", "Capture", "Controls", "Display", "About"]);
  for (const [index, item] of links.entries()) {
    assert.ok(item.left >= -1 && item.right <= item.width + 1, JSON.stringify(item));
    assert.ok(item.label.left >= item.left - 1 && item.label.right <= item.right + 1, `Clipped ${item.text} label`);
    for (const other of links.slice(index + 1)) {
      assert.ok(item.right <= other.left + 1 || other.right <= item.left + 1 ||
        item.bottom <= other.top + 1 || other.bottom <= item.top + 1, `${item.text} overlaps ${other.text}`);
    }
  }
}

async function checkSize(page, width, height, id = "render-size", tolerance = 0) {
  try {
    await page.waitForFunction(([id, expectedWidth, expectedHeight, tolerance]) => {
      const text = document.getElementById(id)?.textContent;
      const size = text?.match(/(\d+)\s*×\s*(\d+)/);
      return size && Math.abs(Number(size[1]) - expectedWidth) <= tolerance &&
        Math.abs(Number(size[2]) - expectedHeight) <= tolerance;
    }, [id, width, height, tolerance], {timeout: 8000});
  } catch {
    const measurements = await page.evaluate(() => ({
      viewport: [innerWidth, innerHeight],
      dpr: devicePixelRatio,
      display: document.getElementById("display-size")?.textContent,
      frame: document.getElementById("render-size")?.textContent,
    }));
    assert.fail(`Expected ${id} ${width} × ${height} (tolerance ${tolerance}). Observed ${JSON.stringify(measurements)}.`);
  }
}

async function checkPanelBounds(page, selector = "#library-panel") {
  const dimensions = await page.locator(selector).evaluate(panel => {
    const {left, top, right, bottom} = panel.getBoundingClientRect();
    return {left, top, right, bottom, width: innerWidth, height: innerHeight};
  });
  assert.ok(dimensions.left >= -1 && dimensions.top >= -1, `Panel extends above or left of viewport: ${JSON.stringify(dimensions)}`);
  assert.ok(dimensions.right <= dimensions.width + 1 && dimensions.bottom <= dimensions.height + 1, `Panel extends beyond viewport: ${JSON.stringify(dimensions)}`);
}

async function checkUnscrolledPanelRow(group) {
  const layout = await group.evaluate((group) => {
    const panel = group.closest(".library-panel");
    const bounds = panel.getBoundingClientRect();
    const buttons = [...group.querySelectorAll("button")].map((button) => {
      const {top, bottom, left, right} = button.getBoundingClientRect();
      return {text: button.textContent, top, bottom, left, right};
    });
    const firstRow = buttons.filter((button) => Math.abs(button.top - buttons[0].top) < 1);
    return {panel: {top: bounds.top, bottom: bounds.bottom, left: bounds.left, right: bounds.right}, scroll: panel.scrollTop, firstRow};
  });
  assert.equal(layout.scroll, 0, "Opening the panel should show its first row without scrolling");
  assert.ok(layout.firstRow.length > 0, "The panel must have a first action row");
  for (const button of layout.firstRow) {
    assert.ok(button.top >= layout.panel.top && button.bottom <= layout.panel.bottom &&
      button.left >= layout.panel.left && button.right <= layout.panel.right, `Clipped first-row action: ${JSON.stringify({button, panel: layout.panel})}`);
  }
}

async function desktopFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 961, height: 541}, deviceScaleFactor: 1.25, reducedMotion: "no-preference"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    assert.match(await page.locator("#flight-notice").textContent(), /PixShell resolved photographic deep field · 32,768 formations/);
    await checkSize(page, 1201, 676, "display-size", 1);
    await checkSize(page, 1201, 676, "render-size", 1);
    for (const viewport of [{width: 520, height: 340}, {width: 1250, height: 470}, {width: 789, height: 499}]) {
      await page.setViewportSize(viewport);
    }
    await checkSize(page, 986, 624, "display-size", 1);
    const display = (await page.locator("#display-size").textContent()).split(" × ").map(Number);
    await checkSize(page, ...display);
    if (browser.browserType().name() === "chromium") {
      const session = await context.newCDPSession(page);
      await session.send("Emulation.setDeviceMetricsOverride", {
        width: 789,
        height: 499,
        deviceScaleFactor: 1.75,
        mobile: false,
      });
      await checkSize(page, 1381, 873, "display-size", 1);
      const changedDisplay = (await page.locator("#display-size").textContent()).split(" × ").map(Number);
      await checkSize(page, ...changedDisplay);
      await session.detach();
    }
    await openAbout(page);
    await page.getByRole("button", {name: "Community", exact: true}).click();
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    assert.equal(await page.getByRole("link", {name: "Source code"}).getAttribute("href"), "https://github.com/o0space0o/PixShell");
    await page.getByRole("button", {name: "Back to About", exact: true}).click();
    await page.getByRole("button", {name: "Microsoft Store", exact: true}).click();
    assert.equal(await page.getByRole("link", {name: "Open Microsoft Store"}).getAttribute("href"), "https://apps.microsoft.com/detail/9MZ6WTZ6CT1P");
    await checkPanelBounds(page);
    await page.locator("#toggle-controls").click();
    await page.locator("#flight-navigation").waitFor({state: "hidden"});
    await page.locator("#toggle-controls").click();
    await page.getByRole("link", {name: "Open Microsoft Store"}).waitFor();
    const waitForMotion = () => page.waitForFunction(() => !document.querySelector("[data-particle-motion]"));
    await waitForMotion();
    await Promise.all([
      page.locator('#library-panel[data-particle-motion="out"]').waitFor({state: "attached"}),
      page.locator("#open-display").press("Enter"),
    ]);
    await page.getByRole("heading", {name: "Display", exact: true}).waitFor();
    await waitForMotion();
    assert.equal(await page.locator("#open-display").getAttribute("aria-expanded"), "true");
    const activate = async (control, title) => {
      await control.press("Enter");
      await page.getByRole("heading", {name: title, exact: true}).waitFor();
      await waitForMotion();
      assert.equal(await page.locator("#library-title").evaluate(title => title === document.activeElement), true);
    };
    const options = page.getByRole("navigation", {name: "Control options"});
    const backToControls = page.getByRole("button", {name: "Back to Controls", exact: true});
    await activate(page.locator("#open-controls"), "Controls");
    await activate(options.getByRole("button", {name: "Keyboard", exact: true}), "Keyboard shortcuts");
    await activate(backToControls, "Controls");
    await activate(options.getByRole("button", {name: "Mouse", exact: true}), "Mouse and touch");
    await activate(backToControls, "Controls");
    await activate(page.locator("#open-about"), "About PixShell");
    await activate(page.getByRole("group", {name: "Policies"}).getByRole("button", {name: "Privacy", exact: true}), "PixShell privacy notice");
    assert.equal(await page.locator("#privacy-page a[href^='mailto:']").isVisible(), true);
    assert.equal(await page.getByRole("link", {name: "Cloudflare’s privacy policy"}).isVisible(), true);
    await activate(page.getByRole("button", {name: "Back to About", exact: true}), "About PixShell");
  } finally {
    await context.close();
  }
}

async function qualityModes(browser, origin) {
  const context = await browser.newContext({viewport: {width: 3840, height: 2160}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/?canvas=standard`);
    await ready(page);
    await checkSize(page, 3840, 2160, "display-size");
    await checkSize(page, 3840, 2160);
    assert.equal(await page.locator("#render-presentation").textContent(), "Standard canvas");
    await openDisplay(page);
    assert.equal(await page.locator("#display-size").getAttribute("aria-label"), "Physical viewport");
    await page.getByRole("button", {name: "Full HD budget", exact: true}).click();
    await checkSize(page, 1920, 1080);
    await page.getByRole("button", {name: "Maximum pixels", exact: true}).click();
    await checkSize(page, 3840, 2160);
    await page.setViewportSize({width: 5120, height: 1440});
    await checkSize(page, 5120, 1440, "display-size");
    await checkSize(page, 5120, 1440);
    await checkPrimaryNavigation(page);
    assert.equal(await page.locator("#library-back").isVisible(), false);
  } finally {
    await context.close();
  }
}

async function secondaryNavigation(browser, origin) {
  const context = await browser.newContext({viewport: {width: 1152, height: 768}});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/`);
    await ready(page);
    const idle = () => page.waitForFunction(() => !document.querySelector("[data-particle-motion]"));

    async function checkArrangement(id, orbit, labels) {
      await idle();
      const actual = await page.locator(id).evaluate((navigation) => {
        const bounds = navigation.getBoundingClientRect();
        const area = {left: bounds.left, right: bounds.right, top: bounds.top, bottom: bounds.bottom};
        const options = [...navigation.querySelectorAll(".orbit-option")]
          .filter((button) => button.getClientRects().length)
          .map((button) => {
            const {left, top, right, bottom} = button.getBoundingClientRect();
            const label = button.querySelector("[data-particle-text]");
            const text = label.getBoundingClientRect();
            return {left, top, right, bottom, label: label.textContent, text: {
              left: text.left, right: text.right, top: text.top, bottom: text.bottom,
            }, position: getComputedStyle(button).position};
          });
        return {area, options, arcsVisible: getComputedStyle(navigation.querySelector(".orbit")).display !== "none"};
      });
      assert.deepEqual(actual.options.map(({label}) => label), labels);
      assert.equal(actual.arcsVisible, orbit);
      for (const [index, option] of actual.options.entries()) {
        assert.equal(option.position, orbit ? "absolute" : "relative");
        assert.ok(option.left >= actual.area.left - 1 && option.right <= actual.area.right + 1 &&
          option.top >= actual.area.top - 1 && option.bottom <= actual.area.bottom + 1, `Out of bounds: ${option.label}`);
        assert.ok(option.text.left >= option.left - 1 && option.text.right <= option.right + 1 &&
          option.text.top >= option.top - 1 && option.text.bottom <= option.bottom + 1, `Clipped: ${option.label}`);
        for (const other of actual.options.slice(index + 1)) {
          assert.ok(option.right <= other.left + 1 || other.right <= option.left + 1 ||
            option.bottom <= other.top + 1 || other.bottom <= option.top + 1, `${option.label} overlaps ${other.label}`);
        }
      }
    }

    const controls = '[data-orbit="controls"]';
    const about = '[data-orbit="about"]';
    const controlsOptions = ["Keyboard", "Mouse"];
    const aboutOptions = ["Documentation", "Community", "GitHub", "Microsoft Store", "Privacy", "Terms", "License"];
    await page.locator("#open-controls").press("Enter");
    await page.getByRole("heading", {name: "Controls", exact: true}).waitFor();
    await checkArrangement(controls, true, controlsOptions);
    await page.locator("#open-keyboard").press("Enter");
    await page.getByRole("heading", {name: "Keyboard shortcuts", exact: true}).waitFor();
    await page.getByRole("button", {name: "Back to Controls", exact: true}).press("Enter");
    await page.getByRole("heading", {name: "Controls", exact: true}).waitFor();
    await idle();
    await openAbout(page);
    await checkArrangement(about, true, aboutOptions);

    await Promise.all([
      page.locator('#library-panel[data-particle-motion="out"]').waitFor({state: "attached"}),
      page.locator("#open-controls").press("Enter"),
    ]);
    await page.setViewportSize({width: 412, height: 800});
    await page.waitForFunction(() => !document.documentElement.dataset.interfaceLayout.includes("secondary-orbit"));
    await page.getByRole("heading", {name: "Controls", exact: true}).waitFor();
    await checkArrangement(controls, false, controlsOptions);
    assert.equal(await page.locator("#library-title").evaluate((title) => title === document.activeElement), true);
    await openAbout(page);
    await checkArrangement(about, false, aboutOptions);
    await page.getByRole("group", {name: "Policies"}).getByRole("button", {name: "Terms", exact: true}).click();
    await page.getByRole("heading", {name: "Terms", exact: true}).waitFor();
    await page.getByRole("button", {name: "Back to About", exact: true}).click();
    await page.getByRole("heading", {name: "About PixShell", exact: true}).waitFor();
    await idle();

    await page.setViewportSize({width: 1152, height: 768});
    await page.waitForFunction(() => document.documentElement.dataset.interfaceLayout.includes("secondary-orbit"));
    await openDisplay(page);
    await page.getByRole("button", {name: "150%", exact: true}).click();
    await openAbout(page);
    await checkArrangement(about, false, aboutOptions);

    await page.emulateMedia({reducedMotion: "reduce"});
    await page.goto(`${origin}/?embedded=1`);
    await ready(page);
    await page.setViewportSize({width: 1200, height: 1050});
    await page.waitForFunction(() => document.documentElement.dataset.interfaceLayout.includes("secondary-orbit"));
    await openAbout(page);
    await checkArrangement(about, true, ["Documentation", "Community and GitHub", "Microsoft Store", "Privacy", "Terms", "License"]);
    assert.equal(await page.locator("[data-particle-motion]").count(), 0);
  } finally {
    await context.close();
  }
}

async function savedRenderBudget(browser, origin) {
  for (const storageAvailable of [true, false]) {
    const context = await browser.newContext({viewport: {width: 1280, height: 720}, reducedMotion: "reduce"});
    try {
      if (!storageAvailable) {
        await context.addInitScript(() => {
          const setItem = Storage.prototype.setItem;
          Object.defineProperty(Storage.prototype, "setItem", {
            value(key, value) {
              if (key === "pixshell.render-budget") throw new DOMException("Storage is unavailable.", "QuotaExceededError");
              return setItem.call(this, key, value);
            },
          });
        });
      }
      const page = await context.newPage();
      await page.goto(origin);
      await ready(page);
      await checkSize(page, 1280, 720);
      await page.locator("#open-controls").click();
      await page.getByRole("heading", {name: "Controls", exact: true}).waitFor();
      assert.equal(await page.locator("#display-page").isVisible(), false);
      await openAbout(page);
      assert.equal(await page.locator("#display-page").isVisible(), false);
      await openDisplay(page);
      await page.getByRole("button", {name: "Balanced", exact: true}).click();
      await checkSize(page, 960, 540);
      assert.match(await page.locator("#quality-storage-status").textContent(), storageAvailable ? /saved/ : /this session/);
      await page.reload();
      await ready(page);
      if (storageAvailable) {
        await checkSize(page, 960, 540);
        await openDisplay(page);
        assert.equal(await page.locator('[data-quality="balanced"]').getAttribute("aria-pressed"), "true");
        await page.evaluate(() => localStorage.setItem("pixshell.render-budget", "constructor"));
        await page.reload();
        await ready(page);
      }
      await checkSize(page, 1280, 720);
    } finally {
      await context.close();
    }
  }
}

async function explicitlySelectStandardCanvas(browser, origin) {
  const context = await browser.newContext({viewport: {width: 800, height: 600}, reducedMotion: "reduce"});
  try {
    await context.addInitScript(() => {
      Object.defineProperty(HTMLCanvasElement.prototype, "transferControlToOffscreen", {
        configurable: true,
        value: undefined,
      });
    });
    const page = await context.newPage();
    await page.goto(`${origin}/?canvas=worker`);
    const standardCanvas = page.locator("#standard-canvas");
    await standardCanvas.waitFor();
    await standardCanvas.click();
    await ready(page);
    await checkSize(page, 800, 600);
    assert.equal(await page.locator("#render-presentation").textContent(), "Standard canvas");
  } finally {
    await context.close();
  }
}

async function shortViewportFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 384, height: 360}, hasTouch: true, deviceScaleFactor: 2, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/community?embedded=1`);
    await ready(page);
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    await checkPanelBounds(page);
    await page.setViewportSize({width: 640, height: 418});
    await checkPanelBounds(page);
    await openAbout(page);
    await page.getByRole("button", {name: "Microsoft Store", exact: true}).click();
    assert.equal(await page.locator("#store-link").isVisible(), false);
    assert.match(await page.locator("#store-availability").textContent(), /Return to PixShell, then About → Microsoft Store/);
    await checkPanelBounds(page);

    await page.setViewportSize({width: 480, height: 360});
    await page.locator("#open-tour").click();
    await page.locator("#tour").waitFor();
    await checkPanelBounds(page, "#tour");
    const pad = page.locator("#flight-pad");
    assert.equal(await pad.isVisible(), false);
    const gap = await page.locator("#tour").evaluate(guide =>
      guide.getBoundingClientRect().top - document.getElementById("flight-navigation").getBoundingClientRect().bottom
    );
    assert.ok(gap >= 0, `Guide covers the primary navigation by ${-gap}px in the embedded viewport`);
    await checkPrimaryNavigation(page);

    await page.setViewportSize({width: 384, height: 360});
    await openDisplay(page);
    await page.locator('[data-ui-scale="150"]').click();
    await openDisplay(page);
    await checkPanelBounds(page);
    await checkPrimaryNavigation(page);
    await page.getByText("The travel interface needs a viewport of at least 384 × 360 CSS pixels.", {exact: true}).waitFor();
    assert.equal(await pad.isVisible(), false);
    await checkUnscrolledPanelRow(page.getByRole("group", {name: "Interface scale", exact: true}));
    await openAbout(page);
    const about = page.getByRole("navigation", {name: "About pages"});
    await about.getByRole("group", {name: "Project"}).getByRole("button", {name: "Community and GitHub"}).click();
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    await page.getByRole("button", {name: "Back to About", exact: true}).click();
    await about.getByRole("group", {name: "Policies"}).getByRole("button", {name: "Privacy"}).click();
    await page.getByRole("heading", {name: "PixShell privacy notice", exact: true}).waitFor();
    assert.equal(await page.locator("#privacy-page a[href^='mailto:']").isVisible(), false);
    assert.equal(await page.getByRole("link", {name: "Cloudflare’s privacy policy"}).isVisible(), false);
    assert.deepEqual(await page.locator("#privacy-page .privacy-address").allTextContents(), [
      "o0webspace0o@gmail.com", "https://www.cloudflare.com/privacypolicy/",
    ]);
    await page.getByRole("button", {name: "Back to About", exact: true}).click();
    await about.getByRole("group", {name: "Project"}).getByRole("button", {name: "Documentation"}).click();
    await page.getByRole("heading", {name: "Documentation", exact: true}).waitFor();
    await page.getByRole("button", {name: "Back to About", exact: true}).click();
    await page.locator("#open-controls").press("Enter");
    const controlOptions = page.getByRole("navigation", {name: "Control options"});
    await checkUnscrolledPanelRow(controlOptions);
    assert.equal(await pad.isVisible(), false);
    await controlOptions.getByRole("button", {name: "Mouse"}).press("Enter");
    await page.getByRole("heading", {name: "Mouse and touch", exact: true}).waitFor();
    await checkPanelBounds(page);
    await page.getByRole("button", {name: "Back to Controls", exact: true}).press("Enter");
    await controlOptions.getByRole("button", {name: "Keyboard"}).press("Enter");
    await page.getByRole("heading", {name: "Keyboard shortcuts", exact: true}).waitFor();
    const forward = page.getByRole("button", {name: /Change shortcut for Move forward/});
    await forward.click();
    assert.equal(await forward.getAttribute("aria-pressed"), "true");
    await page.setViewportSize({width: 383, height: 360});
    await page.locator("#viewport-document #community-page").waitFor();
    assert.equal(await page.locator("#flight-navigation").isVisible(), false);
    await page.setViewportSize({width: 384, height: 360});
    await page.getByRole("heading", {name: "Keyboard shortcuts", exact: true}).waitFor();
    assert.equal(await forward.getAttribute("aria-pressed"), "false");
    await forward.click();
    await page.keyboard.press("T");
    await page.waitForFunction(() => document.getElementById("shortcut-notice").textContent.includes("assigned to T"));
    await page.locator("#reset-shortcuts").click();
    await page.waitForFunction(() => document.getElementById("shortcut-notice").textContent.includes("Default shortcuts restored"));
    await page.getByRole("button", {name: "Back to Controls", exact: true}).click();
    await controlOptions.waitFor();
    await page.setViewportSize({width: 568, height: 360});
    await checkPrimaryNavigation(page);
    await page.locator("#open-flight").click();
    await checkPanelBounds(page, "#flight-panel");
    await pad.waitFor({state: "visible"});
    const gutters = await pad.evaluate(pad => {
      const {left, right} = pad.getBoundingClientRect();
      return [left, innerWidth - right];
    });
    assert.ok(gutters[1] >= gutters[0] - 1, `Touch controls overrun the trailing gutter: ${gutters}`);
    await page.locator("#close-flight").click();
    await pad.waitFor({state: "visible"});
  } finally {
    await context.close();
  }
}

async function minimumViewportFlow(browser, origin, unavailableOrigin) {
  const context = await browser.newContext({viewport: {width: 640, height: 480}, reducedMotion: "no-preference"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    await openDisplay(page);
    await page.getByRole("button", {name: "Balanced", exact: true}).click();
    await page.locator('[data-ui-scale="150"]').click();
    await page.locator("#open-tour").click();
    await page.locator("#tour").waitFor();
    await page.locator("#pause-tour").click();
    await page.locator("#next-tip").click();
    await page.waitForFunction(() => document.getElementById("tour-progress").textContent === "2 / 14");
    await page.locator("#next-tip").focus();
    await page.setViewportSize({width: 383, height: 360});
    const notice = page.locator("#viewport-limit");
    await notice.waitFor();
    await checkPanelBounds(page, "#viewport-limit");
    assert.match(await notice.textContent(), /384 × 360 CSS pixels/);
    assert.match(await notice.textContent(), /Current viewport 383 × 360 CSS pixels/);
    assert.equal(await page.locator("#flight-navigation").isVisible(), false);
    assert.equal(await page.locator("#tour").isVisible(), false);
    assert.equal(await page.locator("#flight-pad").isVisible(), false);
    assert.equal(await page.locator("#universe").getAttribute("tabindex"), "-1");
    assert.equal(await page.locator("#universe").evaluate(node => getComputedStyle(node).pointerEvents), "none");
    assert.equal(await notice.evaluate(node => document.activeElement === node), true);
    await page.keyboard.press("Escape");
    await page.keyboard.press("w");
    await checkSize(page, 383, 360);
    assert.equal(await page.locator("#state").textContent(), "Journey active");
    await page.setViewportSize({width: 384, height: 360});
    await notice.waitFor({state: "hidden"});
    await page.locator("#tour").waitFor();
    assert.equal(await page.locator("#tour-progress").textContent(), "2 / 14");
    assert.equal(await page.locator("#pause-tour").textContent(), "Resume");
    assert.equal(await page.locator("#next-tip").evaluate(node => document.activeElement === node), true);
    assert.equal(await page.locator("html").getAttribute("data-interface-scale"), "150");
    await checkPrimaryNavigation(page);
    await page.setViewportSize({width: 384, height: 359});
    await notice.waitFor();
    assert.match(await notice.textContent(), /Current viewport 384 × 359 CSS pixels/);
    await page.setViewportSize({width: 640, height: 418});
    await page.locator("#tour").waitFor();
    assert.equal(await page.locator("#tour-progress").textContent(), "2 / 14");
    await page.setViewportSize({width: 1280, height: 720});
    await checkSize(page, 960, 540);
    await openDisplay(page);
    assert.equal(await page.locator('[data-quality="balanced"]').getAttribute("aria-pressed"), "true");
    assert.equal(await page.locator('[data-ui-scale="150"]').getAttribute("aria-pressed"), "true");

    await page.locator("#toggle-controls").click();
    await page.locator("#flight-navigation").waitFor({state: "hidden"});
    await page.setViewportSize({width: 383, height: 360});
    await notice.waitFor();
    await page.setViewportSize({width: 640, height: 418});
    await notice.waitFor({state: "hidden"});
    assert.equal(await page.locator("#flight-navigation").isVisible(), false);
    await page.locator("#toggle-controls").click();
    await page.getByRole("heading", {name: "Display", exact: true}).waitFor();

    await page.setViewportSize({width: 280, height: 240});
    await page.goto(unavailableOrigin);
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.rendererState === "failed");
    await page.locator("#retry").waitFor();
    assert.match(await page.locator("#startup-detail").textContent(), /engine file could not be loaded/);
    assert.equal(await notice.isVisible(), false);
  } finally {
    await context.close();
  }
}

async function interfaceScale(browser, origin) {
  const context = await browser.newContext({viewport: {width: 860, height: 560}, deviceScaleFactor: 3, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    const headingHeight = () => page.locator("#library-title").evaluate(title => title.getBoundingClientRect().height);
    const checkParticlePixels = () => page.waitForFunction(() => {
      const canvas = document.getElementById("particle-text");
      const {width, height} = canvas.getBoundingClientRect();
      return window.devicePixelRatio === 3 && canvas.width === Math.round(width * 3) && canvas.height === Math.round(height * 3);
    });

    await page.goto(origin);
    await ready(page);
    await checkParticlePixels();
    const initialFrame = await page.locator("#render-size").textContent();
    await openDisplay(page);
    const defaultHeight = await headingHeight();
    await page.locator('[data-ui-scale="150"]').click();
    assert.equal(await page.locator('[data-ui-scale="150"]').getAttribute("aria-pressed"), "true");
    assert.ok(await headingHeight() > defaultHeight, "150% should make the panel heading larger");
    assert.equal(await page.locator("#render-size").textContent(), initialFrame);
    await checkPanelBounds(page);

    await page.setViewportSize({width: 384, height: 360});
    await checkParticlePixels();
    await checkPanelBounds(page);
    await page.reload();
    await ready(page);
    await openDisplay(page);
    assert.equal(await page.locator('[data-ui-scale="150"]').getAttribute("aria-pressed"), "true");
    await page.locator("#reset-interface-scale").click();
    assert.equal(await page.locator('[data-ui-scale="100"]').getAttribute("aria-pressed"), "true");
    await checkPanelBounds(page);
    assert.equal(await page.locator("#library-back").isVisible(), false);
  } finally {
    await context.close();
  }
}

async function directPages(browser, origin, unavailableOrigin) {
  const context = await browser.newContext({viewport: {width: 280, height: 240}, javaScriptEnabled: false});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/community`);
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    await page.getByRole("link", {name: "GitHub Discussions"}).waitFor();
    assert.equal(await page.locator("#flight-navigation").isVisible(), false);
    assert.equal(await page.locator("#universe").isVisible(), false);
    await page.goto(`${origin}/pixshell-privacy`);
    await page.getByRole("heading", {name: "PixShell privacy notice", exact: true}).waitFor();
    await page.getByRole("link", {name: "Back to PixShell", exact: true}).waitFor();
  } finally {
    await context.close();
  }
  const failureContext = await browser.newContext({viewport: {width: 280, height: 240}});
  try {
    const page = await failureContext.newPage();
    await page.goto(`${unavailableOrigin}/pixshell-privacy`);
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.rendererState === "failed");
    await page.locator("#startup").waitFor({state: "visible"});
    assert.match(await page.locator("#startup-detail").textContent(), /engine file could not be loaded/);
    await page.getByRole("heading", {name: "PixShell privacy notice", exact: true}).waitFor();
    await page.locator("#viewport-document #privacy-page").waitFor();
    await page.getByRole("link", {name: "Back to PixShell", exact: true}).waitFor();
    const documentBox = await page.locator("#viewport-document").boundingBox();
    const documentBottom = documentBox.y + documentBox.height;
    const errorTop = (await page.locator("#startup").boundingBox()).y;
    assert.ok(documentBottom <= errorTop, "The renderer error must remain visible alongside the privacy notice");
  } finally {
    await failureContext.close();
  }
}

async function nativeCaptionFlow(browser, origin, unavailableOrigin) {
  const context = await browser.newContext({viewport: {width: 1000, height: 720}, reducedMotion: "reduce"});
  try {
    const browserPage = await context.newPage();
    await browserPage.goto(origin + "/?embedded=1&caption=1");
    await browserPage.waitForFunction(() => Boolean(document.getElementById("pixshell").dataset.rendererState));
    assert.equal(await browserPage.locator(".masthead").isVisible(), false);
    assert.equal(await browserPage.locator("#native-return").isVisible(), false);
    await browserPage.close();

    await context.addInitScript(() => {
      globalThis.pixshellCaptionRequests = [];
      const bridge = new EventTarget();
      bridge.postMessage = (data) => pixshellCaptionRequests.push(data);
      (globalThis.chrome ??= {}).webview = bridge;
      globalThis.pixshellCaptionState = (data) => bridge.dispatchEvent(new MessageEvent("message", {data}));
    });
    const page = await context.newPage();
    for (const [path, masthead] of [["/", true], ["/?embedded=1", false], ["/community?embedded=1&caption=1", false]]) {
      await page.goto(origin + path);
      await page.waitForFunction(() => Boolean(document.getElementById("pixshell").dataset.rendererState));
      assert.equal(await page.locator(".masthead").isVisible(), masthead);
      assert.equal(await page.locator("#native-return").isVisible(), false);
      assert.deepEqual(await page.evaluate(() => pixshellCaptionRequests), []);
    }

    const livePath = "/?embedded=1&caption=1";
    await page.goto(origin + livePath);
    await ready(page);
    await page.locator(".masthead").waitFor();
    const brand = page.getByRole("link", {name: "PixShell · o0space0o.app home", exact: true});
    const back = page.getByRole("button", {name: "Return to PixShell", exact: true});
    const minimize = page.getByRole("button", {name: "Minimize", exact: true});
    const close = page.getByRole("button", {name: "Close window", exact: true});
    const toggle = page.locator("#toggle-controls");
    await brand.waitFor();
    assert.equal(await page.title(), "PixShell · o0space0o.app");
    assert.equal(await brand.locator(".brand-domain").textContent(), "o0space0o.app");
    await back.focus();
    await back.press("Enter");
    await minimize.click();
    await page.getByRole("button", {name: "Maximize", exact: true}).click();
    await page.evaluate(() => pixshellCaptionState("pixshell:maximized"));
    const restore = page.getByRole("button", {name: "Restore window", exact: true});
    await restore.waitFor();
    assert.equal(await restore.locator(".particle-icon").getAttribute("data-icon"), "caption-restore");
    await restore.click();
    await page.evaluate(() => pixshellCaptionState("pixshell:restored"));
    await page.getByRole("button", {name: "Maximize", exact: true}).waitFor();
    await close.click();
    assert.deepEqual(await page.evaluate(() => pixshellCaptionRequests), [
      "pixshell:caption-ready", "pixshell:return", "pixshell:minimize",
      "pixshell:toggle-maximize", "pixshell:toggle-maximize", "pixshell:close",
    ]);

    await toggle.click();
    await page.getByRole("button", {name: "Show controls", exact: true}).waitFor();
    assert.equal(await brand.isVisible(), true);
    assert.equal(await back.isVisible(), true);
    assert.equal(await minimize.isVisible(), true);
    assert.equal(await close.isVisible(), true);
    await toggle.click();
    await openDisplay(page);
    await page.getByRole("button", {name: "150%", exact: true}).click();
    await page.waitForFunction(() => document.documentElement.dataset.interfaceScale === "150");
    for (const [width, height] of [[640, 480], [384, 360], [280, 240]]) {
      await page.setViewportSize({width, height});
      await page.waitForFunction((width) => document.getElementById("universe").clientWidth === width, width);
      const buttons = await page.locator(".masthead button").evaluateAll((buttons) =>
        buttons.map((button) => {
          const {left, top, right, bottom} = button.getBoundingClientRect();
          return {left, top, right, bottom};
        }));
      const masthead = await page.locator(".masthead").boundingBox();
      const brandBox = await brand.boundingBox();
      assert.equal(buttons.length, 5);
      assert.ok(brandBox.x + brandBox.width <= buttons[0].left, "Domain identity fits before Return");
      for (let index = 0; index < buttons.length; index += 1) {
        const {left, top, right, bottom} = buttons[index];
        assert.ok(left >= 0 && top >= 0 && right <= width && bottom <= masthead.height,
          `Caption control fits the viewport at ${width} × ${height}`);
        assert.ok(index === 0 || buttons[index - 1].right <= left + .25,
          `Caption targets overlap at ${width} × ${height}: ${JSON.stringify(buttons)}`);
      }
    }
    await page.getByRole("heading", {name: "Enlarge the viewport", exact: true}).waitFor();
    await back.click();
    assert.equal(await page.evaluate(() => pixshellCaptionRequests.at(-1)), "pixshell:return");

    await page.goto(unavailableOrigin + livePath);
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.rendererState === "failed");
    await back.click();
    assert.deepEqual(await page.evaluate(() => pixshellCaptionRequests), ["pixshell:caption-ready", "pixshell:return"]);
  } finally {
    await context.close();
  }
}

async function formationStudioFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 1100, height: 720}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    await page.locator("#open-universe").click();
    await page.locator("#open-studio").click();
    const studio = page.locator("#studio-panel");
    await studio.getByRole("heading", {name: "Formation studio", exact: true}).waitFor();
    assert.equal(await studio.getByText("Travel paused", {exact: true}).count(), 0);
    await page.waitForFunction(() => document.querySelector("#pixshell").dataset.studioActive === "true");
    const preview = studio.locator("#studio-preview-image");
    const previewReady = () => studio.locator("#studio-preview-status").waitFor({state: "hidden", timeout: 45_000});
    await previewReady();
    const hasLight = await preview.evaluate((canvas) => {
      const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      return pixels.some((channel, index) => index % 4 === 3 && channel > 30);
    });
    assert.ok(hasLight, "The preview draws actual transparent formation pixels");
    assert.deepEqual(await studio.getByRole("tab").allTextContents(), ["Library", "Catalog", "Shape", "Light", "Motion", "Variants", "View", "Universe"]);

    await studio.getByRole("tab", {name: "Shape"}).click();
    const armField = studio.getByRole("button", {name: /^Spiral arms,/});
    await armField.click();
    const armInput = studio.getByRole("textbox", {name: "Spiral arms"});
    await armInput.fill("99");
    await armInput.press("Enter");
    await page.waitForFunction(() => document.querySelector("#studio-notice").textContent.includes("1–8 arms"));
    await armInput.fill("5");
    await armInput.press("Enter");
    await studio.getByRole("button", {name: "Spiral arms, 5", exact: true}).waitFor();
    await previewReady();

    await studio.getByRole("button", {name: "Preview layer, Rendered", exact: true}).click();
    await studio.getByRole("button", {name: "Preview layer, Skeleton", exact: true}).waitFor();
    await studio.getByRole("button", {name: "Bounds", exact: true}).click();
    assert.equal(await studio.getByRole("button", {name: "Bounds", exact: true}).getAttribute("aria-pressed"), "true");
    await studio.getByRole("tab", {name: "Library"}).click();
    const originalSeed = await studio.getByRole("button", {name: /^Seed,/}).textContent();
    await studio.getByRole("button", {name: "Next seed study", exact: true}).click();
    await page.waitForFunction(() => document.querySelector("#studio-notice").textContent.includes("Seed study 2"));
    assert.notEqual(await studio.getByRole("button", {name: /^Seed,/}).textContent(), originalSeed);
    await studio.getByRole("button", {name: "Previous seed study", exact: true}).click();
    await page.waitForFunction(() => document.querySelector("#studio-notice").textContent.includes("Seed study 1"));
    assert.equal(await studio.getByRole("button", {name: /^Seed,/}).textContent(), originalSeed);

    await studio.getByRole("tab", {name: "Variants"}).click();
    await studio.getByRole("button", {name: /^Variant count,/}).click();
    const variantCount = studio.getByRole("textbox", {name: "Variant count", exact: true});
    await variantCount.fill("2");
    await variantCount.press("Enter");
    await studio.getByRole("button", {name: "Generate variants", exact: true}).click();
    await page.waitForFunction(() => document.querySelector("#studio-notice").textContent === "Added 2 seeded variants.");
    await previewReady();
    const baselineEvent = page.waitForEvent("download");
    await studio.getByRole("button", {name: "Baseline", exact: true}).click();
    const baseline = await baselineEvent;
    assert.match(baseline.suggestedFilename(), /-baseline\.zip$/);
    const baselineFile = {name: baseline.suggestedFilename(), mimeType: "application/zip",
      buffer: await readFile(await baseline.path())};

    await page.locator("#toggle-controls").click();
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.studioActive === "false");
    await page.locator("#toggle-controls").click();
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.studioActive === "true");
    assert.equal(await studio.getByRole("tab", {name: "Variants"}).getAttribute("aria-selected"), "true");

    await studio.getByRole("tab", {name: "Library"}).click();
    const exportEvent = page.waitForEvent("download");
    await studio.getByRole("button", {name: "Export", exact: true}).click();
    const exported = await exportEvent;
    const library = JSON.parse(await readFile(await exported.path(), "utf8"));
    assert.equal(library.formations.length, 10);
    assert.equal(library.formations[0].shape.arms, 5);
    await studio.locator("#studio-file-input").setInputFiles(baselineFile);
    await page.waitForFunction(() => document.querySelector("#studio-notice").textContent === "Deep field loaded.");
    assert.match(await studio.locator("#studio-selection").textContent(), /1 of 1/);
    await previewReady();
    await page.setViewportSize({width: 640, height: 480});
    await checkPanelBounds(page, "#studio-panel");
    await studio.getByRole("button", {name: "Use field", exact: true}).click();
    await page.getByRole("heading", {name: "Travel", exact: true}).waitFor({timeout: 45_000});
    const parked = await page.locator("#pixshell").getAttribute("data-studio-active");
    assert.equal(parked, "false");
    await page.locator("#open-universe").click();
    await page.getByRole("button", {name: "Deep field", exact: true}).click();
    assert.match(await page.locator("#field-summary").textContent(), /Formation baseline · 1 formation/);
  } finally {
    await context.close();
  }
}

async function formationPlanFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 900, height: 640}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    await page.locator("#open-universe").click();
    await page.locator("#open-studio").click();
    const studio = page.locator("#studio-panel");
    await studio.locator("#studio-preview-status").waitFor({state: "hidden", timeout: 45_000});
    await studio.getByRole("tab", {name: "Variants", exact: true}).click();
    const [chooser] = await Promise.all([
      page.waitForEvent("filechooser"),
      studio.getByRole("button", {name: "Open plan", exact: true}).click(),
    ]);
    const plan = {version: 1, name: "Test orbital study", seed: "bdce31590de675b4", groups: [{
      id: "tilted-disk", count: 3, source: {preset: "whirlpool-study"},
      spread: {shape: 0, light: 0, motion: 0},
      variations: {
        "shape.arms": {range: [4, 6]},
        "appearance.gas_color": {choices: [[0.38, 0.72, 0.89], [0.98, 0.24, 0.43]]},
        "motion.orbit_radius_light_years": {range: [1000, 4000], scale: "logarithmic"},
        "motion.orbit_axis_ratio": {range: [0.65, 0.65]},
        "motion.orbit_inclination_radians": {range: [Math.PI / 3, Math.PI / 3]},
        "motion.orbit_retrograde": {choices: [true]},
      },
    }]};
    await chooser.setFiles({name: "Orbital study.json", mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify(plan))});
    await studio.getByText("Generated 3 formations from the plan.", {exact: true}).waitFor();
    assert.match(await studio.locator("#studio-selection").textContent(), /1 of 3$/);
    await studio.getByRole("tab", {name: "Variants", exact: true}).click();
    await studio.getByRole("button", {name: "Open plan", exact: true}).click();
    await studio.getByText("Export changes, or select Open plan again to replace them.", {exact: true}).waitFor();

    await studio.getByRole("tab", {name: "Motion", exact: true}).click();
    const direction = studio.getByRole("button", {name: "Orbit direction, Retrograde", exact: true});
    await direction.click();
    await studio.getByRole("button", {name: "Orbit direction, Prograde", exact: true}).waitFor();
    await studio.getByRole("button", {name: "Next settings page", exact: true}).click();
    const tilt = studio.getByRole("button", {name: /^Orbit tilt \(degrees\), 60/});
    await tilt.click();
    const editor = studio.getByRole("textbox", {name: "Orbit tilt (degrees)", exact: true});
    await editor.fill("45");
    await editor.press("Enter");
    await studio.getByRole("button", {name: /^Orbit tilt \(degrees\), 45/}).waitFor();
    await page.setViewportSize({width: 640, height: 480});
    await checkPanelBounds(page, "#studio-panel");
    await studio.getByRole("tab", {name: "Library", exact: true}).click();
    await studio.getByRole("button", {name: "Use field", exact: true}).click();
    await page.getByRole("heading", {name: "Travel", exact: true}).waitFor({timeout: 45_000});
  } finally {
    await context.close();
  }
}

async function formationCatalogFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 900, height: 640}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    await page.locator("#open-universe").click();
    await page.locator("#open-studio").click();
    const studio = page.locator("#studio-panel");
    const tab = studio.getByRole("tab", {name: "Catalog", exact: true});
    await tab.click();
    await studio.getByText(/^\d{3} formation types\.$/).waitFor();
    await studio.getByRole("button", {name: /^Find type,/}).click();
    const query = studio.getByRole("textbox", {name: "Find type", exact: true});
    await query.fill("butterfly-nebula-ngc6302");
    await query.press("Enter");
    await studio.getByRole("button", {name: /^Formation type, Butterfly nebula/i}).waitFor();
    await studio.getByRole("button", {name: "Add formation", exact: true}).click();
    await studio.getByRole("button", {name: "Formation, Gas and dust cloud", exact: true}).waitFor();
    await studio.locator("#studio-preview-status").waitFor({state: "hidden", timeout: 45_000});
    const preview = await studio.locator("#studio-preview-image").evaluate((canvas) => {
      const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      return pixels.some((channel, index) => index % 4 === 3 && channel > 20);
    });
    assert.ok(preview, "The selected nebula has visible 3D emission.");
    await studio.getByRole("button", {name: "Preview layer, Rendered", exact: true}).click();
    await studio.getByRole("button", {name: "Preview layer, Gas", exact: true}).waitFor();
    await tab.click();
    const first = studio.getByRole("button", {name: "Load first 40", exact: true});
    await first.click();
    await studio.getByText("Export changes, or select Load first 40 again to replace them.", {exact: true}).waitFor();
    await first.click();
    await studio.getByText("Loaded the first 40 formation types.", {exact: true}).waitFor();
    assert.match(await studio.locator("#studio-selection").textContent(), /1 of 40$/);
    await studio.getByRole("button", {name: "Use field", exact: true}).click();
    await page.getByRole("heading", {name: "Travel", exact: true}).waitFor({timeout: 45_000});
  } finally {
    await context.close();
  }
}

async function deepFieldFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 1080, height: 720}, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(origin);
    await ready(page);
    const field = page.locator("#deep-field-page");
    const open = async () => {
      await page.locator("#open-universe").click();
      await page.getByRole("button", {name: "Deep field", exact: true}).click();
      await field.waitFor();
    };
    const button = (name) => field.getByRole("button", {name, exact: true});
    const previewReady = () => field.locator("#field-preview-status").waitFor({state: "hidden", timeout: 45_000});
    await open();
    await button("Generate").click();
    await page.waitForFunction(() => document.getElementById("field-selection").textContent.endsWith("1 of 1"));
    await previewReady();
    const pixels = await field.locator("#field-preview-image").evaluate((canvas) => {
      const {width, height} = canvas;
      const pixels = canvas.getContext("2d").getImageData(0, 0, width, height).data;
      return pixels.some((channel, index) => index % 4 === 3 && channel > 30);
    });
    assert.ok(pixels, "Deep field draws selected formation pixels");
    await button("Generate").click();
    await page.waitForFunction(() => document.getElementById("field-selection").textContent.endsWith("2 of 2"));
    await button("Previous").click();
    await page.waitForFunction(() => document.getElementById("field-selection").textContent.endsWith("1 of 2"));
    await button("Next").click();
    await page.waitForFunction(() => document.getElementById("field-selection").textContent.endsWith("2 of 2"));
    await previewReady();
    await button("Place").click();
    await page.getByRole("heading", {name: "Travel", exact: true}).waitFor({timeout: 45_000});
    await open();
    await button("Remove").click();
    await page.waitForFunction(() => document.getElementById("field-notice").textContent === "Placement cleared.");
    assert.ok(await button("Remove").isDisabled());

    const event = page.waitForEvent("download");
    await button("Export").click();
    const download = await event;
    const payload = await readFile(await download.path());
    const manifest = JSON.parse(payload.toString("utf8"));
    assert.equal(manifest.formations.length, 2);
    assert.notEqual(manifest.formations[0].seed, manifest.formations[1].seed);
    await field.locator("#field-file").setInputFiles({
      name: download.suggestedFilename(), mimeType: "application/json", buffer: payload,
    });
    await page.waitForFunction(() => document.getElementById("field-notice").textContent === "Deep field loaded.");
    assert.match(await field.locator("#field-summary").textContent(), /My deep field · 2 formations/);
    await button("Restore built-in universe").click();
    await page.waitForFunction(() => document.getElementById("field-summary").textContent === "Built-in universe");
    await button("Use field").click();
    await page.getByRole("heading", {name: "Travel", exact: true}).waitFor({timeout: 45_000});
  } finally {
    await context.close();
  }
}

const {server, origin} = await serve();
const {server: failureServer, origin: unavailableOrigin} = await serve({wasmAvailable: false});
let failures = 0;
try {
  for (const name of requested) {
    let browser;
    try {
      browser = await engines[name].launch({headless: true, ...(name === "edge" ? {channel: "msedge"} : {})});
      console.log(`${name} ${browser.version()}`);
      const pageErrors = [];
      browser.on("context", context => {
        context.on("weberror", error => pageErrors.push(error.error().message));
      });
      for (const [description, check] of [
        ["physical size and navigation", desktopFlow],
        ["extended travel speed and adjustable optimization", extendedTravelSettings],
        ["secondary particle navigation", secondaryNavigation],
        ["short embedded viewport", shortViewportFlow],
        ["native Live PixShell caption", nativeCaptionFlow],
        ["Formation studio and Deep field", formationStudioFlow],
        ["Formation plans and orbit controls", formationPlanFlow],
        ["Categorized formation catalog and first flight", formationCatalogFlow],
        ["Deep field generation and placement", deepFieldFlow],
        ["minimum viewport and recovery", minimumViewportFlow],
        ["standard canvas and high-resolution modes", qualityModes],
        ["saved render budget and storage denial", savedRenderBudget],
        ["explicit standard canvas recovery", explicitlySelectStandardCanvas],
        ["interface scale and persistence", interfaceScale],
        ["direct entries", directPages],
      ]) {
        pageErrors.length = 0;
        try {
          await check(browser, origin, unavailableOrigin);
          assert.deepEqual(pageErrors, [], "The browser reported uncaught page errors");
          console.log(`  Passed ${description}`);
        } catch (error) {
          failures += 1;
          console.error(`  Failed ${description}\n${error.message}`);
        }
      }
    } catch (error) {
      failures += 1;
      console.error(`Could not launch ${name}\n${error.message}`);
    } finally {
      await browser?.close();
    }
  }
} finally {
  server.close();
  failureServer.close();
}
if (failures) process.exitCode = 1;
