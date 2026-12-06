# PixShell stability audit

## Website and Live PixShell in 0.15.0

The website now opens the same seven main sections as Windows. The browser uses the shared Rust Journey, formation validator, and volume compositor. Formation studio offers transparent previews over the paused space view. Deep field can import, generate, inspect, export, and place formations. Capture saves a PNG or generates a fixed-step MP4 with the visible particle controls if selected.

The 6 December 2026 checks ran on a Windows Dev Kit 2023 with an eight-core ARM64 Snapdragon Compute Platform, Qualcomm Adreno 8cx Gen 3, 32 GiB installed memory (31.41 GiB usable), and Windows 11 Pro build 26300.10075. The connected display runs at 1920 × 1080. The browser used its WebAssembly software renderer, with separate browser H.264 encoding checks. The Windows suite passed 215 tests on native ARM64 and 215 under x64 emulation.

The Edge release suite passed all twelve flows, including compact resizing, the Live caption, Formation studio, Deep field placement, and standard canvas at 4K and 5120 × 1440. A downloaded 1280 × 720 H.264 clip decoded all 120 frames at 24 fps and 5 seconds. Its first frame preserved the Travel controls and the 3:2 viewport framing. In a separate Studio clip the preview reached its authored end pose while the space background stayed parked. The installed 0.14.1 host opened the staged site in real ARM64 WebView2 and downloaded a 1440 × 825 PNG and a second 120-frame, five-second H.264 MP4.

The browser loaded the 992-formation test library. On this device its initial 640 × 360 frames took about 257–370 ms when rendering dense volumes. Native Direct3D and browser software rendering have different performance characteristics. MP4 requires a supported browser H.264 encoder and configuration. PNG remains available when the browser lacks H.264 encoding.

## Particle lettering and supported sizes in 0.13.4

Browser text uses round particles at every tested pixel density. Denser foreground samples make the glyph strokes continuous at normal viewing size. The tint behind the letters follows the glyph particles, leaving the rest of the sky visible. Display choices use 13 px text at 100% interface scale. The full browser interface requires 384 × 360 CSS pixels. The Windows window normally uses a 640 × 480 minimum client size in logical pixels, subject to the monitor work area.

The five web navigation icons sample round particles along curves and strokes. A comparison of 135 emitters at 1× and 3× confirmed that the animated particles start at the static icon positions. Desktop and 384 × 360 visuals were checked at 1×, 2×, and 3× densities.

On the Windows Dev Kit, a resize request for 320 × 240 produced a 640 × 480 client at 96 DPI. Display reported the resulting physical frame and the normal logical minimum. The Live layout left at least 640 × 396 CSS pixels at the normal minimum with 150% interface scale selected. Native lettering and icon captures were reviewed at standard and 200% Windows scaling with a bright galaxy behind the interface.

The final 0.13.4 web archive passed 32 flows across Edge, Chromium, Firefox, and Windows WebKit. It preserved the selected interface scale and render budget across the minimum-size boundary. ARM64 and x64 emulation each passed 132 native tests. The 16-view Direct3D comparison stayed within two 8-bit RGB levels per channel, and both architectures in the 1.13.4.0 bundle passed package validation.

## Microsoft Store menu and particle detail in 0.13.2

About uses Microsoft Store in both editions. The browser links to the free Windows listing. The embedded web edition directs users to the Windows title bar's Return to PixShell control, where About can open the same listing.

The web particle layer draws at the viewport's physical density, independently of the sky render budget. The 3× test checks the label bitmap before and after resizing. On compact touch layouts, Guide and information panels use the space available above the safe area. The flight pad returns in Flight and when those panels close. At 280 × 240 and 150% interface scale, the first Display choice row and both Controls options fit without scrolling.

Web 0.13.2 narrows text and icon particles by 20% at 2× and 3× pixel density. The reduction is smaller at 1× to preserve contrast. Fixed-seed Edge comparisons at desktop and 280 × 240 checked glyph dimensions, touch targets, dot centers, and sky resolution. The median animation callback interval was 16.7 ms in the tested Display and Controls transitions.

The final web archive passed all 28 browser flows. The production homepage, Privacy, and Community entries served the matching content-addressed runtime. The homepage's Microsoft Store action links to the verified free Windows listing.

Native offscreen pixel checks used production font and software rendering at 96, 144, and 192 DPI. At the 480 × 360 Windows minimum, Controls used an 11 px font size and 136 particle samples, while Display used 12 px and 161 samples. At the simulated 200% Windows minimum of 960 × 720, the font sizes were 22 and 24 px respectively. The 0.13.1 Windows build passed 130 tests on ARM64 and in x64 emulation, and the 1.13.1.0 bundle passed validation for both architectures.

Native 0.13.2 narrowed resolved icon particles by about 26% and large text particles by up to 23%. At 480 × 360, the icon cores and text pixel coverage stayed comparable. Particle positions and hit areas stay fixed. In the 16-view Direct3D comparison, the guide and controls differed from software by at most one 8-bit RGB level per channel. The largest difference across the set was two levels. All 130 native tests passed on ARM64 and in x64 emulation. The 1.13.2.0 bundle passed package validation for both architectures.

## Navigation in 0.13.0

Guide, Flight, Controls, Display, and About are the primary sections. Controls has separate Keyboard and Mouse pages. Display groups the interface scale with the frame information and, on the web, the render budget. About groups project and policy pages. Each child page returns to its section, and each section uses the interface scale within its available viewport.

On the Windows Dev Kit listed below, 130 native tests passed on ARM64 and under x64 emulation. The Direct3D comparison again stayed within two 8-bit RGB levels per channel over 16 production views. The 1.13.0.0 bundle was unpacked and verified for both architectures. A separate ARM64 test at the 480 × 360 Windows window minimum checked the primary order, saved 150% scaling, the Display readout, and focus returning to the correct input option.

All 28 browser flows passed across Edge, Chromium, Firefox, and Windows WebKit. The suite exercised keyboard navigation during particle transitions, five touch targets at 280 × 240, frame sizing at 4K and 5120 × 1440, saved settings, denied storage writes, explicit canvas recovery, and a simulated engine download failure. An Edge upgrade from Web 0.12.1 kept 125% interface scale, the Balanced frame budget, and a remapped forward key.

The packaged ARM64 app drew the deployed Web 0.13.0 in a 740 × 445 viewport below the native 63 px title bar. Keyboard navigation reached Guide, Keyboard, Mouse, and Display. Resizing, returning to native About, and reopening the embedded view worked.

## Display settings in Web 0.12.1

Web 0.12.1 grouped Interface scale and Render size under About. The existing browser settings carried over. The production web bundle passed all seven flows in Edge, Chromium, Firefox, and Windows WebKit. The live homepage opened both settings through About.

## What changed in 0.12.0

| Area | Finding | Correction |
| --- | --- | --- |
| Windows layout | Short and high-DPI windows could clip the guide, shortcut editor, or About controls. | The layout uses both viewport axes, reflows guide text, and keeps the selected shortcut visible. About shows the physical frame and Windows scale. |
| Windows frame | Startup size used unscaled limits. Maximize could use the wrong monitor work area. A resize could leave the old hit targets active. | Startup sizing uses the window DPI. The proposed maximized bounds determine the work area. Caption hit tests use the current size and expose the maximize button to Windows Snap. |
| Rounded window | The custom frame did not request Windows 11 corner rounding. | The Desktop Window Manager rounds the restored window. The same outer frame contains the native flight and Live PixShell. |
| Live PixShell | The embedded browser could keep an outdated size after a failed update and miss a parent move at the same size. Startup could wait indefinitely. The title bar lost its sky when the website opened. Keyboard focus and orbital time did not resume smoothly. | Committed bounds track successful changes and the controller receives parent movement. Timeout and renderer exit surface a clear error. The paused native sky remains behind the title bar. Tab navigation moves between the caption and embedded page, and the native orbital clock pauses with flight. |
| Browser scaling | Fractional device scale could lose a pixel and a density-only display change could go unnoticed. | The app measures physical pixels, validates browser-reported measurements against the viewport, and checks for density changes while drawing. Render size reports the measured display, the last frame actually drawn, and the active presentation mode. |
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

The browser check covers startup, fractional-density resize, narrow touch layout, navigation, saved interface scale, saved render budgets, Standard canvas, 4K and 5120 × 1440 frame sizes, and direct Privacy and Community pages. It checks for uncaught page errors, invalid stored render budgets, and denied storage writes. Pass browser names after the release directory to select engines. The check serves the built release with its production security headers and deliberately breaks the engine download in a separate test.

Inspect the particle text at its displayed size. Read the primary navigation, Display settings, and guide text at the default scale and in the minimum window. Repeat at high display density and with a bright formation behind the labels. Check that letter strokes stay legible through the menu transitions and that individual particles remain visible at high density.

At 480 × 297, the 0.11.3 embedded view covered 41 px of the Keys button with the guide panel. The compact navigation leaves space between the guide and the Keys button. Interface scale changes keep the viewport rendering at 480 × 297. The 280 × 240 browser check at 150% covers both touch control gutters. Windows layout tests exercise every scale choice on viewports from 320 × 240 through 3840 × 2160 at Windows scaling up to 200%.

When reporting a problem, include the PixShell version from About, your browser or Windows build, and the frame values from Display. Include the interface scale, the page or flight control you were using, and the steps that reproduce the problem. Resolution and presentation diagnostics stay in the app.
