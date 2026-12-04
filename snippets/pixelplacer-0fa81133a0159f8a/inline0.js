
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
