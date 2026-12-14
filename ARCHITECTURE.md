# Architecture

The crate is a single binary (`src/main.rs`) with four hardware modules:

- `src/cpu.rs` — MOS 6507 CPU: registers, documented 6502 opcodes, addressing
  modes and cycle counts. All bus traffic goes through `memory::Bus`.
- `src/memory.rs` — cartridge ROM (2/4 KiB, mirrored), 128-byte RIOT RAM, the
  address decoder, 6532 timer registers and the short-lived `Bus` that bundles
  mutable access to the CPU's peripheral state.
- `src/tia.rs` — TIA registers, the 228-color-clock / 262-scanline timing model,
  raster rendering of playfield/players/missiles/ball and collision latches.
- `src/audio.rs` — two-channel TIA sound synthesis and `cpal` output streaming
  with a shared sample buffer.

`src/main.rs` owns the `Atari2600` system. Its master loop runs one CPU
instruction at a time, advancing the TIA by three color clocks per CPU cycle
(and the RIOT timer and audio by one cycle). WSYNC stalls are serviced in the
same loop so audio and video stay phase-aligned. Frames are presented through
`minifb`; input is polled once per emulated frame.
