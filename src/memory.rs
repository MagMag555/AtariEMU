use std::fs;
use std::path::Path;

/// 128 bytes of RIOT RAM (mirrored in the $0080-$00FF page).
pub const RAM_SIZE: usize = 128;

/// ROM sizes supported by the base cartridge (2K / 4K, mirrored as needed).
pub const ROM_2K: usize = 2048;
pub const ROM_4K: usize = 4096;

/// Owns all addressable storage: RIOT RAM and cartridge ROM.
/// The 6507 and TIA never own this; they access it through `Bus`.
#[derive(Debug, Clone)]
pub struct Memory {
    ram: [u8; RAM_SIZE],
    rom: Vec<u8>,
}

impl Memory {
    pub fn new() -> Self {
        Self {
            ram: [0; RAM_SIZE],
            rom: vec![0; ROM_4K],
        }
    }

    /// Load a 2K or 4K ROM image from disk. 2K images are mirrored to 4K.
    pub fn load_rom<P: AsRef<Path>>(&mut self, path: P) -> Result<(), String> {
        let data = fs::read(path.as_ref())
            .map_err(|e| format!("failed to read ROM '{}': {}", path.as_ref().display(), e))?;
        match data.len() {
            ROM_2K => {
                let mut rom = vec![0u8; ROM_4K];
                rom[..ROM_2K].copy_from_slice(&data);
                rom[ROM_2K..].copy_from_slice(&data);
                self.rom = rom;
            }
            ROM_4K => {
                self.rom = data;
            }
            n => {
                return Err(format!(
                    "unsupported ROM size: {} bytes (expected 2048 or 4096)",
                    n
                ));
            }
        }
        Ok(())
    }

    /// Read a byte from RIOT RAM. Address is masked to 7 bits (128-byte mirror).
    #[inline]
    pub fn read_ram(&self, addr: u16) -> u8 {
        self.ram[(addr as usize) & 0x7F]
    }

    /// Write a byte to RIOT RAM. Address is masked to 7 bits.
    #[inline]
    pub fn write_ram(&mut self, addr: u16, val: u8) {
        self.ram[(addr as usize) & 0x7F] = val;
    }

    /// Read a byte from cartridge ROM. Address is masked to the ROM size.
    #[inline]
    pub fn read_rom(&self, addr: u16) -> u8 {
        if self.rom.is_empty() {
            return 0xFF;
        }
        let mask = self.rom.len() - 1;
        self.rom[(addr as usize) & mask]
    }

    pub fn rom_len(&self) -> usize {
        self.rom.len()
    }

    /// Direct RAM slice for debug/inspection.
    pub fn ram(&self) -> &[u8; RAM_SIZE] {
        &self.ram
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

/// Short-lived bus that bundles mutable access to memory, TIA, audio, and RIOT state.
/// Created per CPU step to satisfy Rust borrowing (CPU owns none of these).
///
/// Address map (6507 has 13 address pins; A12 is the ROM chip-select):
///   A12 == 0: TIA / PIA / RAM
///     A7 == 0: TIA registers ($0000-$007F writes, $0030-$003D reads)
///     A7 == 1: PIA
///       A9 == 0: PIA RAM ($0080-$00FF, mirrored)
///       A9 == 1: PIA I/O + timer ($0280-$02FF, mirrored)
///   A12 == 1: Cartridge ROM ($1000-$1FFF, mirrored)
pub struct Bus<'a> {
    pub memory: &'a mut Memory,
    pub tia: &'a mut crate::tia::Tia,
    pub audio: &'a mut crate::audio::Audio,
    pub riot_swcha: &'a mut u8,
    pub riot_swchb: &'a mut u8,
    pub riot_timer: &'a mut u8,
    pub riot_timer_interval: &'a mut u16,
    pub riot_timer_counter: &'a mut u16,
}

impl<'a> Bus<'a> {
    /// Read a byte from the 6507 address space.
    pub fn read(&mut self, addr: u16) -> u8 {
        let addr = addr & 0x1FFF; // 6507 13-bit address bus
        if addr & 0x1000 != 0 {
            // Cartridge ROM
            return self.memory.read_rom(addr);
        }
        if addr & 0x0080 == 0 {
            // TIA registers ($0000-$007F; read registers at $0030-$003D)
            return self.tia.read(addr);
        }
        if addr & 0x0200 == 0 {
            // PIA RAM (128 bytes, mirrored)
            return self.memory.read_ram(addr);
        }
        // PIA I/O and timer registers
        self.read_pia_io(addr)
    }

    /// Write a byte to the 6507 address space.
    pub fn write(&mut self, addr: u16, val: u8) {
        let addr = addr & 0x1FFF;
        if addr & 0x1000 != 0 {
            // Cartridge space: writes are ignored for plain ROM (no bank switching yet).
            return;
        }
        if addr & 0x0080 == 0 {
            // TIA write registers ($0000-$002F). Audio registers ($15-$1A)
            // are also forwarded to Audio.
            let reg = addr & 0x3F;
            if (0x15..=0x1A).contains(&reg) {
                self.audio.write_register(reg, val);
            }
            self.tia.write(addr, val);
            return;
        }
        if addr & 0x0200 == 0 {
            // PIA RAM
            self.memory.write_ram(addr, val);
            return;
        }
        // PIA I/O and timer registers
        self.write_pia_io(addr, val);
    }

    fn read_pia_io(&mut self, addr: u16) -> u8 {
        match addr & 0xFF {
            0x80 => *self.riot_swcha, // SWCHA (read)
            0x81 => 0x00,             // SWACNT (DDR; hardwired input in this skeleton)
            0x82 => *self.riot_swchb, // SWCHB (read)
            0x83 => 0x00,             // SWBCNT (hardwired input)
            0x84 => *self.riot_timer, // INTIM (current timer value)
            0x85 => 0x00,             // INSTAT (undocumented; always 0 here)
            0x94..=0x97 => {
                // Timer interval registers are write-only here; read as 0.
                0x00
            }
            _ => 0x00,
        }
    }

    fn write_pia_io(&mut self, addr: u16, val: u8) {
        match addr & 0xFF {
            0x80 => *self.riot_swcha = val, // SWCHA
            0x82 => *self.riot_swchb = val, // SWCHB
            0x94 => self.set_timer(val, 1),   // TIM1T
            0x95 => self.set_timer(val, 8),   // TIM8T
            0x96 => self.set_timer(val, 64),  // TIM64T
            0x97 => self.set_timer(val, 1024),// T1024T
            _ => {}
        }
    }

    fn set_timer(&mut self, val: u8, interval: u16) {
        *self.riot_timer = val;
        *self.riot_timer_interval = interval;
        *self.riot_timer_counter = 0;
    }
}

/// Tick the RIOT (PIA) timer by one CPU cycle.
/// Once the timer underflows it restarts at 0xFF and then decrements
/// once per CPU cycle regardless of the selected interval.
pub fn tick_riot_timer(
    riot_timer: &mut u8,
    riot_timer_interval: &mut u16,
    riot_timer_counter: &mut u16,
) {
    *riot_timer_counter = riot_timer_counter.wrapping_add(1);
    if *riot_timer_counter >= *riot_timer_interval {
        *riot_timer_counter = 0;
        if *riot_timer == 0 {
            // Underflow: restart at 0xFF, then decrement every cycle.
            *riot_timer = 0xFF;
        } else {
            *riot_timer = riot_timer.wrapping_sub(1);
        }
    }
}
