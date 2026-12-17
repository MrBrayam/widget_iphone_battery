use tray_icon::Icon;

use crate::iphone::BatteryState;

const SIZE: usize = 64;

#[derive(Clone, Copy)]
struct Rgba(u8, u8, u8, u8);

struct Canvas {
    pixels: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            pixels: vec![0u8; SIZE * SIZE * 4],
        }
    }

    fn set_px(&mut self, x: i32, y: i32, c: Rgba) {
        if x < 0 || y < 0 || x >= SIZE as i32 || y >= SIZE as i32 {
            return;
        }
        let idx = ((y as usize) * SIZE + (x as usize)) * 4;
        self.pixels[idx] = c.0;
        self.pixels[idx + 1] = c.1;
        self.pixels[idx + 2] = c.2;
        self.pixels[idx + 3] = c.3;
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba) {
        for dy in 0..h {
            for dx in 0..w {
                self.set_px(x + dx, y + dy, c);
            }
        }
    }

    fn draw_rounded_badge(&mut self, bg: Rgba, border: Rgba) {
        // Full-bleed 64x64 rounded badge (0..=63) with crisp 2px border
        let min = 0i32;
        let max = (SIZE as i32) - 1;
        let r = 9i32;
        let r_inner = r - 2;

        for y in min..=max {
            for x in min..=max {
                let dx = if x < min + r {
                    (min + r) - x
                } else if x > max - r {
                    x - (max - r)
                } else {
                    0
                };
                let dy = if y < min + r {
                    (min + r) - y
                } else if y > max - r {
                    y - (max - r)
                } else {
                    0
                };
                let dist_sq = dx * dx + dy * dy;
                if dist_sq > r * r {
                    continue;
                }
                let is_border = x < min + 2
                    || x > max - 2
                    || y < min + 2
                    || y > max - 2
                    || dist_sq >= r_inner * r_inner;
                self.set_px(x, y, if is_border { border } else { bg });
            }
        }
    }

    fn draw_glyph(
        &mut self,
        glyph: &[u8; 7],
        cols: usize,
        x0: i32,
        y0: i32,
        sx: i32,
        sy: i32,
        color: Rgba,
    ) {
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..cols {
                if (bits & (1 << (cols - 1 - col))) != 0 {
                    self.fill_rect(
                        x0 + (col as i32) * sx,
                        y0 + (row as i32) * sy,
                        sx,
                        sy,
                        color,
                    );
                }
            }
        }
    }

    /// Downscales the full 64x64 master canvas into a centered percentage box
    /// (e.g. 60%, 70%, 80%, 90%) using premultiplied-alpha area averaging.
    fn scaled_centered(self, scale_pct: u8) -> Self {
        let pct = scale_pct.clamp(50, 100);
        if pct >= 100 {
            return self;
        }

        let target = ((SIZE as f32) * (pct as f32) / 100.0).round() as usize;
        let offset = (SIZE - target) / 2;
        let mut out = Canvas::new();

        for dy in 0..target {
            let src_y0 = (dy as f32) * (SIZE as f32) / (target as f32);
            let src_y1 = ((dy + 1) as f32) * (SIZE as f32) / (target as f32);
            let iy0 = src_y0.floor() as usize;
            let iy1 = (src_y1.ceil() as usize).min(SIZE);

            for dx in 0..target {
                let src_x0 = (dx as f32) * (SIZE as f32) / (target as f32);
                let src_x1 = ((dx + 1) as f32) * (SIZE as f32) / (target as f32);
                let ix0 = src_x0.floor() as usize;
                let ix1 = (src_x1.ceil() as usize).min(SIZE);

                let mut r_acc = 0.0f32;
                let mut g_acc = 0.0f32;
                let mut b_acc = 0.0f32;
                let mut a_acc = 0.0f32;
                let mut w_acc = 0.0f32;

                for sy in iy0..iy1 {
                    let wy = (src_y1.min((sy + 1) as f32) - src_y0.max(sy as f32)).max(0.0);
                    for sx in ix0..ix1 {
                        let wx = (src_x1.min((sx + 1) as f32) - src_x0.max(sx as f32)).max(0.0);
                        let w = wx * wy;
                        if w <= 0.0 {
                            continue;
                        }
                        let idx = (sy * SIZE + sx) * 4;
                        let a = (self.pixels[idx + 3] as f32) / 255.0;
                        r_acc += (self.pixels[idx] as f32) * a * w;
                        g_acc += (self.pixels[idx + 1] as f32) * a * w;
                        b_acc += (self.pixels[idx + 2] as f32) * a * w;
                        a_acc += a * w;
                        w_acc += w;
                    }
                }

                if w_acc > 0.0 && a_acc > 0.001 {
                    let out_a = (a_acc / w_acc).clamp(0.0, 1.0);
                    let r = (r_acc / a_acc).round().clamp(0.0, 255.0) as u8;
                    let g = (g_acc / a_acc).round().clamp(0.0, 255.0) as u8;
                    let b = (b_acc / a_acc).round().clamp(0.0, 255.0) as u8;
                    let a = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                    out.set_px((offset + dx) as i32, (offset + dy) as i32, Rgba(r, g, b, a));
                }
            }
        }

        out
    }

    fn into_icon(self) -> Icon {
        Icon::from_rgba(self.pixels, SIZE as u32, SIZE as u32)
            .expect("64x64 RGBA icon buffer is always valid")
    }
}

const DIGITS_5X7: [[u8; 7]; 10] = [
    // 0
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    // 1
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 2
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
    // 3
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    // 4
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    // 5
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    // 6
    [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
    // 7
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    // 8
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    // 9
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
];

// Compact glyphs for "100": '1' (3x7) + '0' (4x7) + '0' (4x7)
const COMPACT_ONE_3X7: [u8; 7] = [0b010, 0b110, 0b010, 0b010, 0b010, 0b010, 0b111];
const COMPACT_ZERO_4X7: [u8; 7] = [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110];

const QUESTION_5X7: [u8; 7] = [
    0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100,
];

const EXCLAMATION_5X7: [u8; 7] = [
    0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
];

pub fn render_state_icon(state: &BatteryState, scale_pct: u8) -> Icon {
    let mut canvas = Canvas::new();
    let bg = Rgba(20, 22, 29, 250);

    match state {
        BatteryState::Connected(info) => {
            let pct = info.percentage.min(100);
            let is_full = pct >= 95 || (info.fully_charged && info.external_connected);

            // 6-level color scale for immediate visual reading:
            // 95-100%: Cyan (Full)
            // 80-94%:  Bright Green (Optimal)
            // 50-79%:  Lime Green (Good)
            // 31-49%:  Yellow (Medium)
            // 16-30%:  Orange (Low)
            // 0-15%:   Red (Critical)
            let (accent, bright_text) = if is_full {
                (Rgba(34, 211, 238, 255), Rgba(103, 232, 249, 255))
            } else if pct >= 80 {
                (Rgba(34, 197, 94, 255), Rgba(74, 222, 128, 255))
            } else if pct >= 50 {
                (Rgba(132, 204, 22, 255), Rgba(190, 242, 100, 255))
            } else if pct >= 31 {
                (Rgba(234, 179, 8, 255), Rgba(253, 224, 71, 255))
            } else if pct >= 16 {
                (Rgba(249, 115, 22, 255), Rgba(253, 186, 116, 255))
            } else {
                (Rgba(239, 68, 68, 255), Rgba(252, 165, 165, 255))
            };

            let text_color = if info.is_charging || is_full || pct <= 15 {
                bright_text
            } else {
                Rgba(255, 255, 255, 255)
            };

            canvas.draw_rounded_badge(bg, accent);

            // Subtle top charging strip when actively charging
            if info.is_charging && !is_full {
                canvas.fill_rect(20, 4, 24, 3, Rgba(74, 222, 128, 255));
            }

            // Large, high-legibility digits (~42px tall on 64x64 canvas)
            if pct >= 100 {
                // '1' (15px) + 3px + '0' (16px) + 3px + '0' (16px) = 53px => x = 5..58
                canvas.draw_glyph(&COMPACT_ONE_3X7, 3, 5, 9, 5, 6, text_color);
                canvas.draw_glyph(&COMPACT_ZERO_4X7, 4, 23, 9, 4, 6, text_color);
                canvas.draw_glyph(&COMPACT_ZERO_4X7, 4, 42, 9, 4, 6, text_color);
            } else if pct >= 10 {
                // Two 25x42 digits with 4px gap => 54px wide, centered at x = 5..59
                let tens = (pct / 10) as usize;
                let ones = (pct % 10) as usize;
                canvas.draw_glyph(&DIGITS_5X7[tens], 5, 5, 9, 5, 6, text_color);
                canvas.draw_glyph(&DIGITS_5X7[ones], 5, 34, 9, 5, 6, text_color);
            } else {
                // Single 30x42 digit centered at x = 17..47
                canvas.draw_glyph(&DIGITS_5X7[pct as usize], 5, 17, 9, 6, 6, text_color);
            }

            // Bottom battery bar track (54x6)
            let track = Rgba(46, 51, 66, 255);
            canvas.fill_rect(5, 54, 54, 6, track);

            let fill_w = if pct == 0 {
                0
            } else {
                (((pct as i32) * 54 + 50) / 100).clamp(4, 54)
            };
            if fill_w > 0 {
                canvas.fill_rect(5, 54, fill_w, 6, accent);
            }
        }
        BatteryState::NeedsTrust => {
            let violet = Rgba(168, 85, 247, 255);
            canvas.draw_rounded_badge(bg, violet);
            canvas.draw_glyph(&QUESTION_5X7, 5, 17, 11, 6, 6, Rgba(216, 180, 254, 255));
        }
        BatteryState::Disconnected => {
            let border = Rgba(92, 99, 118, 255);
            let fg = Rgba(165, 173, 192, 255);
            canvas.draw_rounded_badge(bg, border);
            // Two bold dashes "--"
            canvas.fill_rect(10, 29, 19, 6, fg);
            canvas.fill_rect(35, 29, 19, 6, fg);
        }
        BatteryState::ServiceUnavailable => {
            let red = Rgba(239, 68, 68, 255);
            canvas.draw_rounded_badge(bg, red);
            canvas.draw_glyph(&EXCLAMATION_5X7, 5, 17, 11, 6, 6, red);
        }
    }

    canvas.scaled_centered(scale_pct).into_icon()
}
