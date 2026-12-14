#![allow(dead_code)]

mod audio;
mod cpu;
mod font;
mod memory;
mod menu;
mod tia;

use std::env;
use std::path::PathBuf;

use minifb::{Key, KeyRepeat, Scale, ScaleMode, Window, WindowOptions};

use audio::Audio;
use cpu::Cpu6507;
use memory::{tick_riot_timer, Bus, Memory};
use menu::{Menu, MenuAction};
use tia::{Tia, CLOCKS_PER_SCANLINE, COLOR_CLOCKS_PER_CPU_CYCLE, SCANLINES_PER_FRAME, VISIBLE_HEIGHT, VISIBLE_WIDTH};

/// Relative folder that is scanned recursively for cartridge images.
const ROM_DIR: &str = "ROM/ROMS";

/// SWCHA ($0280) is active-low: a pressed direction reads 0. Player 0 uses the
/// high nibble (Stella Programmer's Guide section 5.3):
/// D7 = right, D6 = left, D5 = down, D4 = up.
const SWCHA_DEFAULT: u8 = 0xFF;
const SWCHA_P0_UP: u8 = 0x10;
const SWCHA_P0_DOWN: u8 = 0x20;
const SWCHA_P0_LEFT: u8 = 0x40;
const SWCHA_P0_RIGHT: u8 = 0x80;

/// SWCHB ($0282) is active-low for RESET (bit 0) and SELECT (bit 1).
/// Bit 3 is the TV-type switch (1 = color, 0 = B/W); bits 6/7 are the
/// difficulty switches (1 = pro, 0 = amateur). The power-on value selects
/// color with neither button pressed and both difficulties at amateur.
const SWCHB_DEFAULT: u8 = 0x0B;

/// Top-level Atari 2600 system. Owns all components.
/// The Bus is constructed transiently for each CPU step to avoid borrow conflicts.
pub struct Atari2600 {
    pub cpu: Cpu6507,
    pub memory: Memory,
    pub tia: Tia,
    pub audio: Audio,
    // RIOT (6532) minimal state
    pub riot_timer: u8,
    pub riot_timer_interval: u16,
    pub riot_timer_counter: u16,
    pub riot_swcha: u8, // joystick directions (active low)
    pub riot_swchb: u8, // console switches (active low)
}

impl Atari2600 {
    pub fn new() -> Self {
        Self {
            cpu: Cpu6507::new(),
            memory: Memory::new(),
            tia: Tia::new(),
            audio: Audio::new(),
            riot_timer: 0,
            riot_timer_interval: 1,
            riot_timer_counter: 0,
            riot_swcha: SWCHA_DEFAULT,
            riot_swchb: SWCHB_DEFAULT,
        }
    }

    /// Load a ROM from the given path.
    pub fn load_rom(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.memory.load_rom(path)?;
        self.reset();
        Ok(())
    }

    /// Reset CPU/TIA/RIOT to power-on state and read reset vector.
    pub fn reset(&mut self) {
        self.memory.reset();
        self.tia.reset();
        self.audio.reset();
        self.riot_timer = 0;
        self.riot_timer_interval = 1;
        self.riot_timer_counter = 0;
        self.riot_swcha = SWCHA_DEFAULT;
        self.riot_swchb = SWCHB_DEFAULT;

        let mut bus = Bus {
            memory: &mut self.memory,
            tia: &mut self.tia,
            audio: &mut self.audio,
            riot_timer: &mut self.riot_timer,
            riot_timer_interval: &mut self.riot_timer_interval,
            riot_timer_counter: &mut self.riot_timer_counter,
            riot_swcha: &mut self.riot_swcha,
            riot_swchb: &mut self.riot_swchb,
        };
        self.cpu.reset(&mut bus);
    }

    /// Power-cycle the console when returning from a game to the launcher.
    /// RAM, cartridge bank, CPU, TIA and audio state are all returned to their
    /// power-on values; the cartridge image itself stays loaded harmlessly.
    pub fn power_cycle(&mut self) {
        self.reset();
    }

    /// Run one CPU instruction and advance TIA/RIOT by the corresponding color clocks.
    /// Returns the number of CPU cycles consumed.
    ///
    /// Master clock: 1 CPU cycle = 3 TIA color clocks.
    /// - TIA is ticked once per color clock (3x per CPU cycle).
    /// - RIOT timer and audio are ticked once per CPU cycle.
    pub fn step_cpu_instruction(&mut self) -> u8 {
        // WSYNC: CPU is halted until the TIA reaches end of scanline.
        // We still advance TIA/RIOT/audio in 3-color-clock (1 CPU cycle) chunks.
        if self.tia.cpu_halted() {
            let mut cpu_cycles: u8 = 0;
            while self.tia.cpu_halted() {
                for _ in 0..COLOR_CLOCKS_PER_CPU_CYCLE {
                    self.tia.tick();
                }
                tick_riot_timer(
                    &mut self.riot_timer,
                    &mut self.riot_timer_interval,
                    &mut self.riot_timer_counter,
                );
                self.audio.tick_cpu_cycle();
                cpu_cycles = cpu_cycles.saturating_add(1);
                // Safety: break after a full scanline worth of CPU cycles.
                if cpu_cycles >= (CLOCKS_PER_SCANLINE / COLOR_CLOCKS_PER_CPU_CYCLE) as u8 {
                    break;
                }
            }
            // WSYNC stalls consume real CPU cycles even though no instruction
            // is issued; keep the public cycle counter in sync with the TIA,
            // RIOT timer and audio clocks advanced above.
            self.cpu.cycles = self.cpu.cycles.saturating_add(cpu_cycles as u64);
            return cpu_cycles.max(1);
        }

        let cpu_cycles = {
            let mut bus = Bus {
                memory: &mut self.memory,
                tia: &mut self.tia,
                audio: &mut self.audio,
                riot_timer: &mut self.riot_timer,
                riot_timer_interval: &mut self.riot_timer_interval,
                riot_timer_counter: &mut self.riot_timer_counter,
                riot_swcha: &mut self.riot_swcha,
                riot_swchb: &mut self.riot_swchb,
            };
            self.cpu.step(&mut bus)
        };

        // 1 CPU cycle = 3 TIA color clocks. Tick TIA for each color clock.
        let tia_clocks = (cpu_cycles as u16) * COLOR_CLOCKS_PER_CPU_CYCLE;
        for _ in 0..tia_clocks {
            self.tia.tick();
        }

        // Tick RIOT timer and audio once per CPU cycle.
        for _ in 0..cpu_cycles {
            tick_riot_timer(
                &mut self.riot_timer,
                &mut self.riot_timer_interval,
                &mut self.riot_timer_counter,
            );
            self.audio.tick_cpu_cycle();
        }

        cpu_cycles
    }

    /// Run until a frame is ready. Returns the number of CPU instructions executed.
    pub fn run_frame(&mut self) -> u32 {
        let mut instructions: u32 = 0;
        // Safety cap to avoid infinite loops on bad ROMs.
        let max_instructions: u32 = 100_000;
        while !self.tia.frame_ready && instructions < max_instructions {
            self.step_cpu_instruction();
            instructions += 1;
        }
        // Refresh hardware collision latches for the objects on screen.
        self.tia.update_collisions();
        self.tia.frame_ready = false;
        instructions
    }

    /// Update input state from minifb window keys.
    pub fn update_input(&mut self, window: &Window) {
        // SWCHA bits (active low): P0 is the high nibble —
        // bit 7 = right, bit 6 = left, bit 5 = down, bit 4 = up.
        let mut swcha: u8 = SWCHA_DEFAULT;
        if window.is_key_down(Key::Up) {
            swcha &= !SWCHA_P0_UP;
        }
        if window.is_key_down(Key::Down) {
            swcha &= !SWCHA_P0_DOWN;
        }
        if window.is_key_down(Key::Left) {
            swcha &= !SWCHA_P0_LEFT;
        }
        if window.is_key_down(Key::Right) {
            swcha &= !SWCHA_P0_RIGHT;
        }
        self.riot_swcha = swcha;

        // INPT4 (P0 fire button): bit 7, active low when pressed
        self.tia.inpt4 = if window.is_key_down(Key::Space) { 0x00 } else { 0x80 };

        // SWCHB (active low): bit 0 = Game Reset, bit 1 = Game Select.
        let mut swchb: u8 = SWCHB_DEFAULT;
        if window.is_key_down(Key::F2) {
            swchb &= !0x01;
        }
        if window.is_key_down(Key::F1) {
            swchb &= !0x02;
        }
        self.riot_swchb = swchb;
    }
}

impl Default for Atari2600 {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_rom_path() -> Option<PathBuf> {
    // args_os() accepts paths that are not valid Unicode; env::args() would
    // panic on such an argument before we can report a clean ROM load error.
    env::args_os().skip(1).next().map(PathBuf::from)
}

/// Find `ROM/ROMS` relative to the working directory, falling back to the
/// executable's directory (useful when launching target/release/atari-emu.exe
/// directly from another working directory).
fn locate_rom_dir() -> PathBuf {
    let relative = PathBuf::from(ROM_DIR);
    if relative.is_dir() {
        return relative;
    }

    if let Ok(exe) = env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..4 {
            let Some(current) = dir else {
                break;
            };
            let candidate = current.join(ROM_DIR);
            if candidate.is_dir() {
                return candidate;
            }
            dir = current.parent();
        }
    }

    relative
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Menu,
    Game,
}

fn main() {
    let cli_rom = parse_rom_path();
    let rom_dir = locate_rom_dir();
    let mut menu = Menu::new(&rom_dir);
    let mut atari = Atari2600::new();
    let mut screen = Screen::Menu;
    let mut window_title = "Atari 2600 Console".to_string();

    // A CLI argument bypasses the launcher but keeps the menu as the return
    // destination when the game is exited with ESC/F10.
    if let Some(path) = cli_rom {
        match atari.load_rom(&path) {
            Ok(()) => {
                let title = menu
                    .roms
                    .iter()
                    .find(|rom| rom.path == path)
                    .map(|rom| rom.title.clone())
                    .unwrap_or_else(|| {
                        path.file_stem()
                            .and_then(|stem| stem.to_str())
                            .map(menu::clean_title)
                            .unwrap_or_else(|| "Game".to_string())
                    });
                window_title = format!("Atari 2600 - {}", title);
                screen = Screen::Game;
                println!("Direct start: {}", path.display());
            }
            Err(e) => {
                eprintln!("ROM load error: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        println!("Atari 2600 Console");
        println!(
            "ROM folder: {} ({} games found)",
            rom_dir.display(),
            menu.roms.len()
        );
        println!("Controls: Arrows=select, Enter/Space=start, Esc=quit");
    }

    // Native 160x192 framebuffer scaled 4x to a 640x768 window.
    let mut window = Window::new(
        &window_title,
        VISIBLE_WIDTH,
        VISIBLE_HEIGHT,
        WindowOptions {
            scale: Scale::X4,
            scale_mode: ScaleMode::AspectRatioStretch,
            resize: false,
            ..WindowOptions::default()
        },
    )
    .unwrap_or_else(|e| {
        eprintln!("failed to create window: {}", e);
        std::process::exit(1);
    });

    // Lock presentation to 60 FPS.
    window.set_target_fps(60);

    // Start audio output (optional; emulation continues if no device is available).
    let _audio_stream = atari.audio.start_output_stream();

    println!(
        "Timing: {} CPU cycles/scanline, {} scanlines/frame, {} TIA clocks/CPU cycle",
        CLOCKS_PER_SCANLINE / COLOR_CLOCKS_PER_CPU_CYCLE,
        SCANLINES_PER_FRAME,
        COLOR_CLOCKS_PER_CPU_CYCLE
    );
    println!(
        "In-game controls: Arrows=joystick, Space=fire, F1=select, F2=reset, Esc/F10=back to menu"
    );

    // After leaving a game with ESC/F10, ignore the menu input for one frame
    // so the still-held key cannot immediately quit the whole console.
    let mut suppress_menu_input = false;

    loop {
        if !window.is_open() {
            break;
        }

        match screen {
            Screen::Menu => {
                let action = if suppress_menu_input {
                    suppress_menu_input = false;
                    MenuAction::None
                } else {
                    menu.handle_input(&window)
                };

                let mut quit = false;
                match action {
                    MenuAction::Quit => quit = true,
                    MenuAction::Start => {
                        if let Some(rom) = menu.selected_rom() {
                            let path = rom.path.clone();
                            let title = rom.title.clone();
                            match atari.load_rom(&path) {
                                Ok(()) => {
                                    println!("Starting: {}", path.display());
                                    window_title = format!("Atari 2600 - {}", title);
                                    window.set_title(&window_title);
                                    screen = Screen::Game;
                                }
                                Err(e) => {
                                    eprintln!("ROM load error: {}", e);
                                    menu.set_status(&format!("FEHLER: {}", e));
                                }
                            }
                        }
                    }
                    MenuAction::None => {}
                }

                if quit {
                    break;
                }

                if screen == Screen::Menu {
                    menu.render(&mut atari.tia.framebuffer);
                    if let Err(e) = window.update_with_buffer(
                        &atari.tia.framebuffer,
                        VISIBLE_WIDTH,
                        VISIBLE_HEIGHT,
                    ) {
                        eprintln!("window update error: {}", e);
                        break;
                    }
                }
            }
            Screen::Game => {
                atari.update_input(&window);

                // Master clock synchronization:
                // - CPU runs at ~1.193182 MHz (MOS 6507)
                // - TIA runs at ~3.579545 MHz (3x CPU)
                // - 228 TIA color clocks per scanline, 262 scanlines per NTSC frame
                // - Each CPU instruction consumes N CPU cycles; we tick TIA 3*N times
                //   and RIOT/audio N times.
                atari.run_frame();

                // Present the framebuffer (160x192, 32-bit ARGB); minifb scales it 4x.
                if let Err(e) = window.update_with_buffer(
                    &atari.tia.framebuffer,
                    VISIBLE_WIDTH,
                    VISIBLE_HEIGHT,
                ) {
                    eprintln!("window update error: {}", e);
                    break;
                }

                let back_to_menu = window.is_key_pressed(Key::Escape, KeyRepeat::No)
                    || window.is_key_pressed(Key::F10, KeyRepeat::No);
                if back_to_menu {
                    atari.power_cycle();
                    menu.reload(&rom_dir);
                    menu.set_status("SPIEL BEENDET");
                    window_title = "Atari 2600 Console".to_string();
                    window.set_title(&window_title);
                    screen = Screen::Menu;
                    suppress_menu_input = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_timing_is_exactly_228_by_262() {
        assert_eq!(CLOCKS_PER_SCANLINE, 228);
        assert_eq!(SCANLINES_PER_FRAME, 262);
        assert_eq!(COLOR_CLOCKS_PER_CPU_CYCLE, 3);
        let frame_clocks = CLOCKS_PER_SCANLINE as u64 * SCANLINES_PER_FRAME as u64;
        assert_eq!(frame_clocks, 59_736);
        let hz = tia::TIA_CLOCK_HZ as f64 / frame_clocks as f64;
        // 3,579,545 / 59,736 = 59.9227 Hz (the true NTSC field rate).
        assert!((hz - 59.92).abs() < 0.02, "unexpected refresh rate: {hz}");
    }

    #[test]
    fn wsync_halts_until_the_next_scanline() {
        let mut t = Tia::new();
        t.color_clock = CLOCKS_PER_SCANLINE - 2;
        t.write(tia::reg::WSYNC, 0);
        assert!(t.cpu_halted());
        let mut ticks = 0;
        while t.cpu_halted() && ticks < 16 {
            t.tick();
            ticks += 1;
        }
        assert_eq!(ticks, 2);
        assert_eq!(t.color_clock, 0);
        assert_eq!(t.scanline, 1);
        assert!(!t.cpu_halted());
    }

    #[test]
    fn riot_ports_are_active_low() {
        let mut mem = Memory::new();
        let mut t = Tia::new();
        let mut a = Audio::new();
        let mut timer = 0u8;
        let mut interval = 1u16;
        let mut counter = 0u16;
        let mut swcha = SWCHA_DEFAULT;
        let mut swchb = SWCHB_DEFAULT;
        {
            let mut bus = Bus {
                memory: &mut mem,
                tia: &mut t,
                audio: &mut a,
                riot_swcha: &mut swcha,
                riot_swchb: &mut swchb,
                riot_timer: &mut timer,
                riot_timer_interval: &mut interval,
                riot_timer_counter: &mut counter,
            };
            // Released buttons/directions read 1; color switch is selected.
            assert_eq!(bus.read(0x0280), SWCHA_DEFAULT);
            assert_eq!(bus.read(0x0282), SWCHB_DEFAULT);
            assert_ne!(bus.read(0x0282) & 0x08, 0);

            // Pressing Up (P0) drives bit 4 low; RESET drives bit 0 low.
            *bus.riot_swcha &= !SWCHA_P0_UP;
            *bus.riot_swchb &= !0x01;
            assert_eq!(bus.read(0x0280) & SWCHA_P0_UP, 0);
            assert_eq!(bus.read(0x0282) & 0x01, 0);
        }
    }

    #[test]
    fn malformed_rom_is_rejected_without_panicking() {
        let path = std::env::temp_dir().join(format!("atari_emu_bad_{}.bin", std::process::id()));
        std::fs::write(&path, [0u8; 7]).unwrap();
        let mut mem = Memory::new();
        assert!(mem.load_rom(&path).is_err());
        assert_eq!(mem.rom_len(), 4096);
        let _ = std::fs::remove_file(&path);
    }
}
