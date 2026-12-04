use super::{
    DocId, PhotocraftApp, Value, actions, canvas, delete_layer_prompt, gpu_canvas, jobs_ui, json, mask_trash_prompt, notices, panel_docking, smart_svg_ui,
    state, transform_tool, type_transform, vector_ui,
};

impl PhotocraftApp {
    /// Run an engine command, reporting errors in the status bar.
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        if crate::menus::unsupported_command(id) { return Err(format!("Unsupported command: {id}")); }
        let params = if id == "select.findLayers" { crate::layer_filter_ui::find::params_for_run(self, params) } else { params };
        let library_change = matches!(id, "actions.clearAll" | "actions.reset" | "actions.replace" | "actions.undoLibrary");
        if library_change && let Err(error) = actions::library::idle(self, id) {
            self.ui.status = error.clone();
            self.ui.status_error = true;
            return Err(error);
        }
        if let Some(result) = delete_layer_prompt::intercept(self, id, &params) {
            return result;
        }
        if let Some(result) = mask_trash_prompt::intercept(self, id, &params) {
            return result;
        }
        // Automation input also gates every step a command runs on its behalf (`actions.play`).
        let gate = if self.automation_input && self.session.authorize.is_none() { self.services.automation_authorize } else { None };
        if gate.is_some() {
            self.session.authorize = gate;
        }
        let result = self.run_command(id, params);
        if gate.is_some() {
            self.session.authorize = None;
        }
        if library_change && result.is_ok() {
            actions::library_changed(self);
        }
        // An explicit channel target (⌘2, ⌘\, ⌘3…) decides what the Layers panel targets too:
        // ⌘2 after the mask was targeted goes back to the layer's pixels.
        if result.is_ok() && id.starts_with("channel.target") {
            if let Some(t) = self.session.active().map(|st| st.channel_view.target) {
                use photocraft_engine::channel_cmds::ChannelTarget;
                self.ui.mask_target = t == ChannelTarget::LayerMask;
                self.ui.vector_mask_target = t == ChannelTarget::VectorMask;
            }
            self.sync_mask_targets();
        }
        // Find Layers sets the Layers panel's Name filter however it runs: the menu, the shortcut,
        // `engine.execute` or an action step (#10884).
        if id == "select.findLayers"
            && let Ok(reply) = &result
        {
            crate::layer_filter_ui::find::apply(self, reply);
        }
        result
    }

    pub(crate) fn run_command(&mut self, id: &str, params: Value) -> Result<Value, String> {
        self.run_depth += 1;
        let r = self.run_command_at_depth(id, params);
        self.run_depth -= 1;
        r
    }

    fn run_command_at_depth(&mut self, id: &str, params: Value) -> Result<Value, String> {
        // Commands never see Apply Data Set's Preview: it is not the document (a Save would write
        // it). The dialog shows it again on the next frame.
        crate::panels::apply_data_set_ui::end_preview(self);
        if !vector_ui::cancel_stale(self) {
            return Err(self.ui.status.clone());
        }
        if matches!(id, "paint.setSymmetry" | "paint.symmetryFromPath" | "paint.symmetryDisable") {
            self.ui.symmetry_transform = None;
        }
        let clip_read = std::mem::take(&mut self.clip_read_for_paste);
        if self.automation_input
            && let Some(authorize) = self.services.automation_command.as_ref()
        {
            authorize(id, &params)?;
        }
        // A new layer while Free Transform is open applies the transform first, as Photoshop does
        // (#5667): History reads the transform (or Place Embedded), then New Layer. Only for a
        // command that can run; a transform refused or still being applied keeps the box open and
        // the command doesn't run.
        if photocraft_engine::PRECHECKED.contains(&id) && self.ui.transform.is_some() {
            // Bad params or a command that can't run leave the box as it is.
            self.session.precheck(id, &params).map_err(|e| e.to_string())?;
            transform_tool::commit(self);
            if transform_tool::committing(self).is_some() {
                // A click stays a click: it runs when the commit lands (#9974). Only a click in the
                // committing document, one at a time: a script, a control request or an action step
                // needs its answer now, and a click in another tab wasn't meant for this one.
                let committing_here = self.transform_preview.as_ref().is_some_and(|pv| self.session.active().is_some_and(|st| st.doc.id == pv.doc.id));
                let click = !self.automation_input && self.session.authorize.is_none() && self.run_depth == 1;
                if !click || !committing_here || self.after_transform_commit.is_some() {
                    return Err(tl!("Free Transform is still being applied; try again when it has finished.").into());
                }
                self.after_transform_commit = Some((id.to_string(), params));
                return Ok(Value::Null);
            }
            if self.ui.transform.is_some() {
                return Err(if self.ui.status.is_empty() { tl!("The transform couldn't be applied.").into() } else { self.ui.status.clone() });
            }
        }
        actions::suspended_guard(self, id)?;
        if let Some(result) = panel_docking::command(self, id, &params) {
            return result;
        }
        if let Some(result) = smart_svg_ui::intercept(self, id, &params) {
            return result;
        }
        // Document exports read committed pixels, not the pending Free Transform preview.
        // Check on execution (also dialog OK and automation), leaving Folder processing usable.
        if id == crate::dialogs::image_processor_ui::COMMAND
            && crate::dialogs::image_processor_ui::waits_for_transform(self, params.get("source").and_then(Value::as_str))
        {
            return Err(tl!("Commit or cancel the transform first").into());
        }
        if let Some(r) = transform_tool::intercept(self, id) {
            return r;
        }
        if let Some(r) = crate::crop_ui::intercept(self, id) {
            return r;
        }
        if id == "edit.undo" && actions::library::edit_undo_label(self).is_some() {
            return actions::library::undo(self);
        }
        let t0 = gpu_canvas::now_ms();
        // The OS clipboard is read only on an explicit paste, never in the background (privacy, CPU).
        if matches!(id, "edit.paste" | "edit.pasteSpecial.pasteInPlace" | "file.newFromClipboard") {
            let paste_as = if id == "edit.paste" {
                match params.get("as") {
                    None => None,
                    Some(value) => match value.as_str() {
                        Some(mode @ ("pixels" | "path" | "shape")) => Some(mode),
                        _ => return Err("`as` must be pixels, path or shape".into()),
                    },
                }
            } else {
                None
            };
            if let Some(mode) = paste_as {
                // Pixels can come from the bitmap when the SVG can't be read; vectors can't.
                let (imported, svg_error) = match self.import_os_svg_clipboard() {
                    Ok(imported) => (imported, None),
                    Err(error) if mode == "pixels" => (false, Some(error)),
                    Err(error) => return Err(error),
                };
                if mode == "pixels"
                    && !imported
                    && !clip_read
                    && let Err(error) = self.import_os_clipboard()
                {
                    return Err(svg_error.unwrap_or(error));
                }
                if let Some(error) = svg_error {
                    if self.session.clipboard.is_none() {
                        return Err(error);
                    }
                    self.ui.status.clear();
                    self.ui.status_error = false;
                }
            } else if !clip_read {
                self.import_os_clipboard()?;
            }
            if paste_as.is_none() && self.session.clipboard.is_none() && self.services.clipboard_get_image.is_some() {
                if self.services.clipboard_unreadable.as_ref().is_some_and(|unreadable| unreadable()) {
                    // The clipboard may well hold an image that can't be reached: say why.
                    notices::clipboard_unreadable(self);
                    return Ok(serde_json::json!({"pasted": false}));
                }
                // Enabled on the strength of the OS clipboard, which held no image: a quiet no-op.
                let message = "Nothing to paste: the clipboard holds no image";
                self.ui.status = tl!(message).into();
                self.ui.status_error = false;
                return Ok(serde_json::json!({"pasted": false}));
            }
        }
        let suppress_events = self.automation_input && self.session.prefs().script_events.enabled;
        if suppress_events {
            self.session.edit_prefs(|prefs| prefs.script_events.enabled = false);
        }
        // Long commands become background jobs when enabled (`jobs_ui`); the rest run inline.
        let params = self.with_mask_target(id, params);
        let r = if id == "actions.play" {
            actions::play(self, &params)
        } else if photocraft_engine::actions_cmds::shell_view_command(id) {
            actions::runner::run_view(self, id, params)
        } else {
            jobs_ui::run(self, id, params)
        }.map_err(photocraft_engine::error::editor_diagnostic);
        self.sync_command_side_effects(id, &r);
        self.perf.last_command = id.to_string();
        self.perf.command_ms = gpu_canvas::now_ms() - t0;
        if self.run_depth == 1 {
            self.perf.stage.command(id, self.perf.command_ms);
        }
        match &r {
            Ok(_) => {
                if self.ui.status_error {
                    self.ui.status.clear();
                    self.ui.status_error = false;
                }
                self.sync_views();
                let removed = self.session.take_samplers_removed();
                if removed > 0 && !self.ui.status_error {
                    // A canvas-size change (crop, Canvas Size, Image Size, rotation) dropped Color
                    // Sampler points that fell outside the new canvas (#1046).
                    self.ui.status = crate::i18n::trn(crate::i18n::current(), removed as u64, "{n} sample point removed", "{n} sample points removed");
                    self.ui.status_error = false;
                }
            }
            Err(e) => {
                if id == "file.scripts.imageProcessor" && e == "No supported source files could be opened." {
                    crate::dialogs::alerts::alert(self, e.clone());
                }
                self.ui.status = refusal_status(e);
                self.ui.status_error = true;
                // The reference application refuses a locked type layer (#14499) and a missing
                // replacement file (#14500) with an alert; the alert names no layer or file.
                let alert = [photocraft_engine::DATA_SET_LAYER_LOCKED, photocraft_engine::DATA_SET_FILE_MISSING]
                    .into_iter()
                    .find(|a| e == *a || e.strip_prefix(a).is_some_and(|rest| rest.starts_with(" (")));
                if id == "image.applyDataSet"
                    && let Some(alert) = alert
                {
                    let _ = crate::dialogs::alerts::alert(self, tl!(alert));
                }
            }
        }
        if suppress_events {
            self.session.edit_prefs(|prefs| prefs.script_events.enabled = true);
        }
        r
    }

    /// Keep one view per document, in tab order: a view and its windows stay with their document
    /// when tabs move (`document.move`) or close.
    /// Selects the newly attached type path on composite channel target so the path becomes immediately editable.
    fn select_attached_type_path(&mut self, command: &str, result: &Result<Value, String>) {
        if command != "type.attachToPath" {
            return;
        }
        let attached = result.as_ref().ok().and_then(|value| value.get("layer")).and_then(Value::as_u64);
        let active = self.session.active().and_then(|state| state.active_layer).map(|layer| layer.0);
        if attached.is_some() && attached == active {
            // New path text becomes the editable target; its source work path stays intact.
            let _ = self.session.execute("channel.target.composite", json!({}));
            self.ui.selected_path = Some("layer".into());
            self.ui.vector_mask_target = false;
            self.ui.mask_target = false;
        }
    }

    /// Updates secondary UI state following command execution.
    fn sync_command_side_effects(&mut self, id: &str, result: &Result<Value, String>) {
        if result.is_ok() && (id.starts_with("layer.newAdjustmentLayer.") || id.starts_with("layer.newFillLayer.")) {
            // PixelPlacer edits the layer's contents. Imported masks still composite and save.
            self.ui.mask_target = false;
            self.ui.vector_mask_target = false;
            // Keep Properties on the new layer contents, as on main (#3369).
            self.ui.properties_layer = self.session.active().and_then(|st| st.active_layer).map(|l| l.0);
            // Properties comes to the front, shown and expanded, so the new layer's settings can
            // be edited at once, as in Photoshop (#4028). The layer is made whatever happens here.
            let _ = panel_docking::show_panel(self, "properties", Some(true));
        }
        // Making a new selection reveals its outline after View > Extras was hidden (#5597).
        // These interactive selection commands complete inline; a failed command, deselection,
        // or painting inside an existing selection must leave the user's view choice alone.
        if result.as_ref().is_ok_and(|v| v.get("changed") != Some(&Value::Bool(false)) && v.get("pending") != Some(&Value::Bool(true)))
            && matches!(
                id,
                "select.rect"
                    | "select.lasso"
                    | "select.magneticLasso"
                    | "select.magicWand"
                    | "select.quick"
                    | "select.object"
                    | "select.loadSelection"
                    | "select.loadLuminosity"
                    | "path.toSelection"
                    | "path.addToSelection"
                    | "path.subtractFromSelection"
                    | "path.intersectWithSelection"
            )
            && self.session.active().is_some_and(|st| st.doc.selection.is_some())
        {
            self.ui.view.extras = true;
        }
        self.select_attached_type_path(id, result);
        if result.is_ok() && id == "select.toWorkPath" {
            // Make Work Path selects the new work path in the Paths panel, as in Photoshop.
            self.ui.selected_path = Some("work".into());
        }
        if result.is_ok() && matches!(id, "edit.copy" | "edit.cut" | "edit.copyMerged") {
            self.clip_external = false;
            self.export_os_clipboard();
        }
    }

    /// Reconciles canvas view state with open documents in the session.
    pub fn sync_views(&mut self) {
        // The Paths panel selection and canvas context menu belong to the active document.
        // Ordinary edits replace the snapshot and advance its revision; a replaced snapshot
        // without a newer revision is a reopened document, even with the same ID.
        let document = self.session.active().map(|st| (st.doc.id, st.revision, std::sync::Arc::downgrade(&st.doc)));
        // Crop's Fill goes back to its default entry when another document that was already open
        // becomes active (a tab switch, or closing the active one), as in the reference
        // application. A new or opened document isn't in `view_docs` yet, so it keeps the setting,
        // as do tool switches, commits and cancels, which leave the active document alone (#10894).
        if let (Some((id, ..)), Some((old_id, ..))) = (&document, &self.path_document)
            && id != old_id
            && self.view_docs.contains(id)
        {
            self.ui.tool_options.crop.fill = craft::draw::ui::crop::CropFill::Background;
        }
        let same_document = match (&self.path_document, &document) {
            (Some((old_id, old_revision, old_source)), Some((id, revision, source))) => old_id == id && (revision > old_revision || old_source.ptr_eq(source)),
            (None, None) => true,
            _ => false,
        };
        if !same_document {
            self.ui.selected_path = None;
            self.ui.canvas_tool_menu = None;
        }
        self.path_document = document;
        vector_ui::cancel_stale_pen(self);
        crate::direct_select::cancel_stale(self);
        type_transform::cancel_stale(self);
        crate::cam_transform::cancel_stale(self);
        crate::distort_ui::cancel_stale(self);
        // A pen path under construction belongs to the document it was started on too.
        vector_ui::cancel_stale(self);
        let ids: Vec<DocId> = self.session.documents().iter().map(|d| d.doc.id).collect();
        // Where the document of view `i` is now. Views not tracked yet keep their index.
        let now = |i: usize| match self.view_docs.get(i) {
            Some(id) => ids.iter().position(|d| d == id),
            None => (i < ids.len()).then_some(i),
        };
        let mut views: Vec<Option<state::View>> = ids.iter().map(|_| None).collect();
        for (i, v) in std::mem::take(&mut self.ui.views).into_iter().enumerate() {
            if let Some(slot) = now(i).and_then(|to| views.get_mut(to)) {
                *slot = Some(v);
            }
        }
        self.ui.views = views.into_iter().map(Option::unwrap_or_default).collect();
        canvas::document_windows::sync_documents(self, &ids);
        self.canvases.retain(|(doc, _), _| ids.contains(doc));
        self.raster_logs.retain(|(doc, _), _| ids.contains(doc));
        self.navigator_textures.retain(|doc, _| ids.contains(doc));
        // Closing a document cancels its page work; its GPU pages go with `retain_gpu_documents`.
        self.streams.retain(|doc, _| ids.contains(doc));
        // A parameter dialog holds a target in a document that has left the session: it closes with it.
        let closed: Vec<DocId> = self.view_docs.iter().filter(|d| !ids.contains(d)).cloned().collect();
        if !closed.is_empty() {
            let ctx = self.ctx().clone();
            crate::dialogs::cancel_for_closed(self, &ctx, &closed);
        }
        self.view_docs = ids;
        self.sync_mask_targets();
        // With no document left, no canvas paints the Levels clipping display to drop its cache.
        if self.session.documents().is_empty() {
            self.levels_clipping = None;
        }
        // Commands may close and reopen a preserved-ID document before the next repaint.
        canvas::retain_gpu_documents(self);
    }
}

/// The status line of a failed command run: the refusal in the interface language (see [`translated_refusal`], which
/// leaves out the engine's wrapper), and any other error as the engine gave it.
pub(crate) fn refusal_status(error: &str) -> String {
    translated_refusal(error).unwrap_or_else(|| error.to_string())
}

/// `before` (the text ahead of a refusal) without the engine's "command `id` is not available right now: " wrapper
/// that directly precedes the refusal: the status names the reason, not the command id, and the wrapper is English.
/// Outer text such as "action `X` step N failed: " stays.
fn without_wrapper(before: &str) -> &str {
    before.strip_suffix("` is not available right now: ").and_then(|head| head.rfind("command `")).and_then(|at| before.get(..at)).unwrap_or(before)
}

/// The engine refusal in `error` that the status bar shows in the interface language: Brightness/
/// Contrast's hidden and empty layer alerts (#14359) and Global Light's Background-only reason (#14681),
/// alone or at the end of a longer message after a `: ` (a greyed command's reason, a failed action
/// step, a batch's first failure). What comes before the refusal is kept as it was, except the engine's
/// "command `id` is not available right now: " wrapper; only the refusal is translated. The command's own error keeps the English text for automation. Global Light's reason
/// is spelled out so `cargo xtask i18n-coverage` lists it; the Brightness/Contrast alerts are the engine's
/// constants and are looked up as they are.
pub(crate) fn translated_refusal(error: &str) -> Option<String> {
    use photocraft_engine::adjust_cmds::{BRIGHTNESS_CONTRAST_EMPTY, BRIGHTNESS_CONTRAST_UNAVAILABLE};
    use photocraft_engine::layer_menu_cmds::GLOBAL_LIGHT_BACKGROUND_ONLY;
    let reason = error.rsplit_once(": ").map_or(error, |(_, reason)| reason);
    let text = match reason {
        BRIGHTNESS_CONTRAST_UNAVAILABLE | BRIGHTNESS_CONTRAST_EMPTY => tl!(reason),
        GLOBAL_LIGHT_BACKGROUND_ONLY => tl!("the document has only the Background layer"),
        // Some paint and vector commands use the document format's name for text layers.
        "active layer is a Type layer, not a pixel layer" => tl!("This operation requires a pixel layer. The active layer contains editable text."),
        "active layer is a Type layer without a mask" => tl!("The active text layer has no mask."),
        "select a type layer" | "the active layer is not a type layer" => tl!("Select a text layer."),
        "no type layer to apply the style to" => tl!("Select a text layer to apply the style."),
        _ => return None,
    };
    let before = &error[..error.len() - reason.len()];
    Some(format!("{}{text}", without_wrapper(before)))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod image_processor_empty_source_tests {
    use super::*;

    #[test]
    fn confirming_image_processor_with_no_source_replaces_the_form_with_an_alert() {
        let input = tempfile::tempdir().unwrap();
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        let ctx = app.ctx().clone();
        crate::menus::invoke(&mut app, &ctx, "file.scripts.imageProcessor", json!({})).unwrap();
        let id = app.framework.dialogs.stack().top().unwrap();
        let output = input.path().join("processed");
        app.framework.dialogs.set_json_field(&ctx, id, "input", json!(input.path())).unwrap();
        app.framework.dialogs.set_json_field(&ctx, id, "output", json!(output)).unwrap();

        crate::dialogs::confirm(&mut app, &ctx, id).unwrap();
        assert!(app.framework.dialogs.get_dyn(id).is_none());
        assert_eq!(crate::dialogs::alerts::alerts(&app).len(), 1);
        assert_eq!(app.ui.status, "No supported source files could be opened.");
        assert!(!output.exists());
    }
}
