use crate::account::{Result, agent};

pub(crate) fn bytes(address: &str, limit: u64) -> Result<Vec<u8>> {
    let url = url::Url::parse(address).map_err(|_| "Invalid Roblox asset address.")?;
    if url.scheme() != "https" || url.port_or_known_default() != Some(443)
        || !url.username().is_empty() || url.password().is_some()
        || !url.host_str().is_some_and(|host| host.ends_with(".rbxcdn.com")) {
        return Err("Refused an asset outside Roblox's HTTPS CDN.".into());
    }
    let started = std::time::Instant::now();
    let mut response = agent().get(url.as_str()).call().map_err(|_| "Could not download the Roblox asset.")?;
    crate::diagnostics::http("GET", address, response.status().as_u16(), started.elapsed());
    if !response.status().is_success() {
        return Err(format!("Asset download returned HTTP {}.", response.status().as_u16()));
    }
    response.body_mut().with_config().limit(limit).read_to_vec().map_err(|_| "Could not read the Roblox asset.".into())
}

pub(crate) fn image(address: &str) -> Result<egui::ColorImage> {
    let bytes = bytes(address, 16 * 1024 * 1024)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()
        .map_err(|_| "Unknown Roblox image format.")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().map_err(|_| "Could not decode the Roblox image.")?.into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}
