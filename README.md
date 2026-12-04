# PixelPlacer

PixelPlacer is a layered raster editor for desktop and browser. Paint and retouch images, edit text and shapes on their own layers, and arrange multiple documents side by side.

## Run

Use `cargo run --locked --release` on the desktop. To open files at startup, pass their paths after `--`. On macOS, `./packaging/macos.sh` builds the application bundle at `build/PixelPlacer.app`.

Use `trunk serve --release` for a local browser session. To produce a static site, use `trunk build --release --dist build/web --public-url ./`.

## Building from a checkout

With the Rust toolchain in `rust-toolchain.toml` and the platform build tools installed, run `cargo build --release --locked`. Cargo downloads the versions pinned in `Cargo.lock` to its local cache on first use. To prepare for offline builds, run `cargo fetch --locked` once, then build with `cargo build --release --frozen`. The browser build also requires Trunk and its WebAssembly tools.

PixelPlacer’s customized editor and UI crates live under `vendor/` alongside their shared assets. Edit those copies directly. To customize another dependency, copy its pinned source into `vendor/` and point Cargo to it, following the local path overrides in [Cargo.toml](Cargo.toml).

Release builds optimize the editor for size and its painting, compositing, and pixel-processing libraries for speed. Link-time optimization runs across libraries. Desktop builds retain panic unwinding so a failed background operation or GPU initialization can recover.

## Workspace

The toolbar stays on the left. Drag its right edge to switch between one, two, or three columns. Right-click a grouped tool to choose a variant. The options above the canvas follow the selected tool.

Navigator, History/Properties, and Layers occupy the right dock in that order. Drag a panel tab onto a highlighted edge to dock it on that side. Drop it in the center of another panel to group their tabs, or in the center of the document workspace to float it.

Documents stay in the central workspace. Drag a document tab to a pane edge to split it, or to the center of another document pane to join its tabs. Drag the divider to resize the panes. Use the tabs to switch documents and the Window menu to reopen panels. Brushes opens as a floating panel by default. Each document has its own selection and undo history.

With an active selection, choose **Select › Expand…** or **Select › Contract…** and enter a distance in pixels. Both edits appear in History.

The Layers footer provides styles, adjustments, editable text, new layers, duplication, and deletion. New adjustment and fill layers leave the selection active. Existing layer masks in imported documents retain their appearance and are preserved in project saves. Double-click a text layer’s thumbnail to edit its text. Drag either end of a live gradient to change it. The shape tools create editable lines, rectangles, and ellipses.

## Files

Save as a PixelPlacer project (`.pp`, revision 4) to keep layers, editable text, effects, and the active selection. Undo history lasts for the editing session. You can also open and save layered PSD files or export an image as PNG or JPEG.

Revisions 1, 2, and 3 open as editable conversions. Save initially suggests a new name ending in `-converted.pp`. Keep the original file for use with earlier PixelPlacer builds. Imported text retains its font data and cached appearance. Raster transforms are applied during import, including to pixels beyond the canvas. Highlights/shadows and certain tinted black-and-white adjustments use a sampled color lookup and can render slightly differently.

The desktop app stores recovery checkpoints in PixelPlacer’s settings directory. Earlier desktop recovery files are numbered `.pp` projects in the `Recovery` folder under PixelPlacer’s application data. Open them with **File › Open**. The browser uses the site's IndexedDB store for recovery. Edits stay marked unsaved after a browser download because the browser cannot confirm that the file reached disk.

## Tests

Run `cargo test --locked` to check canvas input, gradient handles, keyboard shortcuts, multi-document editing, project saves, and legacy conversion. The selection tests also compare rendered pixels with reference images.

To check the canvas shader with a browser’s WebGPU compiler, run `python3 -m http.server --bind 127.0.0.1` from the repository root and open `http://127.0.0.1:8000/tests/webgpu-canvas.html`.

Third-party notices are included in the [licenses directory](licenses/).
