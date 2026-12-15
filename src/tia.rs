/// NTSC timing constants (TIA color clocks)
pub const TIA_CLOCK_HZ: u32 = 3_579_545;
pub const CPU_CLOCK_HZ: u32 = 1_193_182; // TIA / 3
pub const COLOR_CLOCKS_PER_CPU_CYCLE: u16 = 3;
pub const CLOCKS_PER_SCANLINE: u16 = 228;
pub const SCANLINES_PER_FRAME: u16 = 262; // NTSC
pub const VISIBLE_WIDTH: usize = 160;
pub const VISIBLE_HEIGHT: usize = 192;

/// TIA write register addresses (low 6 bits used; mirrors apply)
pub mod reg {
    pub const VSYNC: u16 = 0x00;
    pub const VBLANK: u16 = 0x01;
    pub const WSYNC: u16 = 0x02;
    pub const RSYNC: u16 = 0x03;
    pub const NUSIZ0: u16 = 0x04;
    pub const NUSIZ1: u16 = 0x05;
    pub const COLUP0: u16 = 0x06;
    pub const COLUP1: u16 = 0x07;
    pub const COLUPF: u16 = 0x08;
    pub const COLUBK: u16 = 0x09;
    pub const CTRLPF: u16 = 0x0A;
    pub const REFP0: u16 = 0x0B;
    pub const REFP1: u16 = 0x0C;
    pub const PF0: u16 = 0x0D;
    pub const PF1: u16 = 0x0E;
    pub const PF2: u16 = 0x0F;
    pub const RESP0: u16 = 0x10;
    pub const RESP1: u16 = 0x11;
    pub const RESM0: u16 = 0x12;
    pub const RESM1: u16 = 0x13;
    pub const RESBL: u16 = 0x14;
    pub const AUDC0: u16 = 0x15;
    pub const AUDC1: u16 = 0x16;
    pub const AUDF0: u16 = 0x17;
    pub const AUDF1: u16 = 0x18;
    pub const AUDV0: u16 = 0x19;
    pub const AUDV1: u16 = 0x1A;
    pub const GRP0: u16 = 0x1B;
    pub const GRP1: u16 = 0x1C;
    pub const ENAM0: u16 = 0x1D;
    pub const ENAM1: u16 = 0x1E;
    pub const ENABL: u16 = 0x1F;
    pub const HMP0: u16 = 0x20;
    pub const HMP1: u16 = 0x21;
    pub const HMM0: u16 = 0x22;
    pub const HMM1: u16 = 0x23;
    pub const HMBL: u16 = 0x24;
    pub const VDELP0: u16 = 0x25;
    pub const VDELP1: u16 = 0x26;
    pub const VDELBL: u16 = 0x27;
    pub const RESMP0: u16 = 0x28;
    pub const RESMP1: u16 = 0x29;
    pub const HMOVE: u16 = 0x2A;
    pub const HMCLR: u16 = 0x2B;
    pub const CXCLR: u16 = 0x2C;
}

/// TIA read register addresses
pub mod read_reg {
    pub const CXM0P: u16 = 0x30;
    pub const CXM1P: u16 = 0x31;
    pub const CXP0FB: u16 = 0x32;
    pub const CXP1FB: u16 = 0x33;
    pub const CXM0FB: u16 = 0x34;
    pub const CXM1FB: u16 = 0x35;
    pub const CXBLPF: u16 = 0x36;
    pub const CXPPMM: u16 = 0x37;
    pub const INPT0: u16 = 0x38;
    pub const INPT1: u16 = 0x39;
    pub const INPT2: u16 = 0x3A;
    pub const INPT3: u16 = 0x3B;
    pub const INPT4: u16 = 0x3C;
    pub const INPT5: u16 = 0x3D;
}

/// Television Interface Adapter (TIA).
/// Owns the framebuffer and all TIA register state. The CPU accesses it via `Bus`.
#[derive(Debug, Clone)]
pub struct Tia {
    /// 32-bit ARGB framebuffer (0xAARRGGBB) for minifb.
    pub framebuffer: [u32; VISIBLE_WIDTH * VISIBLE_HEIGHT],

    // Timing
    pub color_clock: u16, // 0..227 within scanline
    pub scanline: u16,    // 0..261 within frame
    pub frame: u64,

    // Control state
    pub vsync: bool,
    pub vblank: bool,
    pub wsync: bool, // CPU halted until end of scanline when set

    // Colors (NTSC palette index in high 7 bits; low bit unused)
    pub colubk: u8,
    pub colupf: u8,
    pub colup0: u8,
    pub colup1: u8,

    // Playfield registers
    pub pf0: u8,
    pub pf1: u8,
    pub pf2: u8,
    pub ctrlpf: u8,

    // Player/missile/ball configuration
    pub nusiz0: u8,
    pub nusiz1: u8,
    pub grp0: u8,
    pub grp1: u8,
    pub enam0: bool,
    pub enam1: bool,
    pub enabl: bool,

    // Reflection
    pub refp0: bool,
    pub refp1: bool,

    // Vertical delay (GRP update delay)
    pub vdelp0: bool,
    pub vdelp1: bool,
    pub vdelbl: bool,

    // Horizontal motion registers (signed, -8..+7)
    pub hmp0: i8,
    pub hmp1: i8,
    pub hmm0: i8,
    pub hmm1: i8,
    pub hmbl: i8,

    // Object horizontal positions (0..159)
    pub player_x: [u16; 2],
    pub missile_x: [u16; 2],
    pub ball_x: u16,
    // Object vertical positions (top row of the 8-line sprite area)
    pub player_y: [u16; 2],
    pub missile_y: [u16; 2],
    pub ball_y: u16,

    // Collision latches
    pub cxm0p: u8,
    pub cxm1p: u8,
    pub cxp0fb: u8,
    pub cxp1fb: u8,
    pub cxm0fb: u8,
    pub cxm1fb: u8,
    pub cxblpf: u8,
    pub cxppmm: u8,

    // Input ports (active low bits)
    pub inpt4: u8,
    pub inpt5: u8,

    // Frame readiness flag for the front-end
    pub frame_ready: bool,

    // Whether a VSYNC pulse has been seen since the last 262-scanline wrap.
    // A kernel that drives VSYNC owns the frame boundary; the wrap is only a
    // fallback for code that never strobes VSYNC. This prevents two
    // frame-ready signals for the same frame.
    vsync_seen: bool,

    // Reset strobes (apply at the next horizontal blank).
    // Each entry holds the reset position written to the RESP/RESM/RESBL
    // register (0=P0, 1=P1, 2=M0, 3=M1, 4=BL).
    pub reset_pending: [Option<u8>; 5], // 0=P0, 1=P1, 2=M0, 3=M1, 4=BL
    // Missiles whose horizontal position is locked to their player's
    // center (RESMP0/RESMP1 bit 1).
    missile_locked: [bool; 2],
}

impl Tia {
    pub fn new() -> Self {
        Self {
            framebuffer: [0xFF00_0000; VISIBLE_WIDTH * VISIBLE_HEIGHT],
            color_clock: 0,
            scanline: 0,
            frame: 0,
            vsync: false,
            vblank: false,
            wsync: false,
            colubk: 0,
            colupf: 0,
            colup0: 0,
            colup1: 0,
            pf0: 0,
            pf1: 0,
            pf2: 0,
            ctrlpf: 0,
            nusiz0: 0,
            nusiz1: 0,
            grp0: 0,
            grp1: 0,
            enam0: false,
            enam1: false,
            enabl: false,
            refp0: false,
            refp1: false,
            vdelp0: false,
            vdelp1: false,
            vdelbl: false,
            hmp0: 0,
            hmp1: 0,
            hmm0: 0,
            hmm1: 0,
            hmbl: 0,
            player_x: [0, 0],
            missile_x: [0, 0],
            ball_x: 0,
            player_y: [0, 0],
            missile_y: [0, 0],
            ball_y: 0,
            cxm0p: 0,
            cxm1p: 0,
            cxp0fb: 0,
            cxp1fb: 0,
            cxm0fb: 0,
            cxm1fb: 0,
            cxblpf: 0,
            cxppmm: 0,
            inpt4: 0x80,
            inpt5: 0x80,
            frame_ready: false,
            vsync_seen: false,
            reset_pending: [None; 5],
            missile_locked: [false; 2],
        }
    }

    /// Reset TIA state (keeps framebuffer contents as-is until next render).
    pub fn reset(&mut self) {
        self.color_clock = 0;
        self.scanline = 0;
        self.frame = 0;
        self.vsync = false;
        self.vblank = false;
        self.wsync = false;
        self.frame_ready = false;
        self.colubk = 0;
        self.colupf = 0;
        self.colup0 = 0;
        self.colup1 = 0;
        self.pf0 = 0;
        self.pf1 = 0;
        self.pf2 = 0;
        self.ctrlpf = 0;
        self.nusiz0 = 0;
        self.nusiz1 = 0;
        self.grp0 = 0;
        self.grp1 = 0;
        self.enam0 = false;
        self.enam1 = false;
        self.enabl = false;
        self.refp0 = false;
        self.refp1 = false;
        self.vdelp0 = false;
        self.vdelp1 = false;
        self.vdelbl = false;
        self.hmp0 = 0;
        self.hmp1 = 0;
        self.hmm0 = 0;
        self.hmm1 = 0;
        self.hmbl = 0;
        self.player_x = [0, 0];
        self.missile_x = [0, 0];
        self.ball_x = 0;
        self.player_y = [0, 0];
        self.missile_y = [0, 0];
        self.ball_y = 0;
        self.clear_collisions();
        self.reset_pending = [None; 5];
        self.missile_locked = [false; 2];
        self.vsync_seen = false;
    }

    /// Write a TIA register (addr is masked to low 6 bits by caller/bus).
    pub fn write(&mut self, addr: u16, val: u8) {
        let reg = addr & 0x3F;
        match reg {
            reg::VSYNC => {
                let on = val & 0x02 != 0;
                // The 2600 kernel strobes VSYNC to restart the vertical beam at
                // the top of the screen. Without this reset the game's visible
                // drawing lands in the wrong scanlines and VBLANK ends up
                // covering the whole picture (solid background, no graphics).
                // A rising edge is the real frame boundary; the 262-scanline
                // wrap in tick() remains a fallback for non-VSYNC code.
                if on && !self.vsync {
                    self.scanline = 0;
                    self.color_clock = 0;
                    self.wsync = false;
                    self.vsync_seen = true;
                    self.frame_ready = true;
                }
                self.vsync = on;
            }
            reg::VBLANK => {
                self.vblank = val & 0x02 != 0;
            }
            reg::WSYNC => {
                self.wsync = true;
            }
            reg::RSYNC => {
                self.color_clock = 0;
            }
            reg::COLUBK => self.colubk = val,
            reg::COLUPF => self.colupf = val,
            reg::COLUP0 => self.colup0 = val,
            reg::COLUP1 => self.colup1 = val,
            reg::PF0 => self.pf0 = val,
            reg::PF1 => self.pf1 = val,
            reg::PF2 => self.pf2 = val,
            reg::CTRLPF => self.ctrlpf = val,
            reg::NUSIZ0 => self.nusiz0 = val,
            reg::NUSIZ1 => self.nusiz1 = val,
            reg::REFP0 => self.refp0 = val & 0x08 != 0,
            reg::REFP1 => self.refp1 = val & 0x08 != 0,
            reg::GRP0 => self.grp0 = val,
            reg::GRP1 => self.grp1 = val,
            reg::ENAM0 => self.enam0 = val & 0x02 != 0,
            reg::ENAM1 => self.enam1 = val & 0x02 != 0,
            reg::ENABL => self.enabl = val & 0x02 != 0,
            reg::HMP0 => self.hmp0 = Self::signed_hmove(val),
            reg::HMP1 => self.hmp1 = Self::signed_hmove(val),
            reg::HMM0 => self.hmm0 = Self::signed_hmove(val),
            reg::HMM1 => self.hmm1 = Self::signed_hmove(val),
            reg::HMBL => self.hmbl = Self::signed_hmove(val),
            reg::VDELP0 => self.vdelp0 = val & 0x01 != 0,
            reg::VDELP1 => self.vdelp1 = val & 0x01 != 0,
            reg::VDELBL => self.vdelbl = val & 0x01 != 0,
            reg::RESMP0 => {
                // Writing bit 1 set locks missile 0 to its player's
                // horizontal position.
                self.missile_locked[0] = val & 0x02 != 0;
            }
            reg::RESMP1 => {
                // Writing bit 1 set locks missile 1 to its player's
                // horizontal position.
                self.missile_locked[1] = val & 0x02 != 0;
            }
            reg::RESP0 => {
                // Reset position register: the written value is the
                // player's reset position.
                self.reset_pending[0] = Some(val);
            }
            reg::RESP1 => {
                self.reset_pending[1] = Some(val);
            }
            reg::RESM0 => {
                if self.missile_locked[0] {
                    // The missile follows its player; no independent
                    // reset position.
                    self.reset_pending[2] = None;
                } else {
                    self.reset_pending[2] = Some(val);
                }
            }
            reg::RESM1 => {
                if self.missile_locked[1] {
                    self.reset_pending[3] = None;
                } else {
                    self.reset_pending[3] = Some(val);
                }
            }
            reg::RESBL => {
                self.reset_pending[4] = Some(val);
            }
            reg::HMOVE => {
                // Apply horizontal motion registers to object positions.
                let motions: [i8; 5] = [self.hmp0, self.hmp1, self.hmm0, self.hmm1, self.hmbl];
                self.player_x[0] = Self::apply_hmove(self.player_x[0], motions[0]);
                self.player_x[1] = Self::apply_hmove(self.player_x[1], motions[1]);
                self.missile_x[0] = Self::apply_hmove(self.missile_x[0], motions[2]);
                self.missile_x[1] = Self::apply_hmove(self.missile_x[1], motions[3]);
                self.ball_x = Self::apply_hmove(self.ball_x, motions[4]);
            }
            reg::HMCLR => {
                self.hmp0 = 0;
                self.hmp1 = 0;
                self.hmm0 = 0;
                self.hmm1 = 0;
                self.hmbl = 0;
            }
            reg::CXCLR => self.clear_collisions(),
            _ => {}
        }
    }

    fn apply_hmove(x: u16, motion: i8) -> u16 {
        let nx = x as i32 + motion as i32;
        ((nx.rem_euclid(160)) as u16) & 0xFF
    }

    fn signed_hmove(val: u8) -> i8 {
        // Upper 4 bits are a signed 4-bit value (two's complement).
        let nibble = (val >> 4) & 0x0F;
        if nibble & 0x08 != 0 {
            (nibble as i8) - 16
        } else {
            nibble as i8
        }
    }

    /// Read a TIA register (collision/input registers at $30-$3D,
    /// also commonly mirrored at $00-$0D).
    pub fn read(&self, addr: u16) -> u8 {
        let reg = (addr & 0x1FFF) & 0x0F;
        match reg {
            0x00 => self.cxm0p,
            0x01 => self.cxm1p,
            0x02 => self.cxp0fb,
            0x03 => self.cxp1fb,
            0x04 => self.cxm0fb,
            0x05 => self.cxm1fb,
            0x06 => self.cxblpf,
            0x07 => self.cxppmm,
            0x08 => 0x80, // INPT0 (paddle)
            0x09 => 0x80,
            0x0A => 0x80,
            0x0B => 0x80,
            0x0C => self.inpt4,
            0x0D => self.inpt5,
            _ => 0x00,
        }
    }

    /// Advance the TIA by one color clock (3 per CPU cycle).
    /// Produces one pixel when in the visible portion of the scanline.
    pub fn tick(&mut self) {
        // Visible pixel window: 68 color clocks of horizontal blank, then 160 visible pixels.
        let x = self.color_clock as i32 - 68;
        let y = self.scanline as i32;

        if x >= 0 && x < VISIBLE_WIDTH as i32 && y >= 40 && y < (40 + VISIBLE_HEIGHT as i32) {
            let visible_y = (y - 40) as usize;
            let visible_x = x as usize;
            let color = if self.vblank {
                0xFF00_0000
            } else {
                self.render_pixel(visible_x, visible_y)
            };
            self.framebuffer[visible_y * VISIBLE_WIDTH + visible_x] = color;
        }

        // Apply reset strobes at the start of horizontal blanking (color_clock == 0).
        if self.color_clock == 0 {
            for i in 0..5 {
                if let Some(pos) = self.reset_pending[i].take() {
                    match i {
                        0 => self.player_x[0] = (pos as u16) % (VISIBLE_WIDTH as u16),
                        1 => self.player_x[1] = (pos as u16) % (VISIBLE_WIDTH as u16),
                        2 => self.missile_x[0] = if self.missile_locked[0] {
                            // Locked to the player's center.
                            self.player_x[0]
                        } else {
                            (pos as u16) % (VISIBLE_WIDTH as u16)
                        },
                        3 => self.missile_x[1] = if self.missile_locked[1] {
                            // Locked to the player's center.
                            self.player_x[1]
                        } else {
                            (pos as u16) % (VISIBLE_WIDTH as u16)
                        },
                        _ => self.ball_x = (pos as u16) % (VISIBLE_WIDTH as u16),
                    }
                }
            }
        }

        self.color_clock += 1;
        if self.color_clock >= CLOCKS_PER_SCANLINE {
            self.color_clock = 0;
            self.wsync = false; // WSYNC hold released at end of scanline
            self.scanline += 1;
            if self.scanline >= SCANLINES_PER_FRAME {
                self.scanline = 0;
                self.frame = self.frame.wrapping_add(1);
                // A VSYNC-driven kernel already announced this frame. Only
                // synthesize a boundary when no VSYNC pulse was seen.
                if !self.vsync_seen {
                    self.frame_ready = true;
                }
                self.vsync_seen = false;
            }
        }
    }

    // ------------------------------------------------------------------
    // Playfield
    // ------------------------------------------------------------------

    /// Playfield bit for a visible x (0..159). 40 dots total, 20 bits each side.
    fn playfield_bit(&self, x: usize) -> bool {
        let dot = x / 4; // 0..39
        let idx = if dot < 20 {
            dot
        } else if self.ctrlpf & 0x01 != 0 {
            // Reflected: mirror the right half
            19 - (dot - 20)
        } else {
            dot - 20
        };
        self.playfield_bit_at(idx)
    }

    fn playfield_bit_at(&self, idx: usize) -> bool {
        // Order: PF0.4-7 (bits 0-3), PF1.7-0 (bits 4-11), PF2.0-7 (bits 12-19)
        match idx {
            0..=3 => (self.pf0 >> (4 + idx)) & 1 != 0,
            4..=11 => (self.pf1 >> (11 - idx)) & 1 != 0,
            12..=19 => (self.pf2 >> (idx - 12)) & 1 != 0,
            _ => false,
        }
    }

    // ------------------------------------------------------------------
    // Sprite helpers
    // ------------------------------------------------------------------

    /// Sprite width for a player from NUSIZ bits 0-2: one copy (values
    /// 0-4) is 1 pixel wide, double (5) is 2, quad (7) is 4.
    fn player_width(nusiz: u8) -> usize {
        match nusiz & 0x07 {
            5 => 2,
            7 => 4,
            _ => 1,
        }
    }

    /// Sprite width for a missile from NUSIZ bits 4-5 (0..3 => 1,2,4,8).
    fn missile_width(nusiz: u8) -> usize {
        match (nusiz >> 4) & 0x03 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => 8,
        }
    }

    /// Horizontal position of missile i. When the missile is locked to its
    /// player via RESMP0/RESMP1 bit 1, it always follows the player's
    /// horizontal position.
    fn missile_x_of(&self, i: u8) -> u16 {
        if i > 1 {
            return 0;
        }
        if i == 0 {
            if self.missile_locked[0] {
                return self.player_x[0];
            }
            self.missile_x[0]
        } else {
            if self.missile_locked[1] {
                return self.player_x[1];
            }
            self.missile_x[1]
        }
    }

    /// Ball width from CTRLPF bits 4-5.
    fn ball_width(&self) -> usize {
        match (self.ctrlpf >> 4) & 0x03 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => 8,
        }
    }

    /// Sprite vertical extent is 8 lines for players and missiles.
    const SPRITE_HEIGHT: usize = 8;

    /// Check whether object (kind: 0=player, 1=missile, 2=ball) at index i
    /// covers pixel (x, y). Returns Some(true) if the pixel is opaque.
    fn object_pixel(&self, kind: u8, i: u8, x: usize, y: usize) -> Option<bool> {
        match kind {
            0 => {
                // Player i
                if i > 1 {
                    return None;
                }
                let x0 = if i == 0 { self.player_x[0] } else { self.player_x[1] };
                let y0 = if i == 0 { self.player_y[0] } else { self.player_y[1] };
                let nusiz = if i == 0 { self.nusiz0 } else { self.nusiz1 };
                let w = Self::player_width(nusiz);
                if x < x0 as usize || x >= x0 as usize + w || y < y0 as usize || y >= y0 as usize + Self::SPRITE_HEIGHT {
                    return None;
                }
                // Shape bit from GRP register (MSB first; reflected via REFP)
                let grp = if i == 0 { self.grp0 } else { self.grp1 };
                let reflect = if i == 0 { self.refp0 } else { self.refp1 };
                let col = x - x0 as usize;
                let bit = if reflect {
                    (grp >> (7 - (w - 1 - col.min(w - 1)))) & 1 != 0
                } else {
                    (grp >> (7 - col.min(7))) & 1 != 0
                };
                Some(bit)
            }
            1 => {
                // Missile i
                if i > 1 {
                    return None;
                }
                if (i == 0 && !self.enam0) || (i == 1 && !self.enam1) {
                    return None;
                }
                let x0 = self.missile_x_of(i);
                let y0 = if i == 0 { self.missile_y[0] } else { self.missile_y[1] };
                let nusiz = if i == 0 { self.nusiz0 } else { self.nusiz1 };
                let w = Self::missile_width(nusiz);
                if x < x0 as usize || x >= x0 as usize + w || y < y0 as usize || y >= y0 as usize + Self::SPRITE_HEIGHT {
                    return None;
                }
                // Missiles: a single dot stretched across the width
                Some(true)
            }
            2 => {
                // Ball
                if !self.enabl {
                    return None;
                }
                let x0 = self.ball_x as usize;
                let y0 = self.ball_y as usize;
                let w = self.ball_width();
                if x < x0 || x >= x0 + w || y != y0 {
                    return None;
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// Render a single pixel with TIA priority rules.
    fn render_pixel(&self, x: usize, y: usize) -> u32 {
        // Layers: (priority, color). Lower priority number = higher precedence.
        let mut layers: Vec<(u8, u32)> = Vec::new();

        // Background (priority 4)
        layers.push((4, ntsc_to_argb(self.colubk)));

        // Playfield (priority 3 normally; priority 1 if CTRLPF.2 set)
        if self.playfield_bit(x) {
            let color = if (self.ctrlpf & 0x02 != 0) && (self.ctrlpf & 0x04 == 0) {
                // Score mode: left half uses COLUP0, right half COLUP1
                if x < 80 {
                    ntsc_to_argb(self.colup0)
                } else {
                    ntsc_to_argb(self.colup1)
                }
            } else {
                ntsc_to_argb(self.colupf)
            };
            let prio = if self.ctrlpf & 0x04 != 0 { 1 } else { 3 };
            layers.push((prio, color));
        }

        // Ball (same priority as playfield)
        if self.object_pixel(2, 0, x, y) == Some(true) {
            let prio = if self.ctrlpf & 0x04 != 0 { 1 } else { 3 };
            layers.push((prio, ntsc_to_argb(self.colupf)));
        }

        // Players (priority 1/2) and missiles (priority 1/2); with CTRLPF.2
        // they drop below playfield/ball (priority 2/3). Missiles share
        // the priority of their associated player (P0/M0, P1/M1).
        for i in 0..2 {
            let base = if self.ctrlpf & 0x04 != 0 { 2 } else { 1 };
            let prio = (base + i) as u8;
            let color = if i == 0 {
                ntsc_to_argb(self.colup0)
            } else {
                ntsc_to_argb(self.colup1)
            };
            if let Some(bit) = self.object_pixel(0, i as u8, x, y) {
                if bit {
                    layers.push((prio, color));
                }
            }
            if self.object_pixel(1, i as u8, x, y) == Some(true) {
                layers.push((prio, color));
            }
        }

        // Pick the layer with the lowest priority number (highest precedence).
        layers
            .into_iter()
            .min_by_key(|(prio, _)| *prio)
            .map(|(_, color)| color)
            .unwrap_or_else(|| ntsc_to_argb(self.colubk))
    }

    // ------------------------------------------------------------------
    // Collisions
    // ------------------------------------------------------------------

    fn clear_collisions(&mut self) {
        self.cxm0p = 0;
        self.cxm1p = 0;
        self.cxp0fb = 0;
        self.cxp1fb = 0;
        self.cxm0fb = 0;
        self.cxm1fb = 0;
        self.cxblpf = 0;
        self.cxppmm = 0;
    }

    fn rect_of(&self, kind: u8, i: u8) -> Option<(u16, u16, usize, usize)> {
        match kind {
            0 => {
                if i > 1 {
                    return None;
                }
                let x = if i == 0 { self.player_x[0] } else { self.player_x[1] };
                let y = if i == 0 { self.player_y[0] } else { self.player_y[1] };
                let nusiz = if i == 0 { self.nusiz0 } else { self.nusiz1 };
                let w = Self::player_width(nusiz);
                Some((x, y, w, Self::SPRITE_HEIGHT))
            }
            1 => {
                if i > 1 {
                    return None;
                }
                let x = self.missile_x_of(i);
                let y = if i == 0 { self.missile_y[0] } else { self.missile_y[1] };
                let nusiz = if i == 0 { self.nusiz0 } else { self.nusiz1 };
                let w = Self::missile_width(nusiz);
                Some((x, y, w, Self::SPRITE_HEIGHT))
            }
            _ => {
                if !self.enabl {
                    return None;
                }
                let x = self.ball_x;
                let y = self.ball_y;
                let w = self.ball_width();
                Some((x, y, w, 1))
            }
        }
    }

    fn rects_overlap(a: &(u16, u16, usize, usize), b: &(u16, u16, usize, usize)) -> bool {
        // Horizontal overlap
        if a.0 + (a.2 as u16) <= b.0 || b.0 + (b.2 as u16) <= a.0 {
            return false;
        }
        // Vertical overlap
        if a.1 + (a.3 as u16) <= b.1 || b.1 + (b.3 as u16) <= a.1 {
            return false;
        }
        true
    }

    /// Update collision latches based on current object positions.
    /// Called once per frame (end of frame tick).
    pub fn update_collisions(&mut self) {
        // Collect the 5 moveable object rects (players, missiles, ball).
        let mut rects: Vec<(&'static str, (u16, u16, usize, usize))> = Vec::new();
        for i in 0..2 {
            if let Some(r) = self.rect_of(0, i as u8) {
                rects.push((if i == 0 { "P0" } else { "P1" }, r));
            }
            if let Some(r) = self.rect_of(1, i as u8) {
                rects.push((if i == 0 { "M0" } else { "M1" }, r));
            }
        }
        if let Some(r) = self.rect_of(2, 0) {
            rects.push(("BL", r));
        }

        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                if Self::rects_overlap(&rects[i].1, &rects[j].1) {
                    let (na, nb) = (rects[i].0, rects[j].0);
                    match (na, nb) {
                        ("P0", "P1") => self.cxppmm |= 0x80,
                        ("M0", "M1") => self.cxppmm |= 0x40,
                        ("M0", "P1") => self.cxm0p |= 0x80,
                        ("M1", "P0") => self.cxm1p |= 0x80,
                        ("M0", "P0") => self.cxm0p |= 0x40,
                        ("M1", "P1") => self.cxm1p |= 0x40,
                        ("P0", "BL") => self.cxp0fb |= 0x40,
                        ("P1", "BL") => self.cxp1fb |= 0x40,
                        ("M0", "BL") => self.cxm0fb |= 0x40,
                        ("M1", "BL") => self.cxm1fb |= 0x40,
                        _ => {}
                    }
                }
            }
        }
        // Playfield overlaps every object that is on a visible scanline and
        // within the visible screen area.
        for r in rects.iter() {
            let (rx, ry, _, _) = r.1;
            if rx < VISIBLE_WIDTH as u16 && ry < (40 + VISIBLE_HEIGHT) as u16 {
                match r.0 {
                    "P0" => self.cxp0fb |= 0x80,
                    "P1" => self.cxp1fb |= 0x80,
                    "M0" => self.cxm0fb |= 0x80,
                    "M1" => self.cxm1fb |= 0x80,
                    "BL" => self.cxblpf |= 0x80,
                    _ => {}
                }
            }
        }
    }

    /// Whether the CPU is currently halted by WSYNC.
    pub fn cpu_halted(&self) -> bool {
        self.wsync
    }

    /// Take and clear the frame-ready flag.
    pub fn take_frame_ready(&mut self) -> bool {
        let ready = self.frame_ready;
        self.frame_ready = false;
        ready
    }
}

impl Default for Tia {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert an NTSC TIA color value to 0xFFRRGGBB for minifb.
/// Uses a standard NTSC palette approximation.
pub fn ntsc_to_argb(color: u8) -> u32 {
    // NTSC palette (128 colors, indexed by (color >> 1))
    const PALETTE: [u32; 128] = [
        0xFF000000, 0xFF404040, 0xFF6C6C6C, 0xFF909090, 0xFFB0B0B0, 0xFFC8C8C8, 0xFFDCDCDC, 0xFFECECEC,
        0xFF444400, 0xFF646410, 0xFF848424, 0xFFA0A034, 0xFFB8B840, 0xFFD0D050, 0xFFE8E85C, 0xFFFCFC68,
        0xFF702800, 0xFF844414, 0xFF985C28, 0xFFAC783C, 0xFFBC8C4C, 0xFFCCA05C, 0xFFDCB468, 0xFFECC878,
        0xFF841800, 0xFF983418, 0xFFAC5030, 0xFFC06848, 0xFFD0805C, 0xFFE09470, 0xFFECA880, 0xFFFCBC94,
        0xFF880000, 0xFF9C2020, 0xFFB03C3C, 0xFFC05858, 0xFFD07070, 0xFFE08888, 0xFFECA0A0, 0xFFFCB4B4,
        0xFF78005C, 0xFF8C2074, 0xFFA03C88, 0xFFB0589C, 0xFFC070B0, 0xFFD084C0, 0xFFDC9CD0, 0xFFECB0E0,
        0xFF480078, 0xFF602090, 0xFF783CA4, 0xFF8C58B8, 0xFFA070CC, 0xFFB484DC, 0xFFC49CEC, 0xFFD4B0FC,
        0xFF140084, 0xFF302098, 0xFF4C3CAC, 0xFF6858C0, 0xFF7C70D0, 0xFF9488E0, 0xFFA8A0EC, 0xFFBCB4FC,
        0xFF000088, 0xFF1C209C, 0xFF3840B0, 0xFF505CC0, 0xFF6874D0, 0xFF7C8CE0, 0xFF90A4EC, 0xFFA4B8FC,
        0xFF00187C, 0xFF1C3890, 0xFF3854A8, 0xFF5070BC, 0xFF6888CC, 0xFF7C9CDC, 0xFF90B4EC, 0xFFA4C8FC,
        0xFF002C5C, 0xFF1C4C78, 0xFF386890, 0xFF5084AC, 0xFF689CC0, 0xFF7CB4D4, 0xFF90CCE8, 0xFFA4E0FC,
        0xFF003C2C, 0xFF1C5C48, 0xFF387C64, 0xFF509C80, 0xFF68B494, 0xFF7CD0AC, 0xFF90E4C0, 0xFFA4FCD4,
        0xFF003C00, 0xFF205C20, 0xFF407C40, 0xFF5C9C5C, 0xFF74B474, 0xFF8CD08C, 0xFFA4E4A4, 0xFFB8FCB8,
        0xFF143800, 0xFF345C1C, 0xFF507C38, 0xFF6C9850, 0xFF84B468, 0xFF9CCC7C, 0xFFB4E490, 0xFFC8FCA4,
        0xFF2C3000, 0xFF4C501C, 0xFF687034, 0xFF848C4C, 0xFF9CA864, 0xFFB4C078, 0xFFCCD488, 0xFFE0EC9C,
        0xFF442800, 0xFF644818, 0xFF846830, 0xFFA08444, 0xFFB89C58, 0xFFD0B46C, 0xFFE8CC7C, 0xFFFCE08C,
    ];
    PALETTE[((color >> 1) & 0x7F) as usize]
}

#[cfg(test)]
mod tia_tests {
    use super::*;

    /// Visible x -> playfield cell index (0..39); the right half repeats the
    /// 20 left-half cells unless CTRLPF.0 (reflect) is set.
    fn cell_index(t: &Tia, x: usize) -> usize {
        let cell = x / 4;
        if cell < 20 {
            cell
        } else if t.ctrlpf & 0x01 != 0 {
            39 - cell
        } else {
            cell - 20
        }
    }

    #[test]
    fn playfield_bit_order_pf0_pf1_pf2() {
        let mut t = Tia::new();
        t.write(reg::PF0, 0x50); // bits 4,6 set -> cells 0 and 2
        t.write(reg::PF1, 0xC3); // bits 7,6,1,0 set -> cells 4,5,10,11
        t.write(reg::PF2, 0xA5); // bits 0,2,5,7 set -> cells 12,14,17,19
        for x in 0..160 {
            let cell = cell_index(&t, x);
            let expected = matches!(
                cell,
                0 | 2 | 4 | 5 | 10 | 11 | 12 | 14 | 17 | 19
            );
            assert_eq!(t.playfield_bit(x), expected, "x={x} cell={cell}");
        }
    }

    #[test]
    fn playfield_reflect_mirrors_the_right_half() {
        let mut t = Tia::new();
        t.write(reg::PF0, 0xF0); // cells 0-3 set
        t.write(reg::CTRLPF, 0x01); // CTRLPF bit 0: reflect
        for x in 0..160 {
            let cell = cell_index(&t, x);
            let expected = matches!(cell, 0 | 1 | 2 | 3);
            assert_eq!(t.playfield_bit(x), expected, "x={x} cell={cell}");
        }
    }

    #[test]
    fn missile_width_comes_from_nusiz_bits_4_5() {
        let mut t = Tia::new();
        t.write(reg::NUSIZ0, 0x10); // D5=1 -> width 2
        t.write(reg::ENAM0, 0x02);
        t.missile_x[0] = 10;
        t.missile_y[0] = 0;
        for x in 8..14 {
            let expected = (10..12).contains(&x);
            assert_eq!(t.object_pixel(1, 0, x, 0).is_some(), expected, "x={x}");
        }
    }

    #[test]
    fn player_width_comes_from_nusiz_bits_0_2() {
        let mut t = Tia::new();
        t.write(reg::NUSIZ0, 0x05); // double-sized player -> width 2
        t.player_x[0] = 10;
        t.player_y[0] = 0;
        for x in 8..14 {
            let expected = (10..12).contains(&x);
            assert_eq!(t.object_pixel(0, 0, x, 0).is_some(), expected, "x={x}");
        }
        // Quad-sized player (NUSIZ0 = 0x07) -> width 4.
        let mut t = Tia::new();
        t.write(reg::NUSIZ0, 0x07);
        t.player_x[0] = 10;
        t.player_y[0] = 0;
        for x in 8..14 {
            let expected = (10..14).contains(&x);
            assert_eq!(t.object_pixel(0, 0, x, 0).is_some(), expected, "x={x}");
        }
    }

    #[test]
    fn hmove_values_are_signed_4_bit() {
        assert_eq!(Tia::signed_hmove(0x00), 0);
        assert_eq!(Tia::signed_hmove(0x10), 1);
        assert_eq!(Tia::signed_hmove(0x70), 7);
        assert_eq!(Tia::signed_hmove(0x80), -8);
        assert_eq!(Tia::signed_hmove(0xF0), -1);
    }

    #[test]
    fn hmove_applies_motion_to_object_positions() {
        let mut t = Tia::new();
        t.write(reg::HMP0, 0x70); // +7
        t.write(reg::HMOVE, 0x00);
        assert_eq!(t.player_x[0], 7);
        t.write(reg::HMP0, 0x80); // -8
        t.write(reg::HMOVE, 0x00);
        // 7 - 8 wraps to 159 modulo 160.
        assert_eq!(t.player_x[0], 159);
        t.write(reg::HMCLR, 0x00);
        assert_eq!(t.hmp0, 0);
    }
}
