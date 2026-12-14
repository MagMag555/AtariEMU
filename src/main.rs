#![allow(dead_code)]

mod audio;
mod cpu;
mod memory;
mod tia;

use std::env;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use minifb::{Key, Scale, ScaleMode, Window, WindowOptions};

use audio::Audio;
use cpu::Cpu6507;
use memory::{tick_riot_timer, Bus, Memory};
use tia::{Tia, CLOCKS_PER_SCANLINE, COLOR_CLOCKS_PER_CPU_CYCLE, SCANLINES_PER_FRAME, VISIBLE_HEIGHT, VISIBLE_WIDTH};

/// NTSC frame duration (~59.94 Hz).
const FRAME_DURATION: Duration = Duration::from_micros(16_639);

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
            riot_swcha: 0xFF,
            riot_swchb: 0x0B, // color, no reset/select pressed, etc.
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
        self.tia.reset();
        self.riot_timer = 0;
        self.riot_timer_interval = 1;
        self.riot_timer_counter = 0;
        self.riot_swcha = 0xFF;
        self.riot_swchb = 0x0B;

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
        // SWCHA bits (active low): bit 4=up,5=down,6=left,7=right for P0; 0-3 for P1
        let mut swcha: u8 = 0xFF;
        if window.is_key_down(Key::Up) {
            swcha &= !0x10;
        }
        if window.is_key_down(Key::Down) {
            swcha &= !0x20;
        }
        if window.is_key_down(Key::Left) {
            swcha &= !0x40;
        }
        if window.is_key_down(Key::Right) {
            swcha &= !0x80;
        }
        self.riot_swcha = swcha;

        // INPT4 (P0 fire button): bit 7, active low when pressed
        self.tia.inpt4 = if window.is_key_down(Key::Space) { 0x00 } else { 0x80 };

        // SWCHB: bit 0 = reset (active low), bit 1 = select (active low)
        let mut swchb: u8 = 0x0B; // default: color TV, no BW, no select, no reset
        if window.is_key_down(Key::R) {
            swchb &= !0x01;
        }
        if window.is_key_down(Key::Enter) {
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

fn parse_rom_path() -> Result<PathBuf, String> {
    let mut args = env::args().skip(1);
    match args.next() {
        Some(path) => Ok(PathBuf::from(path)),
        None => Err(
            "usage: cargo run --release -- <rom.bin>\n\
             Example: cargo run --release -- roms/pitfall.bin"
                .to_string(),
        ),
    }
}

fn main() {
    let rom_path = match parse_rom_path() {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{}", msg);
            std::process::exit(1);
        }
    };

    let mut atari = Atari2600::new();
    if let Err(e) = atari.load_rom(&rom_path) {
        eprintln!("ROM load error: {}", e);
        std::process::exit(1);
    }

    let mut window = Window::new(
        "Atari 2600 Emulator (Stage 1)",
        VISIBLE_WIDTH,
        VISIBLE_HEIGHT,
        WindowOptions {
            scale: Scale::X1,
            scale_mode: ScaleMode::AspectRatioStretch,
            resize: true,
            ..WindowOptions::default()
        },
    )
    .unwrap_or_else(|e| {
        eprintln!("failed to create window: {}", e);
        std::process::exit(1);
    });

    // Limit update rate; we also sleep per-frame for ~60Hz pacing.
    window.set_target_fps(60);

    // Start audio output (optional; emulation continues if no device is available).
    let _audio_stream = atari.audio.start_output_stream();

    println!("Atari 2600 emulator started.");
    println!("ROM: {}", rom_path.display());
    println!("Timing: {} CPU cycles/scanline, {} scanlines/frame, {} TIA clocks/CPU cycle",
        CLOCKS_PER_SCANLINE / COLOR_CLOCKS_PER_CPU_CYCLE,
        SCANLINES_PER_FRAME,
        COLOR_CLOCKS_PER_CPU_CYCLE);
    println!("Controls: Arrows=joystick, Space=fire, R=reset, Enter=select, Esc=quit");

    let mut last_frame = Instant::now();

    while window.is_open() && !window.is_key_down(Key::Escape) {
        atari.update_input(&window);

        // Master clock synchronization:
        // - CPU runs at ~1.193182 MHz (MOS 6507)
        // - TIA runs at ~3.579545 MHz (3x CPU)
        // - 228 TIA color clocks per scanline, 262 scanlines per NTSC frame
        // - Each CPU instruction consumes N CPU cycles; we tick TIA 3*N times and RIOT/audio N times.
        atari.run_frame();

        // Present the framebuffer (160x192, 32-bit ARGB).
        if let Err(e) = window.update_with_buffer(&atari.tia.framebuffer, VISIBLE_WIDTH, VISIBLE_HEIGHT) {
            eprintln!("window update error: {}", e);
            break;
        }

        // Simple frame pacing to ~60Hz.
        let elapsed = last_frame.elapsed();
        if elapsed < FRAME_DURATION {
            thread::sleep(FRAME_DURATION - elapsed);
        }
        last_frame = Instant::now();
    }
}
