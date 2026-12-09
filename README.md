# PixelPlacer

PixelPlacer is a layered raster editor for desktop and browser. Paint and retouch images, edit text and shapes on their own layers, and arrange multiple documents side by side.

## Run

Use `cargo run --locked --release` on the desktop. To open files at startup, pass their paths after `--`. On macOS, `./packaging/macos.sh` builds the application bundle at `build/PixelPlacer.app`.

Use `trunk serve --release` for a local browser session. To produce a static site, use `trunk build --release --dist build/web --public-url ./`.

## Building from a checkout

With the Rust toolchain in `rust-toolchain.toml` and the platform build tools installed, run `cargo build --release --locked`. Cargo downloads the versions pinned in `Cargo.lock` to its local cache on first use. To prepare for offline builds, run `cargo fetch --locked` once, then build with `cargo build --release --frozen`. The browser build also requires Trunk and its WebAssembly tools.

PixelPlacer’s customized editor and UI crates live under `vendor/` alongside their shared assets. Edit those copies directly. To customize another dependency, copy its pinned source into `vendor/` and point Cargo to it, following the local path overrides in [Cargo.toml](Cargo.toml).

Release builds optimize the editor for size and its painting, compositing, and pixel-processing libraries for speed. Link-time optimization runs across libraries. Desktop builds retain panic unwinding so a failed background operation or GPU initialization can recover.

## Linux

PixelPlacer runs on Wayland, or X11 where there is no Wayland compositor, on amd64 and arm64. It is tested on Debian 13.

**Dependencies.** Building needs a C compiler, `pkg-config` and the fontconfig headers: on Debian, `sudo apt-get install build-essential pkg-config libfontconfig-dev`. At run time the app loads `libfontconfig1`, `libwayland-client0` and `libxkbcommon0`, and draws through Vulkan (`libvulkan1` and a driver such as `mesa-vulkan-drivers`), or through OpenGL ES with `libegl1` where Vulkan is missing. Under X11 it also loads `libx11-6`, `libxcursor1`, `libxi6` and `libxrandr2`. The Open and Save dialogs come from the desktop's file chooser portal (`xdg-desktop-portal` with a backend such as `xdg-desktop-portal-gtk`).

**Build.** Run `cargo build --release --locked`; the program is `target/release/pixelplacer`. The release link optimizes across all libraries at once and needs about 30 GB of memory and swap together (measured on arm64). To check the other architecture without building it, add its target with `rustup target add x86_64-unknown-linux-gnu` (or `aarch64-unknown-linux-gnu`), install that architecture's C compiler (`gcc-x86-64-linux-gnu` or `gcc-aarch64-linux-gnu`), and run `CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc PKG_CONFIG_ALLOW_CROSS=1 cargo check --locked --target x86_64-unknown-linux-gnu`.

**Install.** `packaging/linux.sh [PREFIX]` builds the release program and stages an install tree under `PREFIX` (default `/usr/local`), inside `DESTDIR` when it is set. Set `PIXELPLACER_NO_BUILD=1` to stage a program you already built. It installs:

- `bin/pixelplacer`
- `share/applications/org.pixelplacer.editor.desktop`, the desktop entry. Its name matches the Wayland app id and the X11 window class, `org.pixelplacer.editor`.
- `share/icons/hicolor/<size>/apps/org.pixelplacer.editor.png` at 16, 32, 48, 64, 128, 256 and 512 pixels, resampled from the 1024 × 1024 art in `packaging/PixelPlacer.icns`.
- `share/mime/packages/org.pixelplacer.editor.xml`, the project types.
- `share/licenses/pixelplacer/`, the third-party notices.

After installing into a system prefix, run `update-mime-database PREFIX/share/mime`, `update-desktop-database PREFIX/share/applications` and `gtk-update-icon-cache PREFIX/share/icons/hicolor` unless the desktop does it.

**File types.** The desktop entry opens PixelPlacer projects (`application/x-pixelplacer-project`, `*.pp`), PhotoCraft projects (`application/vnd.photocraft+zip`, `*.pcraft`), Photoshop documents (`image/vnd.adobe.photoshop`), and PNG, JPEG, GIF, BMP and TGA images. Radiance HDR files open from File › Open; shared-mime-info has no type for them. The MIME file defines the two project types. A project is recognized by its `.pp` extension, or by its `1PPS` signature when the name lacks one. PhotoCraft defines `.pcraft` too; the definition is repeated so those files open when PhotoCraft isn't installed. The image types come with shared-mime-info.

**Menu bar.** Where the desktop has a global menu bar, PixelPlacer's menus appear there. The menus are exported over the session bus as `com.canonical.dbusmenu` at `/MenuBar`, and the window is registered with `com.canonical.AppMenu.Registrar` under the process id. While a registrar has the window, the menus leave the title bar. They return when the registrar goes away, and PixelPlacer registers again when a registrar starts. Choosing an item runs the same command as the in-window menu, and keyboard shortcuts stay with the window. Set `MOONUI_GLOBAL_MENU=0` to turn the export off, or `MOONUI_GLOBAL_MENU=1` to hide the in-window menus even before a registrar appears.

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
