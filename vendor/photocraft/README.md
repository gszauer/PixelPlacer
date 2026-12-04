# PhotoCraft source

The UI and engine-core crates, assets, and contributor credits come from PhotoCraft commit `4c8b12c5f`. The original MIT and Apache licenses are included. Cargo uses matching upstream engine, document, raster, and format crates. This directory is a source dependency of the root app and can be built without the reference checkout.

The local engine-core registry excludes mask authoring. Its layer constructors keep selections active, and opening a project saved in Quick Mask mode restores the selection.

PixelPlacer's UI changes live alongside the components they customize. The panel registry defines the dock. The toolbar defines its tool groups. The menu model controls both the native and in-window menus. The file services recognize PixelPlacer's layered project extension. The browser autosave timer uses Craft's timer implementation with a browser-supported monotonic clock.
