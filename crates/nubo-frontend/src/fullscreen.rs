//! Whether the system can make the app's window fill the screen. A desktop
//! window always can; a web page can only where the browser offers it, which
//! Safari on an iPhone does for videos alone. Asking there anyway throws a
//! JavaScript exception through the app's event loop, which stops the app.

/// Whether the window can go fullscreen.
#[cfg(not(all(feature = "web", not(feature = "desktop"))))]
pub fn is_available() -> bool {
    true
}

/// Whether the browser lets the page go fullscreen, under the standard names
/// or the ones older versions of Safari use. Both the function and the
/// browser's word that it may be used have to be there: a page inside
/// another one can have the function without the permission.
#[cfg(all(feature = "web", not(feature = "desktop")))]
pub fn is_available() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return false;
        };
        let Some(page) = document.document_element() else {
            return false;
        };
        has(&page, ["requestFullscreen", "webkitRequestFullscreen"])
            && has(&document, ["fullscreenEnabled", "webkitFullscreenEnabled"])
    });
    *AVAILABLE
}

/// Whether `object` has something other than `false` or nothing under one of
/// `names`.
#[cfg(all(feature = "web", not(feature = "desktop")))]
fn has(object: &wasm_bindgen::JsValue, names: [&str; 2]) -> bool {
    names
        .into_iter()
        .any(|name| js_sys::Reflect::get(object, &name.into()).is_ok_and(|value| value.is_truthy()))
}
