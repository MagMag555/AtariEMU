//! Built-in console launcher rendered directly into the 160x192 framebuffer.
//!
//! The menu intentionally avoids any GUI toolkit: every pixel is drawn with
//! the tiny 5x7 bitmap font in [`crate::font`], so the launcher scales exactly
//! like the emulated TIA picture inside the minifb window.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use minifb::{Key, KeyRepeat, Window};

use crate::font::{self, ADVANCE, GLYPH_H, GLYPH_W};
use crate::tia::{VISIBLE_HEIGHT, VISIBLE_WIDTH};

/// Number of game rows visible at once.
const VISIBLE_ROWS: usize = 10;
const ROW_H: i32 = 10;

const LIST_Y: i32 = 29;
const SEP_TOP_Y: i32 = 26;
const SEP_BOTTOM_Y: i32 = 131;
const INFO_Y: i32 = 134;
const LEGEND_Y: i32 = 146;
const TITLE_Y: i32 = 8;
const SUBTITLE_Y: i32 = 17;
const BOTTOM_STRIPE_Y: i32 = 186;

const BG: u32 = 0xFF0B0B16;
const HEADER_BG: u32 = 0xFF101024;
const FOOTER_BG: u32 = 0xFF0E0E1C;
const SEPARATOR: u32 = 0xFF2E2E55;
const TITLE_GOLD: u32 = 0xFFFFD24A;
const TITLE_SHADOW: u32 = 0xFF6B2A00;
const SUBTITLE: u32 = 0xFF8080B0;
const TEXT_NORMAL: u32 = 0xFFB8B8D8;
const TEXT_SELECTED: u32 = 0xFFFFFFFF;
const TEXT_QUIT: u32 = 0xFFC08080;
const TEXT_INFO: u32 = 0xFF7FDBFF;
const TEXT_LEGEND: u32 = 0xFF6E6E92;
const SELECTED_BG: u32 = 0xFF23234A;
const SELECTED_EDGE: u32 = 0xFF3A3A70;

const RAINBOW: [u32; 6] = [
    0xFFE84A3A, // red
    0xFFF29B30, // orange
    0xFFF7E04B, // yellow
    0xFF5FCB5A, // green
    0xFF3D7BE0, // blue
    0xFF9B59D0, // violet
];

/// A cartridge discovered below `ROM/ROMS`.
#[derive(Clone, Debug)]
pub struct RomEntry {
    pub path: PathBuf,
    /// Cleaned name used in the window title.
    pub title: String,
    /// Uppercase ASCII name rendered in the list.
    pub display: String,
}

/// What the menu wants the main loop to do after handling input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    None,
    Start,
    Quit,
}

pub struct Menu {
    pub roms: Vec<RomEntry>,
    selected: usize,
    scroll_top: usize,
    marquee_start: Instant,
    next_repeat: Instant,
    status: Option<(String, Instant)>,
}

impl Menu {
    pub fn new(root: &Path) -> Self {
        Self {
            roms: scan_roms(root),
            selected: 0,
            scroll_top: 0,
            marquee_start: Instant::now(),
            next_repeat: Instant::now(),
            status: None,
        }
    }

    /// Re-scan the ROM folder, keeping the current selection when possible.
    pub fn reload(&mut self, root: &Path) {
        let previous_path = self.selected_rom().map(|rom| rom.path.clone());
        self.roms = scan_roms(root);

        if let Some(path) = previous_path {
            if let Some(index) = self.roms.iter().position(|rom| rom.path == path) {
                self.selected = index;
            }
        }
        self.selected = self.selected.min(self.total_items().saturating_sub(1));
        self.scroll_top = self.scroll_top.min(self.selected);
        self.ensure_visible();
        self.marquee_start = Instant::now();
    }

    pub fn total_items(&self) -> usize {
        self.roms.len() + 1 // the final row is "[ EXIT CONSOLE ]"
    }

    pub fn selected_rom(&self) -> Option<&RomEntry> {
        self.roms.get(self.selected)
    }

    pub fn quit_selected(&self) -> bool {
        self.selected >= self.roms.len()
    }

    pub fn set_status(&mut self, message: &str) {
        self.status = Some((message.to_string(), Instant::now() + Duration::from_secs(4)));
    }

    /// Handle menu navigation. A fresh press moves exactly one entry;
    /// holding a key auto-repeats after an initial delay.
    pub fn handle_input(&mut self, window: &Window) -> MenuAction {
        let now = Instant::now();

        // minifb latches a fresh press until update() clears it. Using
        // is_key_pressed (rather than is_key_down + a manual edge flag) makes
        // a quick tap impossible to miss and guarantees exactly one step per
        // tap, even if update() runs more than once between calls here.
        let fresh_up = window.is_key_pressed(Key::Up, KeyRepeat::No);
        let fresh_down = window.is_key_pressed(Key::Down, KeyRepeat::No);

        if fresh_up && !fresh_down {
            self.move_selection(-1);
            self.next_repeat = now + Duration::from_millis(350);
        } else if fresh_down && !fresh_up {
            self.move_selection(1);
            self.next_repeat = now + Duration::from_millis(350);
        } else {
            // Auto-repeat only when a key is held and no fresh press was
            // consumed this frame, so a tap can never move two entries.
            let up_down = window.is_key_down(Key::Up);
            let down_down = window.is_key_down(Key::Down);
            if (up_down || down_down) && now >= self.next_repeat {
                self.move_selection(if up_down && !down_down { -1 } else { 1 });
                self.next_repeat = now + Duration::from_millis(55);
            }
            if !up_down && !down_down {
                self.next_repeat = now;
            }
        }

        if window.is_key_pressed(Key::PageUp, KeyRepeat::No) {
            self.move_selection(-(VISIBLE_ROWS as i32));
        }
        if window.is_key_pressed(Key::PageDown, KeyRepeat::No) {
            self.move_selection(VISIBLE_ROWS as i32);
        }
        if window.is_key_pressed(Key::Home, KeyRepeat::No) {
            self.selected = 0;
            self.marquee_start = Instant::now();
            self.ensure_visible();
        }
        if window.is_key_pressed(Key::End, KeyRepeat::No) {
            self.selected = self.total_items() - 1;
            self.marquee_start = Instant::now();
            self.ensure_visible();
        }

        if window.is_key_pressed(Key::Escape, KeyRepeat::No) {
            return MenuAction::Quit;
        }

        if window.is_key_pressed(Key::Enter, KeyRepeat::No)
            || window.is_key_pressed(Key::Space, KeyRepeat::No)
        {
            return if self.quit_selected() {
                MenuAction::Quit
            } else {
                MenuAction::Start
            };
        }

        MenuAction::None
    }

    fn move_selection(&mut self, delta: i32) {
        let total = self.total_items() as i32;
        if total == 0 {
            return;
        }
        self.selected = (self.selected as i32 + delta).rem_euclid(total) as usize;
        self.marquee_start = Instant::now();
        self.ensure_visible();
    }

    fn ensure_visible(&mut self) {
        if self.selected < self.scroll_top {
            self.scroll_top = self.selected;
        } else if self.selected >= self.scroll_top + VISIBLE_ROWS {
            self.scroll_top = self.selected + 1 - VISIBLE_ROWS;
        }
    }

    fn page_info(&self) -> String {
        let total = self.total_items();
        let pages = (total + VISIBLE_ROWS - 1) / VISIBLE_ROWS;
        let page = self.selected / VISIBLE_ROWS + 1;
        format!(
            "PAGE {:03}/{:03}   {:04}/{:04}",
            page,
            pages,
            self.selected + 1,
            total
        )
    }

    /// Draw the complete launcher into the supplied 160x192 ARGB buffer.
    pub fn render(&self, buffer: &mut [u32]) {
        buffer.fill(BG);

        // Header and footer panels.
        fill_rect(buffer, 0, 6, VISIBLE_WIDTH as i32, 20, HEADER_BG);
        fill_rect(
            buffer,
            0,
            SEP_BOTTOM_Y + 1,
            VISIBLE_WIDTH as i32,
            BOTTOM_STRIPE_Y - SEP_BOTTOM_Y,
            FOOTER_BG,
        );

        // Rainbow accents.
        draw_rainbow(buffer, 0);
        draw_rainbow(buffer, BOTTOM_STRIPE_Y);

        // Title with a warm drop shadow.
        let title = "ATARI 2600 CONSOLE";
        let title_w = font::text_width(title, 1);
        let title_x = (VISIBLE_WIDTH as i32 - title_w) / 2;
        draw_text(
            buffer,
            title_x + 1,
            TITLE_Y + 1,
            title,
            TITLE_SHADOW,
            1,
            (0, VISIBLE_WIDTH as i32),
        );
        draw_text(
            buffer,
            title_x,
            TITLE_Y,
            title,
            TITLE_GOLD,
            1,
            (0, VISIBLE_WIDTH as i32),
        );

        let subtitle = "ROM HUNTER COLLECTION";
        let subtitle_w = font::text_width(subtitle, 1);
        draw_text(
            buffer,
            (VISIBLE_WIDTH as i32 - subtitle_w) / 2,
            SUBTITLE_Y,
            subtitle,
            SUBTITLE,
            1,
            (0, VISIBLE_WIDTH as i32),
        );

        // Separators around the game list.
        fill_rect(
            buffer,
            0,
            SEP_TOP_Y,
            VISIBLE_WIDTH as i32,
            1,
            SEPARATOR,
        );
        fill_rect(
            buffer,
            0,
            SEP_BOTTOM_Y,
            VISIBLE_WIDTH as i32,
            1,
            SEPARATOR,
        );

        if self.roms.is_empty() {
            let line1 = "NO ROMS FOUND";
            let line2 = "ROM/ROMS NOT FOUND";
            let w1 = font::text_width(line1, 1);
            let w2 = font::text_width(line2, 1);
            draw_text(
                buffer,
                (VISIBLE_WIDTH as i32 - w1) / 2,
                LIST_Y + 38,
                line1,
                0xFFFF9090,
                1,
                (0, VISIBLE_WIDTH as i32),
            );
            draw_text(
                buffer,
                (VISIBLE_WIDTH as i32 - w2) / 2,
                LIST_Y + 50,
                line2,
                0xFF9090B8,
                1,
                (0, VISIBLE_WIDTH as i32),
            );
        }

        self.render_list(buffer);
        self.render_footer(buffer);
    }

    fn render_list(&self, buffer: &mut [u32]) {
        let total = self.total_items();
        let now = Instant::now();

        for row in 0..VISIBLE_ROWS {
            let index = self.scroll_top + row;
            if index >= total {
                break;
            }

            let y = LIST_Y + row as i32 * ROW_H;
            let selected = index == self.selected;
            let is_quit = index >= self.roms.len();

            if selected {
                fill_rect(
                    buffer,
                    0,
                    y,
                    VISIBLE_WIDTH as i32,
                    ROW_H - 1,
                    SELECTED_BG,
                );
                fill_rect(
                    buffer,
                    0,
                    y,
                    2,
                    ROW_H - 1,
                    RAINBOW[row % RAINBOW.len()],
                );
                fill_rect(
                    buffer,
                    0,
                    y + ROW_H - 2,
                    VISIBLE_WIDTH as i32,
                    1,
                    SELECTED_EDGE,
                );
                draw_text(
                    buffer,
                    VISIBLE_WIDTH as i32 - 9,
                    y + (ROW_H - 1 - GLYPH_H) / 2,
                    ">",
                    TITLE_GOLD,
                    1,
                    (0, VISIBLE_WIDTH as i32),
                );
            }

            let text_color = if selected {
                TEXT_SELECTED
            } else if is_quit {
                TEXT_QUIT
            } else {
                TEXT_NORMAL
            };
            let text_x = 6;
            let text_y = y + (ROW_H - 1 - GLYPH_H) / 2;
            let clip = (text_x, VISIBLE_WIDTH as i32 - 10);

            if is_quit {
                draw_text(
                    buffer,
                    text_x,
                    text_y,
                    "[ EXIT CONSOLE ]",
                    text_color,
                    1,
                    clip,
                );
                continue;
            }

            let rom = &self.roms[index];
            let available = (clip.1 - clip.0) as i32;

            if selected && font::text_width(&rom.display, 1) > available {
                // Smooth marquee for long Atarimania names.
                let elapsed = now.duration_since(self.marquee_start).as_secs_f32();
                let pause = 1.0;
                let speed = 24.0;
                let text_w = font::text_width(&rom.display, 1);
                let gap = 28;
                let offset = if elapsed > pause {
                    (((elapsed - pause) * speed) as i32) % (text_w + gap)
                } else {
                    0
                };
                draw_text(
                    buffer,
                    text_x - offset,
                    text_y,
                    &rom.display,
                    text_color,
                    1,
                    clip,
                );
                draw_text(
                    buffer,
                    text_x - offset + text_w + gap,
                    text_y,
                    &rom.display,
                    text_color,
                    1,
                    clip,
                );
            } else {
                let shown = truncate_to_width(&rom.display, available);
                draw_text(buffer, text_x, text_y, &shown, text_color, 1, clip);
            }
        }
    }

    fn render_footer(&self, buffer: &mut [u32]) {
        let now = Instant::now();
        let (info, color) = match &self.status {
            Some((message, until)) if now < *until => {
                (font::upper_ascii(message), 0xFFFF9090)
            }
            _ => (self.page_info(), TEXT_INFO),
        };
        let info = truncate_to_width(&info, (VISIBLE_WIDTH as i32) - 4);
        draw_text(
            buffer,
            2,
            INFO_Y,
            &info,
            color,
            1,
            (0, VISIBLE_WIDTH as i32),
        );

        let legend = [
            "UP/DOWN: Select | ENTER: Play | ESC: Quit",
        ];
        for (i, line) in legend.iter().enumerate() {
            let w = font::text_width(line, 1);
            draw_text(
                buffer,
                (VISIBLE_WIDTH as i32 - w) / 2,
                LEGEND_Y + i as i32 * 9,
                line,
                TEXT_LEGEND,
                1,
                (0, VISIBLE_WIDTH as i32),
            );
        }
    }
}

/// Recursively collect `.bin`, `.a26` and `.rom` files and sort them by name.
pub fn scan_roms(root: &Path) -> Vec<RomEntry> {
    let mut paths = Vec::new();
    collect_rom_paths(root, &mut paths);

    let mut entries: Vec<RomEntry> = paths
        .into_iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_string_lossy().to_string();
            let title = clean_title(&stem);
            let display = font::upper_ascii(&title);
            Some(RomEntry {
                path,
                title,
                display,
            })
        })
        .collect();

    entries.sort_by(|a, b| {
        a.display
            .cmp(&b.display)
            .then_with(|| a.path.cmp(&b.path))
    });
    entries
}

fn collect_rom_paths(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = read.flatten().map(|entry| entry.path()).collect();
    children.sort();

    for path in children {
        if path.is_dir() {
            collect_rom_paths(&path, out);
        } else if is_rom_file(&path) {
            out.push(path);
        }
    }
}

fn is_rom_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("bin") | Some("a26") | Some("rom")
    )
}

/// Turn an Atarimania / Rom Hunter filename into a compact menu title.
/// Parenthesised and bracketed metadata is removed, trailing tildes and
/// separators are trimmed, and whitespace is collapsed.
pub fn clean_title(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    let mut depth: u32 = 0;

    for ch in stem.chars() {
        match ch {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }

    let mut collapsed = String::with_capacity(out.len());
    for word in out.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }

    let cleaned = collapsed
        .trim()
        .trim_end_matches('~')
        .trim()
        .trim_matches(|c: char| c == '-' || c == '_' || c == '.')
        .trim()
        .to_string();

    if cleaned.is_empty() {
        stem.trim().to_string()
    } else {
        cleaned
    }
}

fn truncate_to_width(text: &str, max_width: i32) -> String {
    if font::text_width(text, 1) <= max_width {
        return text.to_string();
    }
    let max_chars = (max_width / ADVANCE).max(0) as usize;
    let keep = max_chars.saturating_sub(3);
    let mut shortened: String = text.chars().take(keep).collect();
    shortened.push_str("...");
    shortened
}

fn draw_rainbow(buffer: &mut [u32], y: i32) {
    for (i, color) in RAINBOW.iter().enumerate() {
        fill_rect(buffer, 0, y + i as i32, VISIBLE_WIDTH as i32, 1, *color);
    }
}

fn fill_rect(buffer: &mut [u32], x: i32, y: i32, width: i32, height: i32, color: u32) {
    let x0 = x.max(0).min(VISIBLE_WIDTH as i32);
    let x1 = (x + width).max(0).min(VISIBLE_WIDTH as i32);
    let y0 = y.max(0).min(VISIBLE_HEIGHT as i32);
    let y1 = (y + height).max(0).min(VISIBLE_HEIGHT as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        let row = py as usize * VISIBLE_WIDTH;
        for px in x0..x1 {
            buffer[row + px as usize] = color;
        }
    }
}

fn draw_text(
    buffer: &mut [u32],
    x: i32,
    y: i32,
    text: &str,
    color: u32,
    scale: i32,
    clip_x: (i32, i32),
) {
    let mut cursor = x;

    for ch in text.chars() {
        let rows = font::glyph(ch);
        for (row, bits) in rows.iter().enumerate() {
            let bits = *bits;
            for col in 0..GLYPH_W {
                if bits & (1u8 << (GLYPH_W - 1 - col)) != 0 {
                    let px = cursor + col * scale;
                    let py = y + row as i32 * scale;
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let fx = px + sx;
                            let fy = py + sy;
                            if fx >= clip_x.0
                                && fx < clip_x.1
                                && fx >= 0
                                && fx < VISIBLE_WIDTH as i32
                                && fy >= 0
                                && fy < VISIBLE_HEIGHT as i32
                            {
                                buffer[fy as usize * VISIBLE_WIDTH + fx as usize] = color;
                            }
                        }
                    }
                }
            }
        }
        cursor += ADVANCE * scale;
    }
}
