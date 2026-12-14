# HANDOFF — Stage 2 (Core Hardware)

## What Stage 2 built
A complete Stage 1 skeleton with the Stage 2 core hardware implemented:
- Full MOS 6507 CPU dispatch (all official opcodes, addressing modes, cycle
  counts including page-crossing penalties, and status flags N/Z/I/D/B/U/V/C).
- BCD decimal mode for ADC/SBC (D flag) and correct CMP carry/overflow flags.
- Correct PIA (RIOT successor) memory map: 128 bytes of RAM at $0080-$00FF,
  SWCHA at $0280, SWCHB at $0282, INTIM at $0284, timer interval registers
  TIM1T/TIM8T/TIM64T/T1024T at $0294-$0297, and the PIA timer decrement rules.
- TIA video: correct register map ($00-$2C writes, $30-$3D reads), playfield
  bit ordering (PF0/PF1/PF2, REF/mirror mode, score mode), players (2) with
  NUSIZ number/size and GRP shape, missiles (2) via ENAM, ball via ENABL,
  CTRLPF priority (bit 2) and ball size, HMP/HMOVE horizontal motion,
  RESPx reset strobes, and the 15 hardware collision latches
  (CXM0P/CXM1P/CXP0FB/CXP1FB/CXM0FB/CXM1FB/CXBLPF/CXPPMM).
- The 128-color NTSC palette (`ntsc_to_argb`).
- `cargo check` passes with no warnings.

## Crate / modules
- `Cargo.toml` — `minifb = "0.27"`, `cpal = "0.15"`.
- `src/main.rs` — system (`Atari2600`), master clock loop, minifb window,
  CLI ROM loading (`cargo run --release -- rom.bin`).
- `src/cpu.rs` — MOS 6507 CPU.
- `src/memory.rs` — cartridge ROM, PIA RAM, bus/address decoding, PIA timer.
- `src/tia.rs` — TIA registers/state, timing, scanline rendering.
- `src/audio.rs` — TIA audio register state + cpal stream hookup.

## Exact struct/enum names and public methods

### `main.rs`
- `pub struct Atari2600 { pub cpu: Cpu6507, pub memory: Memory, pub tia: Tia, pub audio: Audio, pub riot_timer: u8, pub riot_timer_interval: u16, pub riot_timer_counter: u16, pub riot_swcha: u8, pub riot_swchb: u8 }`
- `impl Atari2600`
  - `pub fn new() -> Self`
  - `pub fn load_rom(&mut self, path: &std::path::Path) -> Result<(), String>`
  - `pub fn reset(&mut self)`
  - `pub fn step_cpu_instruction(&mut self) -> u8`
  - `pub fn run_frame(&mut self) -> u32`
  - `pub fn update_input(&mut self, window: &minifb::Window)`
- `fn parse_rom_path() -> Result<PathBuf, String>`

### `cpu.rs`
- `pub struct Cpu6507 { pub a: u8, pub x: u8, pub y: u8, pub sp: u8, pub pc: u16, pub status: u8, pub cycles: u64, pub halted: bool }`
- `pub const FLAG_C/Z/I/D/B/U/V/N: u8`
- `pub enum AddressingMode { Implied, Accumulator, Immediate, ZeroPage, ZeroPageX, ZeroPageY, Relative, Absolute, AbsoluteX, AbsoluteY, Indirect, IndexedIndirectX, IndirectIndexedY }`
- `impl Cpu6507`
  - `pub fn new() -> Self`
  - `pub fn reset(&mut self, bus: &mut Bus)`
  - `pub fn step(&mut self, bus: &mut Bus) -> u8`
  - private: fetch/read/write/push/pop/addr/branch/alu (adc/sbc/cmp_reg/shifts), execute dispatch.

### `memory.rs`
- `pub const RAM_SIZE: usize = 128; pub const ROM_2K: usize = 2048; pub const ROM_4K: usize = 4096;`
- `pub struct Memory { /* ram: [u8;128], rom: Vec<u8> */ }`
- `impl Memory`: `new`, `load_rom`, `read_ram`, `write_ram`, `read_rom`, `rom_len`, `ram`.
- `pub struct Bus<'a> { pub memory: &'a mut Memory, pub tia: &'a mut crate::tia::Tia, pub audio: &'a mut crate::audio::Audio, pub riot_swcha: &'a mut u8, pub riot_swchb: &'a mut u8, pub riot_timer: &'a mut u8, pub riot_timer_interval: &'a mut u16, pub riot_timer_counter: &'a mut u16 }`
- `impl Bus`: `read` / `write` with the 13-bit decode:
  - A12=1 → ROM (reads only).
  - A7=0 → TIA (writes $00-$2C; reads $30-$3D, mirrored at $00-$0D).
  - A7=1, A9=0 → PIA RAM (128 bytes, 7-bit mirror).
  - A7=1, A9=1 → PIA I/O: SWCHA $0280, SWCHB $0282, INTIM $0284; timer set registers $0294-$0297.
- `pub fn tick_riot_timer(riot_timer: &mut u8, riot_timer_interval: &mut u16, riot_timer_counter: &mut u16)` — call once per CPU cycle.

### `tia.rs`
- Constants: `TIA_CLOCK_HZ`, `CPU_CLOCK_HZ`, `COLOR_CLOCKS_PER_CPU_CYCLE` (3), `CLOCKS_PER_SCANLINE` (228), `SCANLINES_PER_FRAME` (262), `VISIBLE_WIDTH` (160), `VISIBLE_HEIGHT` (192).
- `pub mod reg { ... }` (write registers $00-$2C incl. GRP0/GRP1 $1B/$1C, ENAM0/1 $1D/$1E, ENABL $1F, HMP/HMM/HMBL $20-$24, VDELP $25-$27, RESMP $28/$29, HMOVE $2A, HMCLR $2B, CXCLR $2C) and `pub mod read_reg { ... }` ($30-$3D).
- `pub struct Tia { /* framebuffer, color_clock, scanline, frame, vsync, vblank, wsync, colubk/colupf/colup0/colup1, pf0/pf1/pf2/ctrlpf, nusiz0/nusiz1, grp0/grp1, enam0/enam1/enabl, refp0/refp1, vdelp0/vdelp1/vdelbl, hmp0/hmp1/hmm0/hmm1/hmbl, player_x/missile_x/ball_x, player_y/missile_y/ball_y, collision latches cxm0p/cxm1p/cxp0fb/cxp1fb/cxm0fb/cxm1fb/cxblpf/cxppmm, inpt4/inpt5, frame_ready, reset_pending */ }`
- `impl Tia`: `new`, `reset`, `write`, `read`, `tick`, `cpu_halted`, `take_frame_ready`, `update_collisions`.
- Rendering helpers (private): `playfield_bit`, `playfield_bit_at`, `nusiz_width`, `ball_width`, `object_pixel`, `render_pixel`.
- `pub fn ntsc_to_argb(color: u8) -> u32`.

### `audio.rs`
Unchanged from Stage 1 (AudioBuffer, AudioChannel, Audio with `new`, `write_register`, `tick_cpu_cycle`, `shared_buffer`, `start_output_stream`).

## Data flow (borrow-checker safe)
1. `Atari2600` owns `cpu, memory, tia, audio, riot_*`. No component owns another.
2. Per CPU instruction, a short-lived `Bus<'a>` borrows the owned components mutably;
   `let cycles = self.cpu.step(&mut bus);`
3. After `step` returns, the bus borrow ends. Then the system ticks
   `tia.tick()` `cycles*3` times (3 TIA color clocks per CPU cycle) and
   `tick_riot_timer` + `audio.tick_cpu_cycle()` `cycles` times.
4. `Bus::read/write` performs the 13-bit address decode.

## Master clock synchronization (unchanged)
- CPU 1.193182 MHz, TIA 3.579545 MHz, ratio 1:3 (`COLOR_CLOCKS_PER_CPU_CYCLE = 3`).
- 228 TIA color clocks per scanline, 262 NTSC scanlines per frame.
- WSYNC halts the CPU; the system continues ticking TIA/RIOT/audio in CPU-cycle
  chunks until the end of the scanline.

## main.rs loop notes (Stage 2)
- Framebuffer polling: give the minifb window the `tia.framebuffer`
  (160x192, 32-bit ARGB) via `window.update_with_buffer(&atari.tia.framebuffer, VISIBLE_WIDTH, VISIBLE_HEIGHT)` each frame.
- Audio: the cpal output stream pulls samples from the shared `AudioBuffer`
  (`Audio::shared_buffer()`); call `audio.tick_cpu_cycle()` once per CPU cycle
  from the system clock loop.
- Input pins: `Atari2600::update_input` maps keys to `riot_swcha`
  (bits 4-7 = up/down/left/right for P0, bits 0-3 for P1), `riot_swchb`
  (bit 0 reset, bit 1 select), and TIA input ports `inpt4`/`inpt5`
  (bit 7 pressed = 0).

## Stage 2 implementation notes
- CPU: cycle counts follow the 6502/6507 table (implied/immediate/accumulator
  = 2, zero page = 3, zero page+X/Y = 4, absolute = 4, absolute+X/Y = 5,
  indirect = 5, (i,X) = 6, (i),Y = 5), with +1 for page-crossing on
  absolute/indexed modes and branch target page changes.
- ADC/SBC: when the D (decimal) flag is set, ADC/SBC use BCD arithmetic;
  otherwise binary.
- TIA playfield: 40 dots (4 pixels each); bits 0-3 from PF0 bits 4-7,
  bits 4-11 from PF1 bits 7-0, bits 12-19 from PF2 bits 0-7; right half is
  mirrored when CTRLPF.0 (REF) is set.
- TIA priority: CTRLPF.2 (above players) changes the ordering so playfield
  and ball take precedence over players/missiles.
- Collision latches are refreshed via `Tia::update_collisions()` (called
  from `Atari2600::run_frame`).
