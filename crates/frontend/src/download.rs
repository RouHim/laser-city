//! Blob-Download im Browser (nur wasm32 lauffähig).
//!
//! Erzeugt aus einem String eine Datei, die über einen temporären
//! `a[download]`-Klick heruntergeladen wird.

use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

/// Lässt den Browser `content` als Datei `filename` herunterladen.
pub fn download_text_file(filename: &str, content: &str, mime_type: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "Kein Browser-Fenster verfügbar.".to_string())?;
    let document = window
        .document()
        .ok_or_else(|| "Kein Dokument verfügbar.".to_string())?;

    let options = BlobPropertyBag::new();
    options.set_type(mime_type);
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let blob = Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|error| format!("Download konnte nicht erstellt werden: {error:?}"))?;
    let url = Url::create_object_url_with_blob(&blob)
        .map_err(|error| format!("Download-URL konnte nicht erstellt werden: {error:?}"))?;

    let result = trigger_download(&document, &url, filename);

    // Object-URL unabhängig vom Ergebnis freigeben.
    let _ = Url::revoke_object_url(&url);
    result
}

fn trigger_download(document: &web_sys::Document, url: &str, filename: &str) -> Result<(), String> {
    let anchor = document
        .create_element("a")
        .map_err(|error| format!("Element konnte nicht erstellt werden: {error:?}"))?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|error| format!("Element ist kein Link: {error:?}"))?;
    anchor.set_href(url);
    anchor.set_download(filename);

    // Firefox benötigt den Link im Dokument, damit der Klick einen
    // Download auslöst; danach wird er wieder entfernt.
    let body = document
        .body()
        .ok_or_else(|| "Dokument ohne Body.".to_string())?;
    body.append_child(&anchor)
        .map_err(|error| format!("Link konnte nicht eingebunden werden: {error:?}"))?;
    anchor.click();
    anchor.remove();
    Ok(())
}
