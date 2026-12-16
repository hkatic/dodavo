//! The icon of the program as a drawing, for the panel of a desktop that
//! finds no icon by its name (a copy that was built and not installed). It
//! draws what `linux/icons/com.hrvojekatic.dodavo.svg` shows.

use std::f64::consts::{FRAC_PI_2, PI};

use gtk::cairo;

/// The sizes that panels ask for.
pub const SIZES: [i32; 6] = [16, 22, 24, 32, 48, 64];

/// The icon at `size` pixels: four bytes a pixel, alpha first, the colours
/// not multiplied by it, which is what a status icon is sent as.
pub fn argb(size: i32) -> Option<Vec<u8>> {
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).ok()?;
    {
        let context = cairo::Context::new(&surface).ok()?;
        let scale = f64::from(size) / 128.0;
        context.scale(scale, scale);

        let (edge, side, radius) = (12.5, 103.0, 23.0);
        let (near, far) = (edge + radius, edge + side - radius);
        context.new_sub_path();
        context.arc(far, near, radius, -FRAC_PI_2, 0.0);
        context.arc(far, far, radius, 0.0, FRAC_PI_2);
        context.arc(near, far, radius, FRAC_PI_2, PI);
        context.arc(near, near, radius, PI, 3.0 * FRAC_PI_2);
        context.close_path();
        let blue = cairo::LinearGradient::new(0.0, edge, 0.0, edge + side);
        blue.add_color_stop_rgb(0.0, 0.145, 0.455, 0.890);
        blue.add_color_stop_rgb(1.0, 0.235, 0.600, 0.980);
        context.set_source(&blue).ok()?;
        context.fill().ok()?;

        let arrow = [
            (29.0, 53.0),
            (65.0, 53.0),
            (65.0, 33.5),
            (100.75, 64.0),
            (65.0, 94.5),
            (65.0, 75.0),
            (29.0, 75.0),
        ];
        context.move_to(arrow[0].0, arrow[0].1);
        for (x, y) in &arrow[1..] {
            context.line_to(*x, *y);
        }
        context.close_path();
        context.set_source_rgb(1.0, 1.0, 1.0);
        context.fill().ok()?;
    }
    surface.flush();
    let stride = usize::try_from(surface.stride()).ok()?;
    let width = usize::try_from(size).ok()?;
    let data = surface.data().ok()?;
    let mut pixels = Vec::with_capacity(width * width * 4);
    for row in 0..width {
        for pixel in data[row * stride..][..width * 4].chunks_exact(4) {
            let value = u32::from_ne_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
            let alpha = value >> 24;
            // Cairo keeps the colours multiplied by the alpha.
            let plain = |colour: u32| match alpha {
                0 => 0,
                _ => ((colour * 255 + alpha / 2) / alpha).min(255) as u8,
            };
            pixels.extend([
                alpha as u8,
                plain((value >> 16) & 0xff),
                plain((value >> 8) & 0xff),
                plain(value & 0xff),
            ]);
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_a_white_arrow_on_blue() {
        for size in SIZES {
            let pixels = argb(size).expect("the icon is drawn");
            let width = size as usize;
            assert_eq!(pixels.len(), width * width * 4);
            let at = |x: usize, y: usize| &pixels[(y * width + x) * 4..][..4];
            // Nothing in the corner, the arrow in the middle, blue above it.
            assert_eq!(at(0, 0)[0], 0, "{size}");
            assert_eq!(at(width / 2, width / 2), [255, 255, 255, 255], "{size}");
            let above = at(width / 2, width / 5);
            assert_eq!(above[0], 255, "{size}");
            assert!(above[3] > above[1] && above[3] > 200, "{size}: {above:?}");
        }
    }
}
