use std::fs;
use std::path::Path;

/// 128 bytes of RIOT RAM (mirrored in the $0080-$00FF page).
pub const RAM_SIZE: usize = 128;

/// ROM sizes supported by the cartridge mapper.
pub const ROM_2K: usize = 2048;
pub const ROM_4K: usize = 4096;
pub const ROM_8K: usize = 8192;
pub const ROM_16K: usize = 16384;
pub const ROM_32K: usize = 32768;

/// Bank-switching schemes selected from the cartridge size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BankMapper {
    /// Plain 2K / 4K ROM, no switching.
    None,
    /// 8K Atari F8: hotspots $1FF8-$1FF9 select one of two 4K banks.
    F8,
    /// 16K Atari F6: hotspots $1FF6-$1FF9 select one of four 4K banks.
    F6,
    /// 32K Atari F4: hotspots $1FF4-$1FFB select one of eight 4K banks.
    F4,
}

/// Owns all addressable storage: RIOT RAM and cartridge ROM.
/// The 6507 and TIA never own this; they access it through `Bus`.
#[derive(Debug, Clone)]
pub struct Memory {
    ram: [u8; RAM_SIZE],
    rom: Vec<u8>,
    mapper: BankMapper,
    bank: usize,
}

impl Memory {
    pub fn new() -> Self {
        Self {
            ram: [0; RAM_SIZE],
            rom: vec![0; ROM_4K],
            mapper: BankMapper::None,
            bank: 0,
        }
    }

    /// Load a ROM image from disk.
    ///
    /// Supported sizes and mappers:
    /// - 2K: mirrored to 4K, no switching
    /// - 4K: plain ROM, no switching
    /// - 8K: Atari F8 bank switching
    /// - 16K: Atari F6 bank switching
    /// - 32K: Atari F4 bank switching
    pub fn load_rom<P: AsRef<Path>>(&mut self, path: P) -> Result<(), String> {
        let data = fs::read(path.as_ref())
            .map_err(|e| format!("failed to read ROM '{}': {}", path.as_ref().display(), e))?;

        let (rom, mapper) = match data.len() {
            ROM_2K => {
                let mut rom = vec![0u8; ROM_4K];
                rom[..ROM_2K].copy_from_slice(&data);
                rom[ROM_2K..].copy_from_slice(&data);
                (rom, BankMapper::None)
            }
            ROM_4K => (data, BankMapper::None),
            ROM_8K => (data, BankMapper::F8),
            ROM_16K => (data, BankMapper::F6),
            ROM_32K => (data, BankMapper::F4),
            n => {
                return Err(format!(
                    "unsupported ROM size: {} bytes (expected 2048, 4096, 8192, 16384 or 32768)",
                    n
                ));
            }
        };

        self.rom = rom;
        self.mapper = mapper;
        self.bank = self.reset_bank();
        self.ram.fill(0);
        Ok(())
    }

    /// Reset RAM and the selected cartridge bank.
    pub fn reset(&mut self) {
        self.ram.fill(0);
        self.bank = self.reset_bank();
    }

    /// Power-on bank for the detected mapper.
    ///
    /// Standard F8 cartridges use the last (upper) bank as their reset bank;
    /// F6 and F4 cartridges start in bank 0.
    fn reset_bank(&self) -> usize {
        match self.mapper {
            BankMapper::F8 => 1,
            BankMapper::None | BankMapper::F6 | BankMapper::F4 => 0,
        }
    }

    /// Return the bank selected by an access to `addr`, if it is a hotspot.
    fn hotspot_bank(&self, addr: u16) -> Option<usize> {
        match self.mapper {
            BankMapper::None => None,
            BankMapper::F8 => match addr {
                0x1FF8 => Some(0),
                0x1FF9 => Some(1),
                _ => None,
            },
            BankMapper::F6 => match addr {
                0x1FF6..=0x1FF9 => Some((addr - 0x1FF6) as usize),
                _ => None,
            },
            BankMapper::F4 => match addr {
                0x1FF4..=0x1FFB => Some((addr - 0x1FF4) as usize),
                _ => None,
            },
        }
    }

    /// Apply a cartridge access that may hit a bank-switch hotspot.
    /// Both reads and writes trigger the latch on real Atari mappers.
    pub fn write_rom(&mut self, addr: u16, _val: u8) {
        let addr = addr & 0x1FFF;
        if let Some(bank) = self.hotspot_bank(addr) {
            self.bank = bank;
        }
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

    /// Read a byte from cartridge ROM, applying bank-switch hotspots first.
    #[inline]
    pub fn read_rom(&mut self, addr: u16) -> u8 {
        if self.rom.is_empty() {
            return 0xFF;
        }

        let addr = addr & 0x1FFF;
        if let Some(bank) = self.hotspot_bank(addr) {
            self.bank = bank;
        }

        let offset = match self.mapper {
            BankMapper::None => (addr & 0x0FFF) as usize,
            BankMapper::F8 | BankMapper::F6 | BankMapper::F4 => {
                self.bank * ROM_4K + (addr & 0x0FFF) as usize
            }
        };

        let mask = self.rom.len() - 1;
        self.rom[offset & mask]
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
            // Cartridge space: writes still hit bank-switch hotspots on F8/F6/F4.
            self.memory.write_rom(addr, val);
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
        // PIA/port/timer registers live at $0280-$029F and repeat at
        // $02A0-$02FF; A9 and A5..A0 decode the register, other bits mirror.
        match addr & 0x029F {
            0x0280 => *self.riot_swcha, // SWCHA (read)
            0x0281 => 0x00,             // SWACNT (DDR; hardwired input in this skeleton)
            0x0282 => *self.riot_swchb, // SWCHB (read)
            0x0283 => 0x00,             // SWBCNT (hardwired input)
            0x0284 => *self.riot_timer, // INTIM (current timer value)
            0x0285 => 0x00,             // INSTAT (undocumented; always 0 here)
            0x0294..=0x0297 => {
                // Timer interval registers are write-only here; read as 0.
                0x00
            }
            _ => 0x00,
        }
    }

    fn write_pia_io(&mut self, addr: u16, val: u8) {
        // Same $0280-$029F mirror as the read side.
        match addr & 0x029F {
            0x0280 => *self.riot_swcha = val, // SWCHA
            0x0282 => *self.riot_swchb = val, // SWCHB
            0x0294 => self.set_timer(val, 1),   // TIM1T
            0x0295 => self.set_timer(val, 8),   // TIM8T
            0x0296 => self.set_timer(val, 64),  // TIM64T
            0x0297 => self.set_timer(val, 1024),// T1024T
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
