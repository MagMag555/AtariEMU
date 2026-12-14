use std::sync::{Arc, Mutex};

/// Audio sample rate used by the output stream.
pub const AUDIO_SAMPLE_RATE: u32 = 44_100;

/// Maximum number of queued samples to avoid unbounded latency.
pub const MAX_QUEUE_SAMPLES: usize = 4096;

/// Shared audio buffer between the emulator core and the cpal output callback.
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

    /// Drain up to `n` samples into `out`, padding with silence if needed.
    pub fn drain_into(&mut self, out: &mut [f32]) {
        let n = out.len().min(self.samples.len());
        for (i, s) in self.samples.drain(0..n).enumerate() {
            out[i] = s;
        }
        for s in out.iter_mut().skip(n) {
            *s = 0.0;
        }
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// TIA audio channel state (AUDC/AUDF/AUDV registers).
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioChannel {
    pub control: u8,   // AUDC: distortion/waveform select
    pub frequency: u8, // AUDF: frequency divider
    pub volume: u8,    // AUDV: 0-15
}

/// Audio subsystem. Holds TIA audio register state and a shared output buffer.
/// Stage 3 will implement full TIA sound synthesis (polynomial counters, etc.).
pub struct Audio {
    pub channel0: AudioChannel,
    pub channel1: AudioChannel,
    buffer: Arc<Mutex<AudioBuffer>>,
    // Phase accumulators for the simple placeholder waveform generator.
    phase0: f32,
    phase1: f32,
    sample_accum: f32,
    cycles_per_sample: f32,
}

impl Audio {
    pub fn new() -> Self {
        Self {
            channel0: AudioChannel::default(),
            channel1: AudioChannel::default(),
            buffer: Arc::new(Mutex::new(AudioBuffer::new())),
            phase0: 0.0,
            phase1: 0.0,
            sample_accum: 0.0,
            cycles_per_sample: (crate::tia::CPU_CLOCK_HZ as f32) / (AUDIO_SAMPLE_RATE as f32),
        }
    }

    /// Handle a write to an audio-related TIA register ($15-$1A).
    pub fn write_register(&mut self, addr: u16, val: u8) {
        match addr & 0x1F {
            0x15 => self.channel0.control = val & 0x0F,  // AUDC0
            0x16 => self.channel0.frequency = val,         // AUDF0
            0x17 => self.channel0.volume = val & 0x0F,     // AUDV0
            0x18 => self.channel1.control = val & 0x0F,  // AUDC1
            0x19 => self.channel1.frequency = val,         // AUDF1
            0x1A => self.channel1.volume = val & 0x0F,     // AUDV1
            _ => {}
        }
    }

    /// Advance audio synthesis by one CPU cycle. Produces samples at AUDIO_SAMPLE_RATE.
    /// This is a simple placeholder tone generator; Stage 3 replaces with TIA-accurate synthesis.
    pub fn tick_cpu_cycle(&mut self) {
        self.sample_accum += 1.0;
        while self.sample_accum >= self.cycles_per_sample {
            self.sample_accum -= self.cycles_per_sample;
            let sample = self.mix_sample();
            if let Ok(mut buf) = self.buffer.lock() {
                buf.push(sample);
            }
        }
    }

    fn channel_sample(phase: &mut f32, ch: &AudioChannel) -> f32 {
        if ch.volume == 0 {
            return 0.0;
        }
        // Simple square-ish tone based on AUDF divider. Real TIA uses polynomial counters.
        let divider = (ch.frequency as f32) + 1.0;
        let freq = 30_000.0 / divider; // rough approximation
        let inc = freq / (AUDIO_SAMPLE_RATE as f32);
        *phase = (*phase + inc) % 1.0;
        let wave = if *phase < 0.5 { 1.0 } else { -1.0 };
        let vol = (ch.volume as f32) / 15.0;
        wave * vol * 0.3
    }

    fn mix_sample(&mut self) -> f32 {
        let s0 = Self::channel_sample(&mut self.phase0, &self.channel0);
        let s1 = Self::channel_sample(&mut self.phase1, &self.channel1);
        (s0 + s1) * 0.5
    }

    /// Returns a clone of the shared buffer handle for the cpal output stream.
    pub fn shared_buffer(&self) -> Arc<Mutex<AudioBuffer>> {
        Arc::clone(&self.buffer)
    }

    /// Optional: start a cpal output stream. Returns the stream handle which must be kept alive.
    /// If no audio device is available, returns None (emulation continues silently).
    pub fn start_output_stream(&self) -> Option<cpal::Stream> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let config = cpal::StreamConfig {
            channels: 1,
            sample_rate: cpal::SampleRate(AUDIO_SAMPLE_RATE),
            buffer_size: cpal::BufferSize::Default,
        };
        let buffer = self.shared_buffer();
        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                    if let Ok(mut buf) = buffer.lock() {
                        buf.drain_into(data);
                    } else {
                        for s in data.iter_mut() {
                            *s = 0.0;
                        }
                    }
                },
                move |err| {
                    eprintln!("audio stream error: {}", err);
                },
                None,
            )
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
