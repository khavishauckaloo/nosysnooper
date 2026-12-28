//! Whether the lens can still see. A covered camera gives a picture with almost
//! no detail, or a black one. Nothing is recognised and nothing is kept.

const COLUMNS: usize = 64;
const ROWS: usize = 48;

#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Mean light, 0 to 255.
    pub light: f32,
    /// Mean difference between neighbouring areas. Edges raise it.
    pub detail: f32,
}

impl View {
    /// Reads a JPEG picture. `None` if it cannot be read.
    pub fn of(jpg: &[u8]) -> Option<Self> {
        let mut decoder = jpeg_decoder::Decoder::new(jpg);
        let pixels = decoder.decode().ok()?;
        let info = decoder.info()?;
        let (w, h) = (usize::from(info.width), usize::from(info.height));
        let step = match info.pixel_format {
            jpeg_decoder::PixelFormat::L8 => 1,
            jpeg_decoder::PixelFormat::RGB24 => 3,
            _ => return None,
        };
        if w < COLUMNS || h < ROWS || pixels.len() < w * h * step {
            return None;
        }
        // Averaged over areas, so that sensor noise in the dark is not detail.
        let mut sum = vec![0f32; COLUMNS * ROWS];
        let mut count = vec![0f32; COLUMNS * ROWS];
        for y in 0..h {
            for x in 0..w {
                let p = &pixels[(y * w + x) * step..];
                let light = if step == 1 { f32::from(p[0]) } else { 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]) };
                let cell = y * ROWS / h * COLUMNS + x * COLUMNS / w;
                sum[cell] += light;
                count[cell] += 1.0;
            }
        }
        let cells: Vec<f32> = sum.iter().zip(&count).map(|(s, n)| s / n).collect();
        let (mut detail, mut pairs) = (0.0, 0.0);
        for y in 0..ROWS {
            for x in 0..COLUMNS {
                let here = cells[y * COLUMNS + x];
                if x + 1 < COLUMNS {
                    detail += (here - cells[y * COLUMNS + x + 1]).abs();
                    pairs += 1.0;
                }
                if y + 1 < ROWS {
                    detail += (here - cells[(y + 1) * COLUMNS + x]).abs();
                    pairs += 1.0;
                }
            }
        }
        Some(Self { light: cells.iter().sum::<f32>() / cells.len() as f32, detail: detail / pairs })
    }

    /// Whether there is enough to see for a covered lens to be noticed.
    pub fn telling(self) -> bool {
        self.light >= 25.0 && self.detail >= 2.5
    }

    /// Compared with a telling view from before: has the lens been covered?
    pub fn blocked_since(self, before: Self) -> bool {
        let flat = self.detail < before.detail * 0.35 && self.detail < 4.0;
        let black = self.light < 15.0 && self.light < before.light * 0.4;
        flat || black
    }
}

#[cfg(test)]
mod tests {
    use super::View;

    fn picture(light: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        let (w, h) = (320u32, 240u32);
        let pixels: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| light(x, y)).collect();
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 90).encode(&pixels, w as u16, h as u16, jpeg_encoder::ColorType::Luma).unwrap();
        out
    }

    #[test]
    fn a_covered_lens_is_told_from_a_room() {
        let room = View::of(&picture(|x, y| if (x / 40 + y / 40) % 2 == 0 { 180 } else { 70 })).unwrap();
        assert!(room.telling());
        for covered in [picture(|_, _| 3), picture(|_, _| 200), picture(|x, _| 40 + (x / 16) as u8)] {
            let now = View::of(&covered).unwrap();
            assert!(now.blocked_since(room), "{now:?}");
        }
        let dimmer = View::of(&picture(|x, y| if (x / 40 + y / 40) % 2 == 0 { 120 } else { 50 })).unwrap();
        assert!(!dimmer.blocked_since(room));
        // Grain in the dark is not detail.
        let night = View::of(&picture(|x, y| ((x * 7 + y * 13) % 11) as u8)).unwrap();
        assert!(!night.telling(), "{night:?}");
        assert!(View::of(b"not a picture").is_none());
    }
}
