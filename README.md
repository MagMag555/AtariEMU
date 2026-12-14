# Atari 2600 Emulator

A Rust emulator for the Atari 2600 / VCS, with a cycle-synchronized 6507 CPU,
TIA video, RIOT I/O and two-channel TIA audio. It renders the native 160x192
NTSC framebuffer to a desktop window and ships with a built-in retro console
launcher: a graphical start/pause menu drawn pixel-by-pixel with a 5x7 bitmap
font directly into the same framebuffer (no external GUI library).

## Requirements

- A recent stable Rust toolchain (edition 2021).
- A desktop platform supported by `minifb` and `cpal` (developed and tested on
  Windows). Audio is optional: emulation continues silently if no output device
  is available.

## Build and run

```sh
cargo build --release
cargo run --release
```

Without arguments the emulator opens the **ATARI 2600 CONSOLE** launcher in the
scaled minifb window. Cartridge images are discovered at startup (and whenever
you return to the menu) by recursively scanning the relative folder `ROM/ROMS`,
including any subfolders, for `.bin`, `.a26` and `.rom` files. The list is
sorted alphabetically. Long Atarimania / Rom Hunter collection filenames such
as `Spielname (1980) (Atari) ~.bin` are cleaned up for the list, truncated, and
the currently selected title gently scrolls horizontally when it still does not
fit on the 160-pixel-wide screen.

You can still start a game directly by passing a ROM path on the command line.
Exiting that game with `Esc` or `F10` returns to the console launcher instead of
closing the program:

```sh
cargo run --release -- "ROM/ROMS/Adventure (1980) (Atari) ~.bin"
```

The launcher also exposes `[ KONSOLE BEENDEN ]` as the last selectable entry
(and `Esc` closes the console from the menu).

Supported cartridge sizes are 2 KiB, 4 KiB, 8 KiB, 16 KiB and 32 KiB. 2 KiB
images are mirrored into the upper 4 KiB of cartridge space. Larger images use
the standard Atari bank-switching hotspots:

- **8 KiB (F8):** `$1FF8` selects bank 0, `$1FF9` selects bank 1.
- **16 KiB (F6):** `$1FF6-$1FF9` select banks 0-3.
- **32 KiB (F4):** `$1FF4-$1FFB` select banks 0-7.

Other sizes are rejected with a diagnostic instead of crashing.

Run the regression checks with:

```sh
cargo test
```

## Console menu controls

| Key | Function |
| --- | --- |
| Up / Down arrows | Move through the game list; hold for fast scrolling |
| Page Up / Page Down | Jump one page up or down |
| Home / End | Jump to the first / last entry |
| Enter or Space | Start the selected game |
| Esc | Close the console from the menu |
| Select `[ KONSOLE BEENDEN ]` + Enter | Close the console |

The footer shows the current page and the selected position within the total
number of entries.

## In-game controls

| Key | Function | Hardware effect |
| --- | --- | --- |
| Up arrow | Joystick 0 up | `SWCHA` bit 4 driven low |
| Down arrow | Joystick 0 down | `SWCHA` bit 5 driven low |
| Left arrow | Joystick 0 left | `SWCHA` bit 6 driven low |
| Right arrow | Joystick 0 right | `SWCHA` bit 7 driven low |
| Space | Joystick 0 fire | `INPT4` bit 7 driven low |
| F1 | Game Select | `SWCHB` bit 1 driven low |
| F2 | Game Reset | `SWCHB` bit 0 driven low |
| Esc or F10 | Stop the game and return to the console menu | resets CPU, TIA, RAM and audio |

Returning to the menu power-cycles the console: CPU, TIA, RIOT memory and audio
state are reset, and the ROM folder is scanned again.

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
- **Cartridge mapper:** 2K, 4K, Atari F8 (8K), F6 (16K) and F4 (32K) with
  bank-switching hotspots triggered by reads and writes in cartridge space.
- **Audio:** two TIA channels (AUDC/AUDF/AUDV) synthesized in color-clock time
  and streamed through `cpal` using the output device's native sample rate and
  format.
- **Input:** RIOT `SWCHA`/`SWCHB` ports and TIA `INPT4`/`INPT5` latches.
- **Launcher UI:** a built-in 5x7 bitmap font and immediate-mode renderer draw
  the console menu (rainbow accent stripes, scrolling game list, highlighted
  selection, page/count display and control legend) into the 160x192
  framebuffer.

### Accuracy notes

TIA register writes take effect at the CPU write; the real hardware's
two-color-clock write pipeline, vertical-delay register swaps and HMOVE blanking
delay are not modeled. Frame presentation is driven by the 262-scanline wrap
rather than the VSYNC strobe, so a ROM using unusual vertical timing will still
present one frame per 262 scanlines.

## Credits

- **Atarimania Atari 2600 VCS ROM Collection (Rom Hunter)** -
  <https://www.atarimania.com/machines/atari-2600/roms>
  The bundled `ROM/ROMS` library comes from the Rom Hunter / Atarimania
  collection. Huge thanks to Rom Hunter and Atarimania for preserving and
  documenting Atari 2600 history.
- All original Atari 2600 game titles, artwork and trademarks belong to their
  respective rights holders.

## License

MIT.
