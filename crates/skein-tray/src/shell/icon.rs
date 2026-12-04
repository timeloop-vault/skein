//! The tray icon: the app's 32x32 PNG, embedded and decoded to RGBA.

use tray_icon::Icon;

const PNG: &[u8] = include_bytes!("../../../../app/src-tauri/icons/32x32.png");

/// Decodes the embedded icon.
pub fn load() -> Result<Icon, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(PNG));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader
        .output_buffer_size()
        .ok_or("icon too large to decode")?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        other => return Err(format!("unsupported icon colour type {other:?}")),
    };
    Icon::from_rgba(rgba, info.width, info.height).map_err(|e| e.to_string())
}
