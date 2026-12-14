# Atari 2600 Emulator

A Rust emulator for the Atari 2600 / VCS, with cycle-synchronized 6507 CPU,
TIA video, RIOT I/O and two-channel TIA audio. It renders the native 160x192
NTSC framebuffer to a desktop window and plays raw 2 KiB / 4 KiB cartridge
images.

## Requirements

- A recent stable Rust toolchain (edition 2021).
- A desktop platform supported by `minifb` and `cpal` (developed and tested on
  Windows). Audio is optional: emulation continues silently if no output device
  is available.

## Build and run

```sh
cargo build --release
cargo run --release -- path/to/game.bin
```

The ROM argument is required. Supported images are raw, headerless 2 KiB or
4 KiB files (common extensions `.bin`, `.a26`, `.rom`). A 2 KiB image is
mirrored into the upper 4 KiB of cartridge space. Other sizes are rejected with
a diagnostic instead of crashing.

Run the regression checks with:

```sh
cargo test
```

## Keyboard controls

| Key | Function | Hardware effect |
| --- | --- | --- |
| Up arrow | Joystick 0 up | `SWCHA` bit 4 driven low |
| Down arrow | Joystick 0 down | `SWCHA` bit 5 driven low |
| Left arrow | Joystick 0 left | `SWCHA` bit 6 driven low |
| Right arrow | Joystick 0 right | `SWCHA` bit 7 driven low |
| Space | Joystick 0 fire | `INPT4` bit 7 driven low |
| F1 | Game Select | `SWCHB` bit 1 driven low |
| F2 | Game Reset | `SWCHB` bit 0 driven low |
| Esc | Quit | closes the window |

The controller and console switch ports are active low: a pressed direction or
button reads as `0`, released reads as `1`. `SWCHB` bit 3 is set for color TV.

## Hardware model

- **CPU:** MOS 6507 (6502 core, 13-bit address bus) with the documented
  instruction set. WSYNC halts instruction issue until the end of the current
  scanline; the TIA, RIOT timer and audio keep advancing during the stall.
- **Master clock:** one CPU cycle is three TIA color clocks. A scanline is
  exactly 228 color clocks and a frame is exactly 262 scanlines, giving
  59.94 Hz NTSC (3,579,545 Hz color-clock rate).
- **Video:** TIA playfield, players, missiles and ball with NTSC colors,
  reflection, vertical-delay flags, horizontal motion and collision latches.
  Visible lines 40-231 are written to a 160x192 ARGB framebuffer and presented
  at 4x scale (640x768).
- **Audio:** two TIA channels (AUDC/AUDF/AUDV) synthesized in color-clock time
  and streamed through `cpal` using the output device's native sample rate and
  format.
- **Input:** RIOT `SWCHA`/`SWCHB` ports and TIA `INPT4`/`INPT5` latches.

### Accuracy notes

TIA register writes take effect at the CPU write; the real hardware's
two-color-clock write pipeline, vertical-delay register swaps and HMOVE blanking
delay are not modeled. Frame presentation is driven by the 262-scanline wrap
rather than the VSYNC strobe, so a ROM using unusual vertical timing will still
present one frame per 262 scanlines.

## License

MIT.
