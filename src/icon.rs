use tray_icon::Icon;

use crate::iphone::BatteryState;

const SIZE: usize = 32;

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
        // Rounded rect covering [1..=30] x [1..=30] with crisp 4px corner cut
        for y in 1..=30i32 {
            for x in 1..=30i32 {
                let dx = if x < 5 {
                    5 - x
                } else if x > 26 {
                    x - 26
                } else {
                    0
                };
                let dy = if y < 5 {
                    5 - y
                } else if y > 26 {
                    y - 26
                } else {
                    0
                };
                let dist_sq = dx * dx + dy * dy;
                if dist_sq > 20 {
                    continue;
                }
                let is_border =
                    x == 1 || x == 30 || y == 1 || y == 30 || dist_sq >= 13;
                self.set_px(x, y, if is_border { border } else { bg });
            }
        }
    }

    fn draw_glyph_5x7(&mut self, glyph: &[u8; 7], x0: i32, y0: i32, scale: i32, color: Rgba) {
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits & (1 << (4 - col))) != 0 {
                    self.fill_rect(
                        x0 + (col as i32) * scale,
                        y0 + (row as i32) * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
    }

    fn draw_glyph_compact(&mut self, glyph: &[u8; 7], width: usize, x0: i32, y0: i32, color: Rgba) {
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..width {
                if (bits & (1 << (width - 1 - col))) != 0 {
                    self.fill_rect(
                        x0 + (col as i32) * 2,
                        y0 + (row as i32) * 2,
                        2,
                        2,
                        color,
                    );
                }
            }
        }
    }

    fn into_icon(self) -> Icon {
        Icon::from_rgba(self.pixels, SIZE as u32, SIZE as u32)
            .expect("32x32 RGBA icon buffer is always valid")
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

// Compact glyphs for "100": '1' is 3x7, '0' is 4x7 (scaled 2x => 6 + 2 + 8 + 2 + 8 = 26px)
const COMPACT_ONE_3X7: [u8; 7] = [
    0b010, 0b110, 0b010, 0b010, 0b010, 0b010, 0b111,
];
const COMPACT_ZERO_4X7: [u8; 7] = [
    0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110,
];

const QUESTION_5X7: [u8; 7] = [
    0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100,
];

const EXCLAMATION_5X7: [u8; 7] = [
    0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
];

pub fn render_state_icon(state: &BatteryState) -> Icon {
    let mut canvas = Canvas::new();
    let bg = Rgba(22, 24, 31, 248);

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

            // Subtle top charging indicator strip when actively charging
            if info.is_charging && !is_full {
                canvas.fill_rect(10, 3, 12, 2, Rgba(74, 222, 128, 255));
            }

            // Draw percentage digits cleanly centered above the battery bar
            if pct >= 100 {
                canvas.draw_glyph_compact(&COMPACT_ONE_3X7, 3, 3, 6, text_color);
                canvas.draw_glyph_compact(&COMPACT_ZERO_4X7, 4, 11, 6, text_color);
                canvas.draw_glyph_compact(&COMPACT_ZERO_4X7, 4, 21, 6, text_color);
            } else if pct >= 10 {
                let tens = (pct / 10) as usize;
                let ones = (pct % 10) as usize;
                canvas.draw_glyph_5x7(&DIGITS_5X7[tens], 5, 6, 2, text_color);
                canvas.draw_glyph_5x7(&DIGITS_5X7[ones], 17, 6, 2, text_color);
            } else {
                canvas.draw_glyph_5x7(&DIGITS_5X7[pct as usize], 11, 6, 2, text_color);
            }

            // Bottom battery bar track (24x4)
            let track = Rgba(46, 51, 66, 255);
            canvas.fill_rect(4, 23, 24, 4, track);

            let fill_w = if pct == 0 {
                0
            } else {
                (((pct as i32) * 24 + 50) / 100).clamp(2, 24)
            };
            if fill_w > 0 {
                canvas.fill_rect(4, 23, fill_w, 4, accent);
            }
        }
        BatteryState::NeedsTrust => {
            let violet = Rgba(168, 85, 247, 255);
            canvas.draw_rounded_badge(bg, violet);
            canvas.draw_glyph_5x7(&QUESTION_5X7, 11, 9, 2, Rgba(216, 180, 254, 255));
        }
        BatteryState::Disconnected => {
            let border = Rgba(92, 99, 118, 255);
            let fg = Rgba(165, 173, 192, 255);
            canvas.draw_rounded_badge(bg, border);
            // Two crisp dashes "--"
            canvas.fill_rect(6, 15, 8, 3, fg);
            canvas.fill_rect(18, 15, 8, 3, fg);
        }
        BatteryState::ServiceUnavailable => {
            let red = Rgba(239, 68, 68, 255);
            canvas.draw_rounded_badge(bg, red);
            canvas.draw_glyph_5x7(&EXCLAMATION_5X7, 11, 9, 2, red);
        }
    }

    canvas.into_icon()
}
