# Architecture

The crate is a single binary (`src/main.rs`) with four hardware modules and two
front-end UI modules:

- `src/cpu.rs` — MOS 6507 CPU: registers, documented 6502 opcodes, addressing
  modes and cycle counts. All bus traffic goes through `memory::Bus`.
- `src/memory.rs` — cartridge ROM (2/4 KiB plain, 8 KiB F8, 16 KiB F6, 32 KiB
  F4 bank switching), 128-byte RIOT RAM, the address decoder, 6532 timer
  registers and the short-lived `Bus` that bundles mutable access to the CPU's
  peripheral state.
- `src/tia.rs` — TIA registers, the 228-color-clock / 262-scanline timing model,
  raster rendering of playfield/players/missiles/ball and collision latches.
- `src/audio.rs` — two-channel TIA sound synthesis and `cpal` output streaming
  with a shared sample buffer.
- `src/font.rs` — built-in 5x7 bitmap font used by the console menu.
- `src/menu.rs` — recursive `ROM/ROMS` scanner, Atarimania filename cleanup and
  the 160x192 console launcher renderer.

`src/main.rs` owns the `Atari2600` system and the launcher/game state machine.
The menu scans `ROM/ROMS` for `.bin`, `.a26` and `.rom` files, handles arrow-key
navigation (including hold-to-repeat fast scrolling), and starts the selected
cartridge or exits. During a game, the master loop runs one CPU instruction at
a time, advancing the TIA by three color clocks per CPU cycle (and the RIOT
timer and audio by one cycle). WSYNC stalls are serviced in the same loop so
audio and video stay phase-aligned. Frames are presented through `minifb`;
input is polled once per emulated frame. Pressing `Esc` or `F10` while a game
is running power-cycles CPU/TIA/memory/audio and returns to the launcher.
