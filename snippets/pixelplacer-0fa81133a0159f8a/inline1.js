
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
