//! 内置品牌图标：窗口/任务栏图标与界面纹理共用同一份 `assets/icon.png`。

use eframe::egui;
use std::io::Cursor;

/// 编译时嵌入，运行时不依赖工作目录或发行包里的散落文件。
pub(super) const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

pub(super) struct IconBitmap {
    pub width: u32,
    pub height: u32,
    /// 非预乘 RGBA，每像素 4 字节。
    pub rgba: Vec<u8>,
}

/// 将 PNG 解码成 egui 可直接使用的非预乘 RGBA。
pub(super) fn decode_png(bytes: &[u8]) -> Result<IconBitmap, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("图标 PNG 头无效：{error}"))?;
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| "图标 PNG 尺寸过大".to_string())?;
    let mut buffer = vec![0u8; buffer_size];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("图标 PNG 解码失败：{error}"))?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!("图标位深不受支持：{:?}", info.bit_depth));
    }
    let pixels = &buffer[..info.buffer_size()];
    let pixel_count = (info.width as usize)
        .checked_mul(info.height as usize)
        .ok_or_else(|| "图标 PNG 尺寸溢出".to_string())?;
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(pixels),
        png::ColorType::Rgb => {
            for px in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in pixels.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &gray in pixels {
                rgba.extend_from_slice(&[gray, gray, gray, 255]);
            }
        }
        other => return Err(format!("图标颜色类型不受支持：{other:?}")),
    }
    if rgba.len() != pixel_count * 4 || info.width == 0 || info.height == 0 {
        return Err("图标 PNG 像素数据尺寸不一致".into());
    }
    Ok(IconBitmap {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// 窗口与任务栏使用的图标数据。
pub(super) fn window_icon() -> egui::IconData {
    let bitmap = decode_png(ICON_PNG).expect("内置 assets/icon.png 必须是有效 RGBA PNG");
    egui::IconData {
        rgba: bitmap.rgba,
        width: bitmap.width,
        height: bitmap.height,
    }
}

/// 顶栏标志与“关于与更新”使用的界面纹理。
pub(super) fn color_image() -> Result<egui::ColorImage, String> {
    let bitmap = decode_png(ICON_PNG)?;
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [bitmap.width as usize, bitmap.height as usize],
        &bitmap.rgba,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_brand_icon_decodes_from_png_asset() {
        let bitmap = decode_png(ICON_PNG).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (256, 256));
        assert_eq!(bitmap.rgba.len(), 256 * 256 * 4);
        let center = (128 * 256 + 128) * 4;
        // 中心为不透明白色/金色区域，四个圆角应保持透明。
        assert_eq!(bitmap.rgba[center + 3], 255);
        assert_eq!(bitmap.rgba[0..4], [0, 0, 0, 0]);
        assert_eq!(bitmap.rgba[(255 * 256 + 255) * 4 + 3], 0);
    }

    #[test]
    fn invalid_icon_bytes_are_reported_as_errors() {
        assert!(decode_png(b"not a png").is_err());
    }
}
