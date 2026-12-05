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
  [".js", "application/javascript"], [".wasm", "application/wasm"], [".json", "application/json"],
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
const expectedCache = new Map([
  ["/", "no-cache"], ["/community", "no-cache"], ["/pixshell-privacy", "no-cache"],
  ["/release.json", "no-store"], [appAsset, "public, max-age=31536000, immutable"],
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

async function desktopFlow(browser, origin) {
  const context = await browser.newContext({viewport: {width: 961, height: 541}, deviceScaleFactor: 1.25, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto(origin);
    await ready(page);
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
    await page.getByRole("button", {name: "Support on Microsoft Store", exact: true}).click();
    assert.equal(await page.getByRole("link", {name: "Open Microsoft Store"}).getAttribute("href"), "https://apps.microsoft.com/detail/9MZ6WTZ6CT1P");
    await checkPanelBounds(page);
    await page.locator("#toggle-controls").click();
    await page.locator("#flight-navigation").waitFor({state: "hidden"});
    await page.locator("#toggle-controls").click();
    await page.getByRole("link", {name: "Open Microsoft Store"}).waitFor();
    assert.deepEqual(errors, []);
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
    await page.locator("#open-keys").click();
    await page.getByRole("button", {name: "Render size", exact: true}).click();
    await page.getByRole("button", {name: "Full HD budget", exact: true}).click();
    await checkSize(page, 1920, 1080);
    await page.getByRole("button", {name: "Maximum pixels", exact: true}).click();
    await checkSize(page, 3840, 2160);
    await page.setViewportSize({width: 5120, height: 1440});
    await checkSize(page, 5120, 1440, "display-size");
    await checkSize(page, 5120, 1440);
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
      await page.locator("#open-keys").click();
      await page.locator("#open-quality").click();
      await page.getByRole("button", {name: "Balanced", exact: true}).click();
      await checkSize(page, 960, 540);
      assert.match(await page.locator("#quality-storage-status").textContent(), storageAvailable ? /saved/ : /this session/);
      await page.reload();
      await ready(page);
      if (storageAvailable) {
        await checkSize(page, 960, 540);
        await page.locator("#open-keys").click();
        await page.locator("#open-quality").click();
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
  const context = await browser.newContext({viewport: {width: 390, height: 360}, hasTouch: true, deviceScaleFactor: 2, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/community?embedded=1`);
    await ready(page);
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    await checkPanelBounds(page);
    await page.setViewportSize({width: 600, height: 310});
    await checkPanelBounds(page);
    await openAbout(page);
    await page.getByRole("button", {name: "Support on Microsoft Store", exact: true}).click();
    assert.equal(await page.locator("#store-checkout").isVisible(), false);
    assert.match(await page.locator("#store-support-status").textContent(), /Return to the Windows app/);
    await checkPanelBounds(page);

    await page.setViewportSize({width: 480, height: 297});
    await page.locator("#open-tour").click();
    await page.locator("#tour").waitFor();
    await checkPanelBounds(page, "#tour");
    const gap = await page.locator("#tour").evaluate(guide =>
      guide.getBoundingClientRect().top - document.getElementById("open-keys").getBoundingClientRect().bottom
    );
    assert.ok(gap >= 0, `Guide covers the Keys button by ${-gap}px in the embedded viewport`);

    await page.setViewportSize({width: 280, height: 240});
    await page.locator("#open-keys").click();
    await page.locator("#open-interface-scale").click();
    await page.locator('[data-ui-scale="150"]').click();
    await checkPanelBounds(page);
    await page.locator("#open-flight").click();
    await checkPanelBounds(page, "#flight-panel");
    const pad = page.locator("#flight-pad");
    if (await pad.isVisible()) {
      const gutters = await pad.evaluate(pad => {
        const {left, right} = pad.getBoundingClientRect();
        return [left, innerWidth - right];
      });
      assert.ok(gutters[1] >= gutters[0] - 1, `Touch controls overrun the trailing gutter: ${gutters}`);
    }
  } finally {
    await context.close();
  }
}

async function interfaceScale(browser, origin) {
  const context = await browser.newContext({viewport: {width: 860, height: 560}, deviceScaleFactor: 1.25, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    const openScale = async () => {
      await page.locator("#open-keys").click();
      await page.locator("#open-interface-scale").click();
      await page.locator("#interface-scale-page").waitFor();
    };
    const headingHeight = () => page.locator("#library-title").evaluate(title => title.getBoundingClientRect().height);

    await page.goto(origin);
    await ready(page);
    const initialFrame = await page.locator("#render-size").textContent();
    await openScale();
    const defaultHeight = await headingHeight();
    await page.locator('[data-ui-scale="150"]').click();
    assert.equal(await page.locator('[data-ui-scale="150"]').getAttribute("aria-pressed"), "true");
    assert.ok(await headingHeight() > defaultHeight, "150% should make the panel heading larger");
    assert.equal(await page.locator("#render-size").textContent(), initialFrame);
    await checkPanelBounds(page);

    await page.setViewportSize({width: 390, height: 360});
    await checkPanelBounds(page);
    await page.reload();
    await ready(page);
    await openScale();
    assert.equal(await page.locator('[data-ui-scale="150"]').getAttribute("aria-pressed"), "true");
    await page.locator("#reset-interface-scale").click();
    assert.equal(await page.locator('[data-ui-scale="100"]').getAttribute("aria-pressed"), "true");
    await checkPanelBounds(page);
  } finally {
    await context.close();
  }
}

async function directPages(browser, origin, unavailableOrigin) {
  const context = await browser.newContext({javaScriptEnabled: false});
  try {
    const page = await context.newPage();
    await page.goto(`${origin}/community`);
    await page.getByRole("heading", {name: "PixShell community", exact: true}).waitFor();
    await page.getByRole("link", {name: "GitHub Discussions"}).waitFor();
    await page.goto(`${origin}/pixshell-privacy`);
    await page.getByRole("heading", {name: "PixShell privacy notice", exact: true}).waitFor();
  } finally {
    await context.close();
  }
  const failureContext = await browser.newContext();
  try {
    const page = await failureContext.newPage();
    await page.goto(`${unavailableOrigin}/pixshell-privacy`);
    await page.locator("#startup").waitFor({state: "visible"});
    assert.match(await page.locator("#startup-detail").textContent(), /engine file could not be loaded/);
    await page.getByRole("heading", {name: "PixShell privacy notice", exact: true}).waitFor();
    await page.getByRole("link", {name: "Back to PixShell", exact: true}).waitFor();
  } finally {
    await failureContext.close();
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
      for (const [description, check] of [
        ["physical size and navigation", desktopFlow],
        ["short embedded viewport", shortViewportFlow],
        ["standard canvas and high-resolution modes", qualityModes],
        ["saved render budget and storage denial", savedRenderBudget],
        ["explicit standard canvas recovery", explicitlySelectStandardCanvas],
        ["interface scale and persistence", interfaceScale],
        ["direct entries", directPages],
      ]) {
        try {
          await check(browser, origin, unavailableOrigin);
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
