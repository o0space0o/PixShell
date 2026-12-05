# PixShell web engine

The browser worker loads a dependency-free WebAssembly build of the production camera, stellar and galaxy projection, volume materials, and software rasterizer. The browser builds the same spatial catalog on demand in a bounded cache. The worker keeps projection and rendering off the browser's main interface thread.

Build from the PixShell root with Rust and the `wasm32-unknown-unknown` target installed.

~~~powershell
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path Web/Engine/Cargo.toml
node "Web/Engine/Check engine.mjs"
~~~

The output is `Web/Engine/target/wasm32-unknown-unknown/release/pixshell_web.wasm`. The worker passes two halves of a seed and receives opaque RGBA frames encoded directly by the renderer. Frame dimensions have a maximum of 5120 pixels per axis and 8,294,400 pixels in total. The worker rereads the frame pointer and memory buffer after each successful draw because memory may grow during rendering.

The draw call accepts up to one second of active frame time. It integrates the whole time in steps of at most 1/120 second before rendering. The page resets the timing baseline after returning from the background and submits one frame request at a time. The worker either presents on an offscreen canvas or transfers a frame buffer back to the page for Standard canvas.

The checks cover the ABI, opaque frame layout, resolution bounds, deterministic reseeding, manual takeover, camera rotation, full time integration, and journey speed. The timed sample includes projection and software rendering on the host running Node.
