# AtariEMU
An Emulator for playing old Atari games on virtual software, FAST

AtariEMU is a Rust desktop workbench for exploring an Atari 2600 emulator. It uses eframe/egui for the dark desktop UI and keeps the machine core separate from the front end.

## Current implementation

- Native desktop window with a main display, cartridge list, hardware panel, and developer console.
- Loads and switches between 2 KiB and 4 KiB raw ROM images (common extensions: `.bin`, `.a26`, `.rom`).
- 6507 address masking, 128-byte mirrored RAM, TIA/RIOT register storage, CPU register view, frame/scanline counters, reset/pause/resume and basic console commands.
- A subset of documented 6502 instructions is implemented; unsupported opcodes stop execution with an address-bearing error.
- Basic background-color output is connected to COLUBK.

## Run

Install a recent stable Rust toolchain, then:

```sh
cargo run --release
cargo test
```

On Linux, eframe's windowing dependencies may need to be installed by the operating system package manager.

## Console

`help`, `version`, `system info`, `system reset`, `system pause`, `system resume`, `rom info`, `rom unmount`, `cpu registers`, `cpu cycles`, `cpu step`, `tia status`, `tia scanline`, `riot status`, `riot timer`, and `memory read <hex>`.

## Accuracy and scope

This repository is an early, runnable foundation, not a finished or cycle-accurate Atari 2600 emulator. The current CPU does not yet implement the complete 6502 instruction set or per-bus-cycle behavior; the TIA currently outputs a uniform background and does not render playfield/player/missile/ball graphics or collision logic; RIOT timer and I/O behavior are partial; cartridge banking, audio, breakpoints, disassembly, command history/completion, and controller input are not implemented. Consequently many commercial games will not run correctly. The GUI displays only state held by this core and does not fabricate hardware values.

Next development stages: complete opcode and bus-cycle coverage with CPU tests; implement TIA raster objects/collisions and RIOT timer/I/O; add mapper-aware cartridge detection, input and synchronized audio; then expand the debugger and regression suite.
