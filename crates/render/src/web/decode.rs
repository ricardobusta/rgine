//! The decoder worker instantiates the player's already compiled Wasm module.
use super::*;
use rgine_runtime::DecodedMedia;

#[wasm_bindgen]
pub fn decoder_module() -> JsValue {
    wasm_bindgen::module()
}

#[wasm_bindgen]
pub fn decode_media(path: &str, bytes: &[u8]) -> Result<js_sys::Array, JsError> {
    let (digest, media) = DecodedMedia::decode(path, bytes).map_err(js_error)?;
    let data: JsValue = match media {
        DecodedMedia::Pixels(pixels) => js_sys::Uint8Array::from(&pixels[..]).into(),
        DecodedMedia::Vertices(vertices) => {
            js_sys::Float32Array::from(vertices.as_flattened()).into()
        }
    };
    Ok(js_sys::Array::of2(&digest.into(), &data))
}

pub(super) fn supply(project: &mut Project, batch: &js_sys::Map) -> Result<(), JsError> {
    for key in batch.keys() {
        let key = key.map_err(|_| JsError::new("invalid decoder key"))?;
        let path = key
            .as_string()
            .ok_or_else(|| JsError::new("expected a path"))?;
        let pair = batch
            .get(&key)
            .dyn_into::<js_sys::Array>()
            .map_err(|_| JsError::new("invalid decoder response"))?;
        let digest = pair
            .get(0)
            .as_string()
            .ok_or_else(|| JsError::new("missing source digest"))?;
        let data = pair.get(1);
        let media = if let Some(pixels) = data.dyn_ref::<js_sys::Uint8Array>() {
            DecodedMedia::Pixels(pixels.to_vec())
        } else if let Some(floats) = data.dyn_ref::<js_sys::Float32Array>() {
            if !floats.length().is_multiple_of(24) {
                return Err(JsError::new("incomplete decoded triangles"));
            }
            let mut vertices = vec![[0.; 8]; floats.length() as usize / 8];
            floats.copy_to(vertices.as_flattened_mut());
            DecodedMedia::Vertices(vertices)
        } else {
            return Err(JsError::new("unexpected decoder data"));
        };
        project
            .supply_decoded(&path, &digest, media)
            .map_err(js_error)?;
    }
    Ok(())
}
