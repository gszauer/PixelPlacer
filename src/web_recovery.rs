//! The browser stores the same editable documents as the desktop. The old IndexedDB
//! store is reused so recovery also finds checkpoints made before the engine migration.
use eframe::egui;
use photocraft_ui_egui::{Recoverable, Services};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
let database;
function openStore() {
    if (!database) database = new Promise((resolve, reject) => {
        const request = indexedDB.open('PixelPlacer', 1);
        request.onupgradeneeded = () => request.result.createObjectStore('recovery');
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
    });
    return database;
}
export async function listRecovery() {
    const db = await openStore();
    return new Promise((resolve, reject) => {
        const tx = db.transaction('recovery');
        const cursor = tx.objectStore('recovery').openCursor();
        const rows = [];
        cursor.onsuccess = () => {
            const c = cursor.result;
            if (c) { rows.push([String(c.key), c.value]); c.continue(); }
        };
        tx.oncomplete = () => resolve(rows);
        tx.onerror = () => reject(tx.error);
    });
}
export async function writeRecovery(key, value) {
    const db = await openStore();
    return new Promise((resolve, reject) => {
        const tx = db.transaction('recovery', 'readwrite');
        const store = tx.objectStore('recovery');
        if (value == null) store.delete(key);
        else store.put(value, key);
        tx.oncomplete = resolve;
        tx.onabort = tx.onerror = () => reject(tx.error);
    });
}
"#)]
extern "C" {
    #[wasm_bindgen(catch, js_name = listRecovery)]
    async fn list() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = writeRecovery)]
    async fn write(key: String, value: JsValue) -> Result<JsValue, JsValue>;
}

pub async fn read() -> Vec<Recoverable> {
    let Ok(value) = list().await else {
        return Vec::new();
    };
    js_sys::Array::from(&value)
        .iter()
        .filter_map(|row| {
            let row = js_sys::Array::from(&row);
            let key = row.get(0).as_string()?;
            let bytes = js_sys::Uint8Array::new(&row.get(1)).to_vec();
            Some(Recoverable {
                key,
                name: "Recovered document".into(),
                path: None,
                load: Box::new(move || {
                    crate::engine_project::load("Recovered.pp", &bytes, &Default::default())
                        .map(|r| r.0)
                }),
            })
        })
        .collect()
}

pub fn services(ctx: &egui::Context, recovered: Vec<Recoverable>) -> Services {
    let mut recovered = Some(recovered);
    let prefix = format!("{}-{}", js_sys::Date::now(), js_sys::Math::random());
    let keys = Rc::new(RefCell::new(HashMap::<u64, String>::new()));
    let done = Rc::new(RefCell::new(Vec::new()));
    let capture = keys.clone();
    let discard = keys.clone();
    let finished = done.clone();
    let ctx = ctx.clone();
    Services {
        recover: Some(Box::new(move || recovered.take().unwrap_or_default())),
        adopt_autosave: Some(Box::new(move |id, key| {
            keys.borrow_mut().insert(id, key.to_owned());
        })),
        autosave: Some(Box::new(move |doc, rev, _| {
            let id = doc.id.0;
            let key = capture
                .borrow_mut()
                .entry(id)
                .or_insert_with(|| format!("{prefix}-{id}"))
                .clone();
            let (bytes, _) = crate::engine_project::save(doc, "recovery.pp", &Default::default())?;
            let value = js_sys::Uint8Array::from(bytes.as_slice());
            let done = done.clone();
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let result = write(key, value.into())
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("{e:?}"));
                done.borrow_mut().push((id, rev, result));
                ctx.request_repaint();
            });
            Ok(())
        })),
        autosave_results: Some(Box::new(move || {
            std::mem::take(&mut *finished.borrow_mut())
        })),
        discard_autosave: Some(Box::new(move |id| {
            if let Some(key) = discard.borrow_mut().remove(&id) {
                wasm_bindgen_futures::spawn_local(async move {
                    let _ = write(key, JsValue::NULL).await;
                });
            }
        })),
        ..Default::default()
    }
}
