use photocraft_ui_egui::{FileDialogAnswer, FileDialogReply};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen(inline_js = r#"
export function chooseFiles(accept, multiple) {
    const dialog = document.getElementById("open-files");
    const input = dialog.querySelector("input");
    input.value = "";
    input.accept = accept;
    input.multiple = multiple;
    dialog.returnValue = "";
    dialog.showModal();

    return new Promise((resolve, reject) => {
        input.onchange = () => dialog.close("open");
        input.oncancel = () => dialog.close();
        dialog.addEventListener("close", () => {
            const files = dialog.returnValue === "open" ? Array.from(input.files) : [];
            input.value = "";
            resolve(files);
        }, {once: true});
        try {
            // WebKit needs a rendered file input. Keep it available for a direct click
            // if the browser requires a fresh user gesture to open its chooser.
            if (input.showPicker) input.showPicker();
            else input.click();
        } catch (error) {
            if (error.name !== "NotAllowedError" && error.name !== "SecurityError") {
                reject(error);
                dialog.close();
            }
        }
    });
}
"#)]
extern "C" {
    #[wasm_bindgen(catch, js_name = chooseFiles)]
    fn choose_files(accept: &str, multiple: bool) -> Result<js_sys::Promise, JsValue>;
}

pub fn open(accept: &str, multiple: bool, reply: FileDialogReply) {
    // Start the native chooser while handling Open. Only wait for the answer asynchronously.
    let selection = choose_files(accept, multiple);
    wasm_bindgen_futures::spawn_local(async move {
        let answer = match read_selection(selection).await {
            Ok(files) if files.is_empty() => None,
            Ok(files) => Some(FileDialogAnswer::ContentsMany(files)),
            Err(reason) => Some(FileDialogAnswer::Unavailable(reason)),
        };
        reply.send(answer);
    });
}

async fn read_selection(
    selection: Result<js_sys::Promise, JsValue>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let picker_error = |e| format!("Could not open the file chooser: {e:?}");
    let selected = JsFuture::from(selection.map_err(picker_error)?)
        .await
        .map_err(picker_error)?;
    let mut files = Vec::new();
    for entry in js_sys::Array::from(&selected) {
        let file: web_sys::File = entry.unchecked_into();
        let name = file.name();
        let buffer = JsFuture::from(file.array_buffer())
            .await
            .map_err(|e| format!("Could not read {name}: {e:?}"))?;
        files.push((name, js_sys::Uint8Array::new(&buffer).to_vec()));
    }
    Ok(files)
}
