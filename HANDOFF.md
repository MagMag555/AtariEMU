# HANDOFF — Stage 3 (Systems & IO Integration)

## What Stage 3 built
Stage 3 wires the Stage 2 core hardware into a playable Windows desktop
application:
- `minifb` window displaying the 160x192 NTSC framebuffer scaled 4x to a
  640x768 window (`Scale::X4`, `resize: false`) and locked to 60 FPS with
  `window.set_target_fps(60)`. The old manual frame-sleep loop was removed.
- Keyboard input:
  - Arrow keys -> Joystick 0 directions on SWCHA bits 4-7 (active low):
    Up = bit 4, Down = bit 5, Left = bit 6, Right = bit 7.
  - Space -> Joystick 0 Fire (`TIA INPT4` bit 7, active low).
  - F1 -> Game Select (`SWCHB` bit 1, active low).
  - F2 -> Game Reset (`SWCHB` bit 0, active low).
  - Esc -> quit.
- Real 2-channel TIA audio synthesis in `src/audio.rs`:
  - Correct TIA audio register map.
  - Per-channel AUDF frequency divider, 5-bit pulse counter, 4-bit noise
    LFSR, AUDC waveform selector, and AUDV volume gating.
  - Two-phase TIA audio clock (phase0/phase1) driven in color-clock time.
  - Output stream negotiated from the Windows device's default cpal config
    (sample rate, channel count, sample format) instead of assuming mono
    44.1 kHz f32.
- `Audio::reset()` is now called from `Atari2600::reset()` alongside TIA/RIOT
  reset so audio clock phase stays aligned with TIA color clocks.
- `cargo build --release` compiles cleanly with no warnings.

## Crate / modules
- `Cargo.toml` — `minifb = "0.27"`, `cpal = "0.15"`.
- `src/main.rs` — system (`Atari2600`), master clock loop, minifb window,
  keyboard mapping, CLI ROM loading (`cargo run --release -- rom.bin`).
- `src/cpu.rs` — MOS 6507 CPU.
- `src/memory.rs` — cartridge ROM, PIA RAM, bus/address decoding, PIA timer,
  TIA register forwarding (including audio $15-$1A -> `Audio::write_register`).
- `src/tia.rs` — TIA registers/state, timing, scanline rendering, collisions.
- `src/audio.rs` — TIA audio synthesis, shared sample buffer, cpal output.

## Exact struct/enum names and public methods

### `main.rs`
- `pub struct Atari2600 { pub cpu: Cpu6507, pub memory: Memory, pub tia: Tia, pub audio: Audio, pub riot_timer: u8, pub riot_timer_interval: u16, pub riot_timer_counter: u16, pub riot_swcha: u8, pub riot_swchb: u8 }`
- `impl Atari2600`
  - `pub fn new() -> Self`
  - `pub fn load_rom(&mut self, path: &std::path::Path) -> Result<(), String>`
  - `pub fn reset(&mut self)` — resets TIA, audio, RIOT and CPU.
  - `pub fn step_cpu_instruction(&mut self) -> u8`
  - `pub fn run_frame(&mut self) -> u32`
  - `pub fn update_input(&mut self, window: &minifb::Window)`
- `fn parse_rom_path() -> Result<PathBuf, String>`

### `cpu.rs` / `memory.rs` / `tia.rs`
Unchanged public contracts from Stage 2. Notable constants in `tia.rs`:
`TIA_CLOCK_HZ` (3,579,545), `CPU_CLOCK_HZ` (1,193,182),
`COLOR_CLOCKS_PER_CPU_CYCLE` (3), `CLOCKS_PER_SCANLINE` (228),
`SCANLINES_PER_FRAME` (262), `VISIBLE_WIDTH` (160), `VISIBLE_HEIGHT` (192).

### `audio.rs`
- `pub const AUDIO_SAMPLE_RATE: u32 = 44_100;`
- `pub const MAX_QUEUE_SAMPLES: usize = 4096;`
- `pub struct AudioBuffer { pub samples: Vec<f32> }` (mono samples)
  - `pub fn new() -> Self`
  - `pub fn push(&mut self, sample: f32)`
  - `pub fn drain_mono(&mut self, out: &mut [f32])`
  - `pub fn drain_interleaved(&mut self, out: &mut [f32], channels: usize)`
  - `pub fn len(&self) -> usize`, `pub fn is_empty(&self) -> bool`
- `pub struct AudioChannel { pub control: u8, pub frequency: u8, pub volume: u8, /* private clock/counter state */ }`
  - private `phase0()`, `phase1()`, `actual_volume()`, `reset()`.
- `pub struct Audio { pub channel0: AudioChannel, pub channel1: AudioChannel, /* private clock/accum/filter/buffer state */ }`
  - `pub fn new() -> Self`
  - `pub fn reset(&mut self)`
  - `pub fn write_register(&mut self, addr: u16, val: u8)`
  - `pub fn tick_cpu_cycle(&mut self)` — advances audio by 3 TIA color clocks.
  - `pub fn shared_buffer(&self) -> Arc<Mutex<AudioBuffer>>`
  - `pub fn start_output_stream(&mut self) -> Option<cpal::Stream>` — NOTE:
    now takes `&mut self` because it syncs `clocks_per_sample` to the device's
    actual sample rate.

## TIA audio implementation details
- **Register map (real TIA, verified against Stage 2 `tia::reg` constants):**
  - `$15` AUDC0, `$16` AUDC1
  - `$17` AUDF0, `$18` AUDF1
  - `$19` AUDV0, `$1A` AUDV1
  - Stage 1's placeholder `audio.rs` had these interleaved incorrectly
    (AUDC0/AUDF0/AUDV0/AUDC1...); Stage 3 fixed it.
- **Clock model:** `tick_cpu_cycle()` calls `tick_color_clocks(3)`. Audio keeps
  its own 228-count `color_clock` starting at 0 on reset. Phase0 fires at
  color clocks 9 and 81; phase1 fires at 37 and 149; line wrap at 228.
  This is aligned to the TIA scanline clock as long as audio is ticked once
  per CPU cycle with 3 color clocks per tick (which `Atari2600` does in both
  normal instruction steps and WSYNC stalls).
- **Channel state machine:** ported from the documented Stella TIA audio
  channel model: AUDC bits 0-1 control pulse-counter hold/noise feedback and
  AUDC bits 2-3 control pulse feedback; the 5-bit pulse counter's low bit
  gates AUDV, and the 4-bit noise LFSR uses the AUDC-selected feedback.
- **Sample output:** volumes are averaged over the color clocks since the last
  host sample; samples are emitted when `sample_accum >= clocks_per_sample`.
  `clocks_per_sample = TIA_CLOCK_HZ / device_sample_rate`, and is updated when
  `start_output_stream` opens the device. Default rate is 44.1 kHz.
- **Mixing / AC coupling:** raw level is `(vol0 + vol1) / 30`, then passed
  through a one-pole DC blocker (`y = x - prev_x + 0.995*prev_y`) and scaled by
  0.7, because real TIA output is AC-coupled to the TV/audio path.
- **Output formats:** cpal callback handles F32, I16, I32, and U16 device
  formats; mono samples are duplicated across all device channels. If the
  default config format is unsupported, `start_output_stream` returns `None`
  and emulation continues silently.

## Main loop / window notes
- Window title: `Atari 2600 Emulator`.
- Window options: `scale: Scale::X4`, `scale_mode: ScaleMode::AspectRatioStretch`,
  `resize: false`. 160x192 * 4 = 640x768.
- `window.set_target_fps(60)` is the sole frame limiter; the Stage 1 manual
  `thread::sleep` pacing was removed to avoid double-throttling.
- `window.update_with_buffer(&atari.tia.framebuffer, VISIBLE_WIDTH, VISIBLE_HEIGHT)`
  presents each emulated frame.
- `_audio_stream` is held alive for the lifetime of `main`; dropping it stops
  audio output.

## Quirks / edge cases / areas for Stage 4 to double-check
1. **Audio register order on real hardware:** verify against your reference
   spec that `$15/$16 = AUDC0/1`, `$17/$18 = AUDF0/1`, `$19/$1A = AUDV0/1`.
   Stage 2's TIA constants (`AUDC0=0x15`, `AUDF0=0x17`, `AUDV0=0x19`) agree
   with Stage 3's `audio.rs`. If any ROM sounds wrong, this map and the
   AUDF divider reload (`div_counter == audf`) are the first things to check.
2. **Audio/TIA clock alignment:** audio's internal 228-clock counter and TIA's
   `color_clock` both reset to 0 in `Atari2600::reset`. Any future code path
   that ticks TIA without calling `audio.tick_cpu_cycle()` (or vice versa) will
   shift the audio phase relative to the scanline. Also verify WSYNC stalls
   tick both consistently.
3. **Buffer underrun / latency:** the shared buffer holds up to 4096 mono
   samples (~93 ms at 44.1 kHz) and drops oldest when full. If audio crackles
   on slower Windows machines or after pause/focus loss, check queue depth,
   device buffer size, and whether emulation is keeping real-time pace.
4. **Device sample rate and format:** `start_output_stream` uses the default
   output config rather than forcing 44.1 kHz. Synthesis adapts via
   `clocks_per_sample`, but the 44.1 kHz `AUDIO_SAMPLE_RATE` constant is only a
   default for `Audio::new()`. If a device exposes an unsupported sample
   format, audio silently disables — add a fallback config search if needed.
5. **DC blocker transient:** the one-pole filter starts at zero, so there can
   be a brief click/thump on the first non-silent sound after reset. Tune the
   0.995 coefficient / startup state if audible.
6. **Frame pacing vs NTSC timing:** presentation is locked to a flat 60 FPS,
   while real NTSC is ~59.94 Hz (262 scanlines). Over long sessions emulation
   may run slightly fast relative to audio; Stage 4 may want frame-time-based
   pacing or 59.94 Hz pacing.
7. **Keyboard mapping:** F1 = Select (SWCHB bit 1), F2 = Reset (SWCHB bit 0),
   arrows = SWCHA bits 4-7, Space = INPT4 bit 7, all active low. Stage 4
   should verify game ROMs that poll `SWCHB` for TV type/color vs B&W (reset
   value is currently `0x0B`) and that F1/F2 are not intercepted by Windows.
8. **Input polling:** `update_input` is called once per emulated frame, so very
   short key taps between frames could be missed; consider `is_key_pressed`
   edge latching in Stage 4 if menus feel unresponsive.
9. **No unit tests:** per Stage 3 instructions, no tests were added. Stage 4
   validation should be manual/ROM-based plus any integration checks required
   by the next prompt.
10. **Framebuffer area:** TIA renders scanlines 40-231 into the 160x192
    framebuffer; if a ROM switches to non-standard vertical timing or VSYNC
    handling, check `frame_ready` and the visible window in `tia.rs`.
