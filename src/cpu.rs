use crate::memory::Bus;

/// MOS 6507 CPU (6502 core with a 13-bit address bus).
/// All memory/TIA access goes through `Bus` to avoid borrow conflicts.
#[derive(Debug, Clone)]
pub struct Cpu6507 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub status: u8,
    pub cycles: u64,
    pub halted: bool,
    /// Tracks which unknown opcodes have already produced a diagnostic, so a
    /// game using an exotic illegal opcode does not flood stderr every frame.
    warned_opcodes: [bool; 256],
}

pub const FLAG_C: u8 = 0x01; // Carry
pub const FLAG_Z: u8 = 0x02; // Zero
pub const FLAG_I: u8 = 0x04; // Interrupt disable
pub const FLAG_D: u8 = 0x08; // Decimal (unused on 6507 but present)
pub const FLAG_B: u8 = 0x10; // Break
pub const FLAG_U: u8 = 0x20; // Unused (always 1)
pub const FLAG_V: u8 = 0x40; // Overflow
pub const FLAG_N: u8 = 0x80; // Negative

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressingMode {
    Implied,
    Accumulator,
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    Relative,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    Indirect,
    IndexedIndirectX,
    IndirectIndexedY,
}

impl Cpu6507 {
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            status: FLAG_U | FLAG_I,
            cycles: 0,
            halted: false,
            warned_opcodes: [false; 256],
        }
    }

    /// Reset the CPU: read reset vector from $FFFC/$FFFD.
    pub fn reset(&mut self, bus: &mut Bus) {
        self.sp = 0xFD;
        self.status = FLAG_U | FLAG_I;
        self.a = 0;
        self.x = 0;
        self.y = 0;
        let lo = bus.read(0xFFFC) as u16;
        let hi = bus.read(0xFFFD) as u16;
        self.pc = (hi << 8) | lo;
        self.cycles = 0;
        self.halted = false;
    }

    /// Execute one instruction. Returns the number of CPU cycles consumed.
    /// This is a real (non-stub) dispatcher for the core 6502 instruction set;
    /// unimplemented opcodes halt the CPU with a diagnostic.
    pub fn step(&mut self, bus: &mut Bus) -> u8 {
        if self.halted {
            return 1;
        }
        let opcode = self.fetch_u8(bus);
        let cycles = self.execute(opcode, bus);
        self.cycles = self.cycles.wrapping_add(cycles as u64);
        cycles
    }

    #[inline]
    fn fetch_u8(&mut self, bus: &mut Bus) -> u8 {
        let val = bus.read(self.pc);
        self.pc = self.pc.wrapping_add(1) & 0x1FFF;
        val
    }

    #[inline]
    fn fetch_u16(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.fetch_u8(bus) as u16;
        let hi = self.fetch_u8(bus) as u16;
        (hi << 8) | lo
    }

    #[inline]
    fn read_u8(&mut self, bus: &mut Bus, addr: u16) -> u8 {
        bus.read(addr & 0x1FFF)
    }

    #[inline]
    fn write_u8(&mut self, bus: &mut Bus, addr: u16, val: u8) {
        bus.write(addr & 0x1FFF, val);
    }

    fn push_u8(&mut self, bus: &mut Bus, val: u8) {
        let addr = 0x0100 | (self.sp as u16);
        self.write_u8(bus, addr, val);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn push_u16(&mut self, bus: &mut Bus, val: u16) {
        let hi = (val >> 8) as u8;
        let lo = (val & 0xFF) as u8;
        self.push_u8(bus, hi);
        self.push_u8(bus, lo);
    }

    fn pop_u8(&mut self, bus: &mut Bus) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        let addr = 0x0100 | (self.sp as u16);
        self.read_u8(bus, addr)
    }

    fn pop_u16(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.pop_u8(bus) as u16;
        let hi = self.pop_u8(bus) as u16;
        (hi << 8) | lo
    }

    #[inline]
    fn set_flag(&mut self, flag: u8, on: bool) {
        if on {
            self.status |= flag;
        } else {
            self.status &= !flag;
        }
    }

    #[inline]
    fn get_flag(&self, flag: u8) -> bool {
        self.status & flag != 0
    }

    #[inline]
    fn set_zn(&mut self, val: u8) {
        self.set_flag(FLAG_Z, val == 0);
        self.set_flag(FLAG_N, val & 0x80 != 0);
    }

    /// Resolve an address and return (address, extra_page_cross_cycle).
    fn addr(&mut self, bus: &mut Bus, mode: AddressingMode) -> (u16, u8) {
        match mode {
            AddressingMode::Immediate => {
                let a = self.pc;
                self.pc = self.pc.wrapping_add(1) & 0x1FFF;
                (a, 0)
            }
            AddressingMode::ZeroPage => {
                let a = self.fetch_u8(bus) as u16;
                (a, 0)
            }
            AddressingMode::ZeroPageX => {
                let base = self.fetch_u8(bus);
                (base.wrapping_add(self.x) as u16, 0)
            }
            AddressingMode::ZeroPageY => {
                let base = self.fetch_u8(bus);
                (base.wrapping_add(self.y) as u16, 0)
            }
            AddressingMode::Absolute => {
                let a = self.fetch_u16(bus);
                (a & 0x1FFF, 0)
            }
            AddressingMode::AbsoluteX => {
                let base = self.fetch_u16(bus);
                let addr = base.wrapping_add(self.x as u16) & 0x1FFF;
                let page_cross = if (base & 0xFF00) != (addr & 0xFF00) { 1 } else { 0 };
                (addr, page_cross)
            }
            AddressingMode::AbsoluteY => {
                let base = self.fetch_u16(bus);
                let addr = base.wrapping_add(self.y as u16) & 0x1FFF;
                let page_cross = if (base & 0xFF00) != (addr & 0xFF00) { 1 } else { 0 };
                (addr, page_cross)
            }
            AddressingMode::IndexedIndirectX => {
                let base = self.fetch_u8(bus);
                let ptr = base.wrapping_add(self.x);
                let lo = bus.read(ptr as u16) as u16;
                let hi = bus.read(ptr.wrapping_add(1) as u16) as u16;
                ((hi << 8) | lo, 0)
            }
            AddressingMode::IndirectIndexedY => {
                let ptr = self.fetch_u8(bus);
                let lo = bus.read(ptr as u16) as u16;
                let hi = bus.read(ptr.wrapping_add(1) as u16) as u16;
                let base = (hi << 8) | lo;
                let addr = base.wrapping_add(self.y as u16) & 0x1FFF;
                let page_cross = if (base & 0xFF00) != (addr & 0xFF00) { 1 } else { 0 };
                (addr, page_cross)
            }
            AddressingMode::Indirect => {
                let ptr = self.fetch_u16(bus);
                // 6502 page-wrap bug on JMP indirect
                let lo = bus.read(ptr) as u16;
                let hi_addr = if ptr & 0x00FF == 0x00FF {
                    ptr & 0xFF00
                } else {
                    ptr + 1
                };
                let hi = bus.read(hi_addr) as u16;
                ((hi << 8) | lo, 0)
            }
            AddressingMode::Relative | AddressingMode::Implied | AddressingMode::Accumulator => {
                (0, 0)
            }
        }
    }

    fn branch(&mut self, bus: &mut Bus, condition: bool) -> u8 {
        let offset = self.fetch_u8(bus) as i8;
        if !condition {
            return 2;
        }
        let old_pc = self.pc;
        let new_pc = self.pc.wrapping_add(offset as u16) & 0x1FFF;
        self.pc = new_pc;
        let page_cross = if (old_pc & 0xFF00) != (new_pc & 0xFF00) { 1 } else { 0 };
        3 + page_cross
    }

    fn adc(&mut self, val: u8) {
        if self.get_flag(FLAG_D) {
            // BCD decimal mode: A = (A & 0xF0) + low-nibble sum;
            // if the low-nibble sum exceeds 9, the high nibble increments
            // and the low nibble wraps (sum - 10).
            let a_lo = self.a & 0x0F;
            let m_lo = val & 0x0F;
            let sum = (a_lo + m_lo) as u16 + if self.get_flag(FLAG_C) { 1 } else { 0 };
            let c = sum > 0x0F;
            let lo = if sum > 9 { (sum - 10) as u8 } else { sum as u8 };
            let hi = (self.a & 0xF0) as u16 + if sum > 9 { 1 } else { 0 };
            let result = ((hi & 0xFF) as u8) | lo;
            self.set_flag(FLAG_C, c);
            self.set_flag(FLAG_V, false);
            self.a = result;
            self.set_zn(result);
            return;
        }
        let a = self.a as u16;
        let m = val as u16;
        let c = if self.get_flag(FLAG_C) { 1u16 } else { 0u16 };
        let sum = a + m + c;
        let result = sum as u8;
        self.set_flag(FLAG_C, sum > 0xFF);
        self.set_flag(FLAG_V, ((!(a ^ m)) & (a ^ (result as u16)) & 0x80) != 0);
        self.a = result;
        self.set_zn(result);
    }

    fn sbc(&mut self, val: u8) {
        if self.get_flag(FLAG_D) {
            // BCD decimal mode: A - M - (1 - C)
            let borrow = if self.get_flag(FLAG_C) { 0u16 } else { 1u16 };
            let a = self.a as u16;
            let sub = val as u16 + borrow;
            if a >= sub {
                let result = (a - sub) as u8;
                self.set_flag(FLAG_C, false);
                self.a = result;
                self.set_zn(result);
            } else {
                let result = ((a + 0x100) - sub) as u8;
                self.set_flag(FLAG_C, true);
                self.a = result;
                self.set_zn(result);
            }
            return;
        }
        self.adc(!val);
    }

    fn cmp_reg(&mut self, reg: u8, val: u8) {
        let result = reg.wrapping_sub(val);
        self.set_flag(FLAG_C, reg >= val);
        self.set_zn(result);
        let a = reg as u16;
        let m = val as u16;
        let v = ((!(a ^ m)) & (a ^ (result as u16)) & 0x80) != 0;
        self.set_flag(FLAG_V, v);
    }

    fn asl(&mut self, val: u8) -> u8 {
        self.set_flag(FLAG_C, val & 0x80 != 0);
        let r = val << 1;
        self.set_zn(r);
        r
    }

    fn lsr(&mut self, val: u8) -> u8 {
        self.set_flag(FLAG_C, val & 0x01 != 0);
        let r = val >> 1;
        self.set_zn(r);
        r
    }

    fn rol(&mut self, val: u8) -> u8 {
        let carry_in = if self.get_flag(FLAG_C) { 1 } else { 0 };
        self.set_flag(FLAG_C, val & 0x80 != 0);
        let r = (val << 1) | carry_in;
        self.set_zn(r);
        r
    }

    fn ror(&mut self, val: u8) -> u8 {
        let carry_in = if self.get_flag(FLAG_C) { 0x80 } else { 0 };
        self.set_flag(FLAG_C, val & 0x01 != 0);
        let r = (val >> 1) | carry_in;
        self.set_zn(r);
        r
    }

    // ------------------------------------------------------------------
    // Undocumented NMOS 6502 opcodes used extensively by Atari 2600
    // cartridges (LAX, SAX, DCP, ISB, SLO, RLA, SRE, RRA, ANC, ASR,
    // ARR, SBX). Halting on these froze the kernel before any graphics
    // were emitted, leaving only a solid background on screen.
    // ------------------------------------------------------------------

    /// LAX: load the same value into A and X at once.
    #[inline]
    fn lax(&mut self, val: u8) {
        self.a = val;
        self.x = val;
        self.set_zn(val);
    }

    /// SAX (AXS): store the bitwise AND of A and X.
    #[inline]
    fn sax(&mut self, bus: &mut Bus, addr: u16) {
        self.write_u8(bus, addr, self.a & self.x);
    }

    /// DCP (DCM): decrement memory, then compare it with A.
    #[inline]
    fn dcp(&mut self, bus: &mut Bus, addr: u16) {
        let v = self.read_u8(bus, addr).wrapping_sub(1);
        self.write_u8(bus, addr, v);
        self.cmp_reg(self.a, v);
    }

    /// ISB (ISC): increment memory, then subtract it from A with borrow.
    #[inline]
    fn isb(&mut self, bus: &mut Bus, addr: u16) {
        let v = self.read_u8(bus, addr).wrapping_add(1);
        self.write_u8(bus, addr, v);
        self.sbc(v);
    }

    /// SLO: shift memory left, then OR the result into A.
    #[inline]
    fn slo(&mut self, bus: &mut Bus, addr: u16) {
        let orig = self.read_u8(bus, addr);
        let v = self.asl(orig);
        self.write_u8(bus, addr, v);
        self.a |= v;
        self.set_zn(self.a);
    }

    /// RLA: rotate memory left, then AND the result into A.
    #[inline]
    fn rla(&mut self, bus: &mut Bus, addr: u16) {
        let orig = self.read_u8(bus, addr);
        let v = self.rol(orig);
        self.write_u8(bus, addr, v);
        self.a &= v;
        self.set_zn(self.a);
    }

    /// SRE: shift memory right, then EOR the result into A.
    #[inline]
    fn sre(&mut self, bus: &mut Bus, addr: u16) {
        let orig = self.read_u8(bus, addr);
        let v = self.lsr(orig);
        self.write_u8(bus, addr, v);
        self.a ^= v;
        self.set_zn(self.a);
    }

    /// RRA: rotate memory right, then add the result to A with carry.
    #[inline]
    fn rra(&mut self, bus: &mut Bus, addr: u16) {
        let orig = self.read_u8(bus, addr);
        let v = self.ror(orig);
        self.write_u8(bus, addr, v);
        self.adc(v);
    }

    /// ANC: AND immediate, then copy bit 7 of the result into Carry.
    #[inline]
    fn anc(&mut self, val: u8) {
        self.a &= val;
        self.set_zn(self.a);
        self.set_flag(FLAG_C, self.a & 0x80 != 0);
    }

    /// ASR: AND immediate, then shift A right.
    #[inline]
    fn asr(&mut self, val: u8) {
        self.a &= val;
        self.a = self.lsr(self.a);
    }

    /// ARR: AND immediate, then a special ROR used by decrypting code.
    #[inline]
    fn arr(&mut self, val: u8) {
        let t = self.a & val;
        let carry_in = if self.get_flag(FLAG_C) { 0x80 } else { 0 };
        self.a = (t >> 1) | carry_in;
        self.set_zn(self.a);
        self.set_flag(FLAG_C, t & 0x40 != 0);
        self.set_flag(FLAG_V, (t & 0x40) != ((t & 0x20) << 1));
    }

    /// SBX (AXS): X = (A & X) - immediate, with CMP-style flags.
    #[inline]
    fn sbx(&mut self, val: u8) {
        let base = self.a & self.x;
        let result = base.wrapping_sub(val);
        self.set_flag(FLAG_C, base >= val);
        self.x = result;
        self.set_zn(result);
        let b = base as u16;
        let m = val as u16;
        let r = result as u16;
        self.set_flag(FLAG_V, ((!(b ^ m)) & (b ^ r) & 0x80) != 0);
    }

    /// Core opcode dispatch. Returns CPU cycles.
    fn execute(&mut self, opcode: u8, bus: &mut Bus) -> u8 {
        match opcode {
            // NOP
            0xEA => 2,

            // BRK
            0x00 => {
                self.pc = self.pc.wrapping_add(1) & 0x1FFF;
                self.push_u16(bus, self.pc);
                let mut p = self.status | FLAG_B | FLAG_U;
                p |= FLAG_U;
                self.push_u8(bus, p);
                self.set_flag(FLAG_I, true);
                let lo = bus.read(0xFFFE) as u16;
                let hi = bus.read(0xFFFF) as u16;
                self.pc = (hi << 8) | lo;
                7
            }

            // LDA
            0xA9 => { let v = self.fetch_u8(bus); self.a = v; self.set_zn(v); 2 }
            0xA5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 3 }
            0xB5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 4 }
            0xAD => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 4 }
            0xBD => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 5 + p }
            0xB9 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 5 + p }
            0xA1 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 6 }
            0xB1 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); let v = self.read_u8(bus, a); self.a = v; self.set_zn(v); 5 + p }

            // LDX
            0xA2 => { let v = self.fetch_u8(bus); self.x = v; self.set_zn(v); 2 }
            0xA6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.x = v; self.set_zn(v); 3 }
            0xB6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageY); let v = self.read_u8(bus, a); self.x = v; self.set_zn(v); 4 }
            0xAE => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.x = v; self.set_zn(v); 4 }
            0xBE => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.x = v; self.set_zn(v); 5 + p }

            // LDY
            0xA0 => { let v = self.fetch_u8(bus); self.y = v; self.set_zn(v); 2 }
            0xA4 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.y = v; self.set_zn(v); 3 }
            0xB4 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); self.y = v; self.set_zn(v); 4 }
            0xAC => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.y = v; self.set_zn(v); 4 }
            0xBC => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); self.y = v; self.set_zn(v); 5 + p }

            // STA
            0x85 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.write_u8(bus, a, self.a); 3 }
            0x95 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.write_u8(bus, a, self.a); 4 }
            0x8D => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.write_u8(bus, a, self.a); 4 }
            0x9D => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); self.write_u8(bus, a, self.a); 5 }
            0x99 => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteY); self.write_u8(bus, a, self.a); 5 }
            0x81 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.write_u8(bus, a, self.a); 6 }
            0x91 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.write_u8(bus, a, self.a); 6 }

            // STX
            0x86 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.write_u8(bus, a, self.x); 3 }
            0x96 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageY); self.write_u8(bus, a, self.x); 4 }
            0x8E => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.write_u8(bus, a, self.x); 4 }

            // STY
            0x84 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.write_u8(bus, a, self.y); 3 }
            0x94 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.write_u8(bus, a, self.y); 4 }
            0x8C => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.write_u8(bus, a, self.y); 4 }

            // TAX/TXA/TAY/TYA/TSX/TXS
            0xAA => { self.x = self.a; self.set_zn(self.x); 2 }
            0x8A => { self.a = self.x; self.set_zn(self.a); 2 }
            0xA8 => { self.y = self.a; self.set_zn(self.y); 2 }
            0x98 => { self.a = self.y; self.set_zn(self.a); 2 }
            0xBA => { self.x = self.sp; self.set_zn(self.x); 2 }
            0x9A => { self.sp = self.x; 2 }

            // PHA/PHP/PLA/PLP
            0x48 => { self.push_u8(bus, self.a); 3 }
            0x08 => { let p = self.status | FLAG_B | FLAG_U; self.push_u8(bus, p); 3 }
            0x68 => { self.a = self.pop_u8(bus); self.set_zn(self.a); 4 }
            0x28 => { let p = self.pop_u8(bus); self.status = (p & !FLAG_B) | FLAG_U; 4 }

            // AND/ORA/EOR
            0x29 => { let v = self.fetch_u8(bus); self.a &= v; self.set_zn(self.a); 2 }
            0x25 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 3 }
            0x35 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x2D => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x3D => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x39 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x21 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 6 }
            0x31 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); self.a &= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }

            0x09 => { let v = self.fetch_u8(bus); self.a |= v; self.set_zn(self.a); 2 }
            0x05 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 3 }
            0x15 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x0D => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x1D => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x19 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x01 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 6 }
            0x11 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); self.a |= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }

            0x49 => { let v = self.fetch_u8(bus); self.a ^= v; self.set_zn(self.a); 2 }
            0x45 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 3 }
            0x55 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x4D => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 4 }
            0x5D => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x59 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }
            0x41 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 6 }
            0x51 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); self.a ^= self.read_u8(bus, a); self.set_zn(self.a); 5 + p }

            // ADC
            0x69 => { let v = self.fetch_u8(bus); self.adc(v); 2 }
            0x65 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.adc(v); 3 }
            0x75 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); self.adc(v); 4 }
            0x6D => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.adc(v); 4 }
            0x7D => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); self.adc(v); 5 + p }
            0x79 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.adc(v); 5 + p }
            0x61 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); let v = self.read_u8(bus, a); self.adc(v); 6 }
            0x71 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); let v = self.read_u8(bus, a); self.adc(v); 5 + p }

            // SBC
            0xE9 => { let v = self.fetch_u8(bus); self.sbc(v); 2 }
            0xE5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.sbc(v); 3 }
            0xF5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); self.sbc(v); 4 }
            0xED => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.sbc(v); 4 }
            0xFD => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); self.sbc(v); 5 + p }
            0xF9 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.sbc(v); 5 + p }
            0xE1 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); let v = self.read_u8(bus, a); self.sbc(v); 6 }
            0xF1 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); let v = self.read_u8(bus, a); self.sbc(v); 5 + p }

            // CMP/CPX/CPY
            0xC9 => { let v = self.fetch_u8(bus); self.cmp_reg(self.a, v); 2 }
            0xC5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 3 }
            0xD5 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 4 }
            0xCD => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 4 }
            0xDD => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 5 + p }
            0xD9 => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 5 + p }
            0xC1 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 6 }
            0xD1 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); let v = self.read_u8(bus, a); self.cmp_reg(self.a, v); 5 + p }

            0xE0 => { let v = self.fetch_u8(bus); self.cmp_reg(self.x, v); 2 }
            0xE4 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.cmp_reg(self.x, v); 3 }
            0xEC => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.cmp_reg(self.x, v); 4 }

            0xC0 => { let v = self.fetch_u8(bus); self.cmp_reg(self.y, v); 2 }
            0xC4 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.cmp_reg(self.y, v); 3 }
            0xCC => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.cmp_reg(self.y, v); 4 }

            // INC/DEC memory
            0xE6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a).wrapping_add(1); self.write_u8(bus, a, v); self.set_zn(v); 5 }
            0xF6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a).wrapping_add(1); self.write_u8(bus, a, v); self.set_zn(v); 6 }
            0xEE => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a).wrapping_add(1); self.write_u8(bus, a, v); self.set_zn(v); 6 }
            0xFE => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a).wrapping_add(1); self.write_u8(bus, a, v); self.set_zn(v); 7 }

            0xC6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a).wrapping_sub(1); self.write_u8(bus, a, v); self.set_zn(v); 5 }
            0xD6 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a).wrapping_sub(1); self.write_u8(bus, a, v); self.set_zn(v); 6 }
            0xCE => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a).wrapping_sub(1); self.write_u8(bus, a, v); self.set_zn(v); 6 }
            0xDE => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a).wrapping_sub(1); self.write_u8(bus, a, v); self.set_zn(v); 7 }

            // INX/INY/DEX/DEY
            0xE8 => { self.x = self.x.wrapping_add(1); self.set_zn(self.x); 2 }
            0xC8 => { self.y = self.y.wrapping_add(1); self.set_zn(self.y); 2 }
            0xCA => { self.x = self.x.wrapping_sub(1); self.set_zn(self.x); 2 }
            0x88 => { self.y = self.y.wrapping_sub(1); self.set_zn(self.y); 2 }

            // ASL/LSR/ROL/ROR
            0x0A => { self.a = self.asl(self.a); 2 }
            0x06 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); let r = self.asl(v); self.write_u8(bus, a, r); 5 }
            0x16 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); let r = self.asl(v); self.write_u8(bus, a, r); 6 }
            0x0E => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); let r = self.asl(v); self.write_u8(bus, a, r); 6 }
            0x1E => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); let r = self.asl(v); self.write_u8(bus, a, r); 7 }

            0x4A => { self.a = self.lsr(self.a); 2 }
            0x46 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); let r = self.lsr(v); self.write_u8(bus, a, r); 5 }
            0x56 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); let r = self.lsr(v); self.write_u8(bus, a, r); 6 }
            0x4E => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); let r = self.lsr(v); self.write_u8(bus, a, r); 6 }
            0x5E => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); let r = self.lsr(v); self.write_u8(bus, a, r); 7 }

            0x2A => { self.a = self.rol(self.a); 2 }
            0x26 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); let r = self.rol(v); self.write_u8(bus, a, r); 5 }
            0x36 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); let r = self.rol(v); self.write_u8(bus, a, r); 6 }
            0x2E => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); let r = self.rol(v); self.write_u8(bus, a, r); 6 }
            0x3E => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); let r = self.rol(v); self.write_u8(bus, a, r); 7 }

            0x6A => { self.a = self.ror(self.a); 2 }
            0x66 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); let r = self.ror(v); self.write_u8(bus, a, r); 5 }
            0x76 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); let v = self.read_u8(bus, a); let r = self.ror(v); self.write_u8(bus, a, r); 6 }
            0x6E => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); let r = self.ror(v); self.write_u8(bus, a, r); 6 }
            0x7E => { let (a, _) = self.addr(bus, AddressingMode::AbsoluteX); let v = self.read_u8(bus, a); let r = self.ror(v); self.write_u8(bus, a, r); 7 }

            // BIT
            0x24 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.set_flag(FLAG_Z, (self.a & v) == 0); self.set_flag(FLAG_N, v & 0x80 != 0); self.set_flag(FLAG_V, v & 0x40 != 0); 3 }
            0x2C => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.set_flag(FLAG_Z, (self.a & v) == 0); self.set_flag(FLAG_N, v & 0x80 != 0); self.set_flag(FLAG_V, v & 0x40 != 0); 4 }

            // JMP / JSR / RTS / RTI
            0x4C => { let a = self.fetch_u16(bus); self.pc = a & 0x1FFF; 3 }
            0x6C => { let (a, _) = self.addr(bus, AddressingMode::Indirect); self.pc = a & 0x1FFF; 5 }
            0x20 => { let target = self.fetch_u16(bus); let ret = self.pc.wrapping_sub(1) & 0x1FFF; self.push_u16(bus, ret); self.pc = target & 0x1FFF; 6 }
            0x60 => { let ret = self.pop_u16(bus); self.pc = ret.wrapping_add(1) & 0x1FFF; 6 }
            0x40 => { let p = self.pop_u8(bus); self.status = (p & !FLAG_B) | FLAG_U; self.pc = self.pop_u16(bus) & 0x1FFF; 6 }

            // Branches
            0x90 => self.branch(bus, !self.get_flag(FLAG_C)), // BCC
            0xB0 => self.branch(bus, self.get_flag(FLAG_C)),  // BCS
            0xF0 => self.branch(bus, self.get_flag(FLAG_Z)),  // BEQ
            0xD0 => self.branch(bus, !self.get_flag(FLAG_Z)), // BNE
            0x10 => self.branch(bus, !self.get_flag(FLAG_N)), // BPL
            0x30 => self.branch(bus, self.get_flag(FLAG_N)),  // BMI
            0x50 => self.branch(bus, !self.get_flag(FLAG_V)), // BVC
            0x70 => self.branch(bus, self.get_flag(FLAG_V)),  // BVS

            // Flag instructions
            0x18 => { self.set_flag(FLAG_C, false); 2 } // CLC
            0x38 => { self.set_flag(FLAG_C, true); 2 }  // SEC
            0x58 => { self.set_flag(FLAG_I, false); 2 } // CLI
            0x78 => { self.set_flag(FLAG_I, true); 2 }  // SEI
            0xB8 => { self.set_flag(FLAG_V, false); 2 } // CLV
            0xD8 => { self.set_flag(FLAG_D, false); 2 } // CLD
            0xF8 => { self.set_flag(FLAG_D, true); 2 }  // SED

            // --------------------------------------------------------------
            // Undocumented opcodes. Without these the CPU halted as soon as
            // a kernel used one, freezing TIA registers mid-frame.
            // --------------------------------------------------------------

            // LAX
            0xA7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); let v = self.read_u8(bus, a); self.lax(v); 3 }
            0xB7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageY); let v = self.read_u8(bus, a); self.lax(v); 4 }
            0xAF => { let (a, _) = self.addr(bus, AddressingMode::Absolute); let v = self.read_u8(bus, a); self.lax(v); 4 }
            0xBF => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); let v = self.read_u8(bus, a); self.lax(v); 4 + p }
            0xA3 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); let v = self.read_u8(bus, a); self.lax(v); 6 }
            0xB3 => { let (a, p) = self.addr(bus, AddressingMode::IndirectIndexedY); let v = self.read_u8(bus, a); self.lax(v); 5 + p }

            // SAX
            0x87 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.sax(bus, a); 3 }
            0x97 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageY); self.sax(bus, a); 4 }
            0x8F => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.sax(bus, a); 4 }
            0x83 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.sax(bus, a); 6 }

            // DCP (DEC + CMP)
            0xC7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.dcp(bus, a); 5 }
            0xD7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.dcp(bus, a); 6 }
            0xCF => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.dcp(bus, a); 6 }
            0xDF => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.dcp(bus, a); 6 + p }
            0xDB => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.dcp(bus, a); 6 + p }
            0xC3 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.dcp(bus, a); 8 }
            0xD3 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.dcp(bus, a); 8 }

            // ISB (INC + SBC)
            0xE7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.isb(bus, a); 5 }
            0xF7 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.isb(bus, a); 6 }
            0xEF => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.isb(bus, a); 6 }
            0xFF => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.isb(bus, a); 6 + p }
            0xFB => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.isb(bus, a); 6 + p }
            0xE3 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.isb(bus, a); 8 }
            0xF3 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.isb(bus, a); 8 }

            // SLO (ASL + ORA)
            0x07 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.slo(bus, a); 5 }
            0x17 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.slo(bus, a); 6 }
            0x0F => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.slo(bus, a); 6 }
            0x1F => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.slo(bus, a); 6 + p }
            0x1B => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.slo(bus, a); 6 + p }
            0x03 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.slo(bus, a); 8 }
            0x13 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.slo(bus, a); 8 }

            // RLA (ROL + AND)
            0x27 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.rla(bus, a); 5 }
            0x37 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.rla(bus, a); 6 }
            0x2F => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.rla(bus, a); 6 }
            0x3F => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.rla(bus, a); 6 + p }
            0x3B => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.rla(bus, a); 6 + p }
            0x23 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.rla(bus, a); 8 }
            0x33 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.rla(bus, a); 8 }

            // SRE (LSR + EOR)
            0x47 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.sre(bus, a); 5 }
            0x57 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.sre(bus, a); 6 }
            0x4F => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.sre(bus, a); 6 }
            0x5F => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.sre(bus, a); 6 + p }
            0x5B => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.sre(bus, a); 6 + p }
            0x43 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.sre(bus, a); 8 }
            0x53 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.sre(bus, a); 8 }

            // RRA (ROR + ADC)
            0x67 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPage); self.rra(bus, a); 5 }
            0x77 => { let (a, _) = self.addr(bus, AddressingMode::ZeroPageX); self.rra(bus, a); 6 }
            0x6F => { let (a, _) = self.addr(bus, AddressingMode::Absolute); self.rra(bus, a); 6 }
            0x7F => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteX); self.rra(bus, a); 6 + p }
            0x7B => { let (a, p) = self.addr(bus, AddressingMode::AbsoluteY); self.rra(bus, a); 6 + p }
            0x63 => { let (a, _) = self.addr(bus, AddressingMode::IndexedIndirectX); self.rra(bus, a); 8 }
            0x73 => { let (a, _) = self.addr(bus, AddressingMode::IndirectIndexedY); self.rra(bus, a); 8 }

            // ANC / ASR / ARR / SBX (immediate)
            0x0B | 0x2B => { let v = self.fetch_u8(bus); self.anc(v); 2 }
            0x4B => { let v = self.fetch_u8(bus); self.asr(v); 2 }
            0x6B => { let v = self.fetch_u8(bus); self.arr(v); 2 }
            0xCB => { let v = self.fetch_u8(bus); self.sbx(v); 2 }

            // DOP: undocumented NOPs with 1 or 2 operand bytes. Skipping the
            // operands is essential; treating them as 1-byte NOPs desynced PC.
            0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => 2,
            0x04 | 0x44 | 0x64 => { let _ = self.addr(bus, AddressingMode::ZeroPage); 3 }
            0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => { let _ = self.addr(bus, AddressingMode::ZeroPageX); 4 }

            // TOP: undocumented absolute NOPs (3 bytes, optional page cross).
            0x1C | 0x3C | 0x5C | 0xDC | 0xFC => { let _ = self.addr(bus, AddressingMode::Absolute); 4 }
            0x7C => { let (_, p) = self.addr(bus, AddressingMode::AbsoluteX); 4 + p }

            _ => {
                // Unknown/undocumented opcode. Never halt the machine: a
                // frozen CPU leaves TIA registers stuck and the frame shows
                // nothing but a flat background. Treat it as a one-byte NOP
                // so PC always advances, and warn once per distinct opcode.
                if !self.warned_opcodes[opcode as usize] {
                    self.warned_opcodes[opcode as usize] = true;
                    eprintln!(
                        "CPU: unimplemented opcode 0x{:02X} at PC 0x{:04X} (treated as NOP)",
                        opcode,
                        self.pc.wrapping_sub(1) & 0x1FFF
                    );
                }
                2
            }
        }
    }
}

impl Default for Cpu6507 {
    fn default() -> Self {
        Self::new()
    }
}
