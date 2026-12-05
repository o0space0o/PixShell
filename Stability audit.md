# PixShell stability audit

## What changed in 0.12.0

| Area | Finding | Correction |
| --- | --- | --- |
| Windows layout | Short and high-DPI windows could clip the guide, shortcut editor, or About controls. | The layout uses both viewport axes, reflows guide text, and keeps the selected shortcut visible. About shows the physical frame and Windows scale. |
| Windows frame | Startup size used unscaled limits. Maximize could use the wrong monitor work area. A resize could leave the old hit targets active. | Startup sizing uses the window DPI. The proposed maximized bounds determine the work area. Caption hit tests use the current size and expose the maximize button to Windows Snap. |
| Rounded window | The custom frame did not request Windows 11 corner rounding. | The Desktop Window Manager rounds the restored window. The same outer frame contains the native flight and Live PixShell. |
| Live PixShell | The embedded browser could keep an outdated size after a failed update and miss a parent move at the same size. Startup could wait indefinitely. The title bar lost its sky when the website opened. Keyboard focus and orbital time did not resume smoothly. | Committed bounds track successful changes and the controller receives parent movement. Timeout and renderer exit surface a clear error. The paused native sky remains behind the title bar. Tab navigation moves between the caption and embedded page, and the native orbital clock pauses with flight. |
| Browser scaling | Fractional device scale could lose a pixel and a density-only display change could go unnoticed. | The app measures physical pixels, validates browser-reported measurements against the viewport, and checks for density changes while drawing. Keys → Render size reports the measured display, the last frame actually drawn, and the active presentation mode. |
| Browser resizing | Hidden canvases could allocate tiny buffers and rapid changes could queue obsolete resizes. | The window requests at most one frame at a time. The next request takes the most recent visible size. A rejected resize retains the last frame and exposes the error and retry control. |
| Browser presentation | The worker canvas and optional Canvas text APIs vary by browser. | Both presentation modes use the same WebAssembly renderer. PixShell checks canvas support before starting and reports which mode it uses. A worker canvas failure offers Standard canvas as an explicit action. Particle labels handle optional text metrics and rounded-path support, and forced-colors mode presents legible text. |
| Short and touch viewports | The circular dial and touch controls could leave too little room for the open panel. | Short viewports use a compact row, preserve space for active controls, and keep the open panel scrollable. |
| Spiral galaxy structure | Diffuse opacity and gas light covered the gaps between arms. Some projected cluster spirals also received a straight dust strip. Nearby arm shapes used a shared profile. | Absorption follows the inner edges of the arms, and gas light follows the ridges and resolved branches. The formation seed varies the shape, brightness, and taper of the visible arms. The older stellar disk remains visible between them. |
| Repeat browser visits | The browser reset the selected render budget and revalidated every fingerprinted asset. | PixShell remembers the selected budget locally. Content-addressed assets can be cached independently from the HTML and release marker. |
| Interface size | Display density and render size gave users no way to change the size of the particle interface independently. | The Windows shell and browser edition save their own interface scale. Smaller viewports constrain the layout so the selected controls remain usable. |
| Direct pages | A renderer error could compete with Privacy or Community content. | Direct entries preserve readable content and links when JavaScript is disabled or the engine fails. |
| Shortcuts | Capture could stay armed after focus moved to flight. Separate sessions could overwrite independent saved changes. | Capture ends on focus loss. Windows serializes settings writes. Browsers synchronize saved bindings across tabs and serialize changes when Web Locks is available. If writes are blocked, the editor reports that changes are session-only. |
| Failure reporting | Closed console output could panic the CLI. A graphical execution failure could be visible only in a local log. | Output errors return normally. Windows shows a system error dialog when graphical execution fails and records the error under the current user profile. |

## Verification record

The Windows checks ran on 5 December 2026 on a Microsoft Windows Dev Kit 2023 with an eight-core ARM64 Snapdragon Compute Platform, 32 GiB of installed memory, and a Qualcomm Adreno 8cx Gen 3 using driver 30.0.4122.4000. Windows 11 Pro build 26300.10075 used a 1920 × 1080 display at 60 Hz. The comparison exercised CPU and Direct3D 11 rendering.

The 0.12.0 build passed 129 native tests on ARM64 and under x64 emulation. The Direct3D comparison matched the CPU raster within two 8-bit RGB levels per channel across 16 views, including 4K, 5120 × 1440, textured flybys, and inclined galaxy volumes. The package check unpacked and verified both ARM64 and x64 executables.

The browser suite passed in Edge 158, Chromium 159, Firefox 159, and the Windows WebKit 27.2 test port. The packaged ARM64 app opened the deployed 0.12.0 website below the native caption, resized its embedded browser, returned to native flight, and reopened the site. Native accessibility worked before the browser opened.

## Repeat the checks

Run the native checks in the [verification instructions](README.md#verification). Use the same Windows adapter for the GPU and CPU comparison. Inspect the built executable at minimum size, restored, and maximized. Check the caption, panel focus, and Live PixShell Return before and after a resize. On a mixed-DPI setup, drag the same window and an open Live PixShell across monitors with different scaling.

Build the publication files with `Tools/Build web release.ps1`. Run the following against that output with Playwright and its Chromium, Firefox, and WebKit browsers installed. The Edge check uses an installed Microsoft Edge. A local QA-only Playwright installation can be selected with `PIXSHELL_PLAYWRIGHT_MODULE` pointing to its `index.mjs`.

```powershell
node 'Tools/Check web browsers.mjs' '<web release directory>'
```

The browser check covers startup, fractional-density resize, narrow touch layout, internal navigation, saved interface scale, Standard canvas, 4K and 5120 × 1440 frame sizes, and direct Privacy and Community pages. Pass browser names after the release directory to select engines. The check serves the built release with its production security headers and deliberately breaks the engine download in a separate test.

At 480 × 297, the 0.11.3 embedded view covered 41 px of the Keys button with the guide panel. The compact navigation leaves space between the guide and the Keys button. Interface scale changes keep the viewport rendering at 480 × 297. The 280 × 240 browser check at 150% covers both touch control gutters. Windows layout tests exercise every scale choice on viewports from 320 × 240 through 3840 × 2160 at Windows scaling up to 200%.

When reporting a problem, include the PixShell version, browser or Windows build, and the viewport and frame values. Add the page or flight control you were using and the steps that reproduce the problem. Resolution and presentation diagnostics stay in the app.
