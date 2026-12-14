use std::sync::{Arc, Mutex};

use crate::tia::TIA_CLOCK_HZ;

/// Audio sample rate used by the output stream.
pub const AUDIO_SAMPLE_RATE: u32 = 44_100;

/// Maximum number of queued samples to avoid unbounded latency.
pub const MAX_QUEUE_SAMPLES: usize = 4096;

/// Shared audio buffer between the emulator core and the cpal output callback.
/// Samples are mono; the output callback expands them to the device channel
/// count when it hands them to Windows.
#[derive(Debug, Default)]
pub struct AudioBuffer {
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn new() -> Self {
        Self {
            samples: Vec::with_capacity(MAX_QUEUE_SAMPLES),
        }
    }

    /// Push a sample (clamped). Drops oldest if over capacity.
    pub fn push(&mut self, sample: f32) {
        if self.samples.len() >= MAX_QUEUE_SAMPLES {
            let drain = self.samples.len() - (MAX_QUEUE_SAMPLES - 1);
            self.samples.drain(0..drain);
        }
        self.samples.push(sample.clamp(-1.0, 1.0));
    }

    /// Drain up to `out.len()` mono samples into `out`, padding with silence.
    pub fn drain_mono(&mut self, out: &mut [f32]) {
        let n = out.len().min(self.samples.len());
        for (i, s) in self.samples.drain(0..n).enumerate() {
            out[i] = s;
        }
        for s in out.iter_mut().skip(n) {
            *s = 0.0;
        }
    }

    /// Drain interleaved frames for a device with `channels` channels.
    pub fn drain_interleaved(&mut self, out: &mut [f32], channels: usize) {
        if channels == 0 {
            out.fill(0.0);
            return;
        }
        let frames = out.len() / channels;
        let n = frames.min(self.samples.len());
        for i in 0..n {
            let s = self.samples[i];
            for c in 0..channels {
                out[i * channels + c] = s;
            }
        }
        for i in n..frames {
            for c in 0..channels {
                out[i * channels + c] = 0.0;
            }
        }
        self.samples.drain(0..n);
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// One of the two independent TIA audio channels.
///
/// The channel implements the AUDF frequency divider, the 5-bit pulse counter,
/// the 4-bit noise LFSR and the AUDC waveform selector. This mirrors the real
/// TIA audio state machine: phase0 advances the divider, phase1 advances the
/// pulse/noise counters, and the instantaneous output is AUDV gated by the
/// pulse counter's low bit.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioChannel {
    // AUDC / AUDF / AUDV register values.
    pub control: u8,   // AUDC: distortion/waveform select (bits 3-0)
    pub frequency: u8, // AUDF: frequency divider reload (bits 4-0)
    pub volume: u8,    // AUDV: 0-15

    clock_enable: bool,
    noise_feedback: bool,
    noise_counter_bit4: bool,
    pulse_counter_hold: bool,

    div_counter: u8,
    pulse_counter: u8,
    noise_counter: u8,
}

impl AudioChannel {
    /// Advance the frequency divider. Called at TIA color clocks 9 and 81.
    fn phase0(&mut self) {
        if self.clock_enable {
            self.noise_counter_bit4 = (self.noise_counter & 0x01) != 0;

            match self.control & 0x03 {
                0x00 | 0x01 => self.pulse_counter_hold = false,
                0x02 => self.pulse_counter_hold = (self.noise_counter & 0x1E) != 0x02,
                0x03 => self.pulse_counter_hold = !self.noise_counter_bit4,
                _ => unreachable!(),
            }

            if (self.control & 0x03) == 0x00 {
                self.noise_feedback = ((self.pulse_counter ^ self.noise_counter) & 0x01) != 0
                    || (self.noise_counter == 0 && self.pulse_counter == 0x0A)
                    || (self.control & 0x0C) == 0;
            } else {
                self.noise_feedback = (((self.noise_counter & 0x04) != 0)
                    ^ ((self.noise_counter & 0x01) != 0))
                    || self.noise_counter == 0;
            }
        }

        self.clock_enable = self.div_counter == self.frequency;
        if self.div_counter == self.frequency || self.div_counter == 0x1F {
            self.div_counter = 0;
        } else {
            self.div_counter += 1;
        }
    }

    /// Advance the pulse and noise counters. Called at TIA color clocks 37 and 149.
    fn phase1(&mut self) {
        if !self.clock_enable {
            return;
        }

        let pulse_feedback = match self.control >> 2 {
            0x00 => {
                (((self.pulse_counter & 0x02) != 0) ^ ((self.pulse_counter & 0x01) != 0))
                    && self.pulse_counter != 0x0A
                    && (self.control & 0x03) != 0
            }
            0x01 => (self.pulse_counter & 0x08) == 0,
            0x02 => !self.noise_counter_bit4,
            0x03 => {
                !(((self.pulse_counter & 0x02) != 0)
                    || (self.pulse_counter & 0x0E) == 0)
            }
            _ => false,
        };

        self.noise_counter >>= 1;
        if self.noise_feedback {
            self.noise_counter |= 0x10;
        }

        if !self.pulse_counter_hold {
            self.pulse_counter = (!(self.pulse_counter >> 1)) & 0x07;
            if pulse_feedback {
                self.pulse_counter |= 0x08;
            }
        }
    }

    /// Instantaneous output: AUDV gated by the low bit of the pulse counter.
    fn actual_volume(&self) -> u8 {
        (self.pulse_counter & 0x01) * self.volume
    }

    fn reset(&mut self) {
        self.control = 0;
        self.frequency = 0;
        self.volume = 0;
        self.clock_enable = false;
        self.noise_feedback = false;
        self.noise_counter_bit4 = false;
        self.pulse_counter_hold = false;
        self.div_counter = 0;
        self.pulse_counter = 0;
        self.noise_counter = 0;
    }
}

/// Audio subsystem: two TIA channels plus a shared output buffer.
pub struct Audio {
    pub channel0: AudioChannel,
    pub channel1: AudioChannel,
    buffer: Arc<Mutex<AudioBuffer>>,

    /// Position within the 228-color-clock scanline (0..227).
    color_clock: u16,

    /// Volume-time accumulators for the current output sample window.
    sum0: f64,
    sum1: f64,
    sum_ct: f64,

    /// Color clocks accumulated toward the next host sample.
    sample_accum: f64,
    /// Host color clocks per output sample (updated to the device rate).
    clocks_per_sample: f64,

    /// One-pole DC blocker state (the real TIA output is AC-coupled).
    dc_in_prev: f32,
    dc_out_prev: f32,
}

impl Audio {
    pub fn new() -> Self {
        Self::with_sample_rate(AUDIO_SAMPLE_RATE as f64)
    }

    fn with_sample_rate(sample_rate: f64) -> Self {
        Self {
            channel0: AudioChannel::default(),
            channel1: AudioChannel::default(),
            buffer: Arc::new(Mutex::new(AudioBuffer::new())),
            color_clock: 0,
            sum0: 0.0,
            sum1: 0.0,
            sum_ct: 0.0,
            sample_accum: 0.0,
            clocks_per_sample: TIA_CLOCK_HZ as f64 / sample_rate,
            dc_in_prev: 0.0,
            dc_out_prev: 0.0,
        }
    }

    /// Reset TIA audio state (not the shared output buffer).
    pub fn reset(&mut self) {
        self.channel0.reset();
        self.channel1.reset();
        self.color_clock = 0;
        self.sum0 = 0.0;
        self.sum1 = 0.0;
        self.sum_ct = 0.0;
        self.sample_accum = 0.0;
        self.dc_in_prev = 0.0;
        self.dc_out_prev = 0.0;
        // Drop any queued samples so returning to the launcher is silent.
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.samples.clear();
        }
    }

    /// Handle a write to an audio-related TIA register ($15-$1A).
    ///
    /// Real TIA map: $15 AUDC0, $16 AUDC1, $17 AUDF0, $18 AUDF1,
    /// $19 AUDV0, $1A AUDV1.
    pub fn write_register(&mut self, addr: u16, val: u8) {
        match addr & 0x1F {
            0x15 => self.channel0.control = val & 0x0F,   // AUDC0
            0x16 => self.channel1.control = val & 0x0F,   // AUDC1
            0x17 => self.channel0.frequency = val & 0x1F, // AUDF0
            0x18 => self.channel1.frequency = val & 0x1F, // AUDF1
            0x19 => self.channel0.volume = val & 0x0F,    // AUDV0
            0x1A => self.channel1.volume = val & 0x0F,    // AUDV1
            _ => {}
        }
    }

    /// Advance audio synthesis by one CPU cycle (three TIA color clocks).
    #[inline]
    pub fn tick_cpu_cycle(&mut self) {
        self.tick_color_clocks(3);
    }

    /// Advance the two-phase TIA audio clock by `clocks` color clocks.
    ///
    /// Phase 0 fires at color clocks 9 and 81, phase 1 at 37 and 149; the
    /// scanline wraps after clock 227. Host samples are emitted at the output
    /// device rate from the accumulated channel volumes.
    fn tick_color_clocks(&mut self, mut clocks: u32) {
        while clocks > 0 {
            let counter = self.color_clock as u32;

            #[derive(Clone, Copy)]
            enum Event {
                Phase0,
                Phase1,
                LineWrap,
            }

            let (to_event, event) = if counter < 10 {
                (10 - counter, Event::Phase0)
            } else if counter < 38 {
                (38 - counter, Event::Phase1)
            } else if counter < 82 {
                (82 - counter, Event::Phase0)
            } else if counter < 150 {
                (150 - counter, Event::Phase1)
            } else {
                (228 - counter, Event::LineWrap)
            };

            let chunk = clocks.min(to_event);

            // Volumes only change on a phase event, so each segment can be
            // accumulated with a single multiply.
            self.sum0 += self.channel0.actual_volume() as f64 * chunk as f64;
            self.sum1 += self.channel1.actual_volume() as f64 * chunk as f64;
            self.sum_ct += chunk as f64;

            self.color_clock += chunk as u16;
            clocks -= chunk;

            // Emit a host sample when enough color clocks have elapsed.
            self.sample_accum += chunk as f64;
            if self.sample_accum >= self.clocks_per_sample && self.sum_ct > 0.0 {
                self.sample_accum -= self.clocks_per_sample;
                let v0 = self.sum0 / self.sum_ct;
                let v1 = self.sum1 / self.sum_ct;
                self.sum0 = 0.0;
                self.sum1 = 0.0;
                self.sum_ct = 0.0;
                self.push_mixed(v0, v1);
            }

            if chunk == to_event {
                match event {
                    Event::Phase0 => {
                        self.channel0.phase0();
                        self.channel1.phase0();
                    }
                    Event::Phase1 => {
                        self.channel0.phase1();
                        self.channel1.phase1();
                    }
                    Event::LineWrap => self.color_clock = 0,
                }
            }
        }
    }

    /// Mix the two channel volumes and push an AC-coupled sample to the queue.
    fn push_mixed(&mut self, v0: f64, v1: f64) {
        // Raw TIA output is a positive 0..30 level; the television/audio path
        // AC-couples it. A one-pole DC blocker removes the offset so silence
        // is really silent and square waves are centered around zero.
        let raw = ((v0 + v1) / 30.0) as f32;
        let y = raw - self.dc_in_prev + 0.995 * self.dc_out_prev;
        self.dc_in_prev = raw;
        self.dc_out_prev = y;
        let out = (y * 0.7).clamp(-1.0, 1.0);

        if let Ok(mut buf) = self.buffer.lock() {
            buf.push(out);
        }
    }

    /// Returns a clone of the shared buffer handle for the cpal output stream.
    pub fn shared_buffer(&self) -> Arc<Mutex<AudioBuffer>> {
        Arc::clone(&self.buffer)
    }

    /// Start a cpal output stream. Returns the stream handle which must be kept
    /// alive. If no audio device is available, returns None (emulation
    /// continues silently).
    ///
    /// The output uses the device's default configuration (sample rate,
    /// channel count and sample format) so it works cleanly on Windows/WASAPI
    /// instead of assuming a mono 44.1 kHz f32 stream.
    pub fn start_output_stream(&mut self) -> Option<cpal::Stream> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let sample_format = supported.sample_format();
        let config = supported.config();

        // Keep synthesis in sync with whatever rate the device actually uses.
        if config.sample_rate.0 != 0 {
            self.clocks_per_sample =
                TIA_CLOCK_HZ as f64 / config.sample_rate.0 as f64;
        }

        let channels = config.channels as usize;
        if channels == 0 {
            // A device reporting zero channels cannot carry audio frames; all
            // output callbacks below divide by the channel count.
            return None;
        }
        let buffer = self.shared_buffer();
        let err_fn = |err| eprintln!("audio stream error: {}", err);

        let stream = match sample_format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                    if let Ok(mut buf) = buffer.lock() {
                        buf.drain_interleaved(data, channels);
                    } else {
                        data.fill(0.0);
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut scratch: Vec<f32> = Vec::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _info: &cpal::OutputCallbackInfo| {
                        let frames = data.len() / channels;
                        scratch.resize(frames, 0.0);
                        if let Ok(mut buf) = buffer.lock() {
                            buf.drain_mono(&mut scratch);
                        } else {
                            scratch.fill(0.0);
                        }
                        for (i, s) in scratch.iter().enumerate() {
                            let v = (*s * i16::MAX as f32) as i16;
                            for c in 0..channels {
                                data[i * channels + c] = v;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I32 => {
                let mut scratch: Vec<f32> = Vec::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [i32], _info: &cpal::OutputCallbackInfo| {
                        let frames = data.len() / channels;
                        scratch.resize(frames, 0.0);
                        if let Ok(mut buf) = buffer.lock() {
                            buf.drain_mono(&mut scratch);
                        } else {
                            scratch.fill(0.0);
                        }
                        for (i, s) in scratch.iter().enumerate() {
                            let v = (*s * i32::MAX as f32) as i32;
                            for c in 0..channels {
                                data[i * channels + c] = v;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let mut scratch: Vec<f32> = Vec::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _info: &cpal::OutputCallbackInfo| {
                        let frames = data.len() / channels;
                        scratch.resize(frames, 0.0);
                        if let Ok(mut buf) = buffer.lock() {
                            buf.drain_mono(&mut scratch);
                        } else {
                            scratch.fill(0.0);
                        }
                        for (i, s) in scratch.iter().enumerate() {
                            let v = ((*s * 0.5 + 0.5) * u16::MAX as f32) as u16;
                            for c in 0..channels {
                                data[i * channels + c] = v;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            _ => return None,
        }
        .ok()?;

        stream.play().ok()?;
        Some(stream)
    }
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}
