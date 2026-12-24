//! Blob download in the browser (wasm32 only).
//!
//! Creates a file from a string or from bytes that is downloaded via a
//! temporary `a[download]` click.

use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, Document, HtmlAnchorElement, Url};

/// Lets the browser download `content` as the file `filename`.
pub fn download_text_file(filename: &str, content: &str, mime_type: &str) -> Result<(), String> {
    let options = BlobPropertyBag::new();
    options.set_type(mime_type);
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let blob = Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|error| format!("Download konnte nicht erstellt werden: {error:?}"))?;
    download_blob(filename, &blob)
}

/// Lets the browser download `content` as the binary file `filename`
/// (e.g. a ZIP archive like the .xs file).
pub fn download_binary_file(filename: &str, content: &[u8], mime_type: &str) -> Result<(), String> {
    let options = BlobPropertyBag::new();
    options.set_type(mime_type);
    let bytes = js_sys::Uint8Array::from(content);
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from(bytes));
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|error| format!("Download konnte nicht erstellt werden: {error:?}"))?;
    download_blob(filename, &blob)
}

/// Shared download flow for text and bytes: object URL from the blob,
/// temporary anchor click, revoke the URL afterwards.
fn download_blob(filename: &str, blob: &Blob) -> Result<(), String> {
    let document = browser_document()?;
    let url = Url::create_object_url_with_blob(blob)
        .map_err(|error| format!("Download-URL konnte nicht erstellt werden: {error:?}"))?;

    let result = trigger_download(&document, &url, filename);

    // Revoke the object URL regardless of the outcome.
    let _ = Url::revoke_object_url(&url);
    result
}

fn browser_document() -> Result<Document, String> {
    let window = web_sys::window().ok_or_else(|| "Kein Browser-Fenster verfügbar.".to_string())?;
    window
        .document()
        .ok_or_else(|| "Kein Dokument verfügbar.".to_string())
}

fn trigger_download(document: &Document, url: &str, filename: &str) -> Result<(), String> {
    let anchor = document
        .create_element("a")
        .map_err(|error| format!("Element konnte nicht erstellt werden: {error:?}"))?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|error| format!("Element ist kein Link: {error:?}"))?;
    anchor.set_href(url);
    anchor.set_download(filename);

    // Firefox needs the link in the document for the click to trigger a
    // download; it is removed again afterwards.
    let body = document
        .body()
        .ok_or_else(|| "Dokument ohne Body.".to_string())?;
    body.append_child(&anchor)
        .map_err(|error| format!("Link konnte nicht eingebunden werden: {error:?}"))?;
    anchor.click();
    anchor.remove();
    Ok(())
}
