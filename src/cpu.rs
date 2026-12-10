use std::fmt;
pub trait Bus{fn read(&mut self,a:u16)->u8;fn write(&mut self,a:u16,v:u8);}
#[derive(Clone,Copy,Debug,Default)]pub struct CpuView{pub a:u8,pub x:u8,pub y:u8,pub sp:u8,pub pc:u16,pub cycles:u64}
#[derive(Debug)]pub struct CpuError(pub u8,pub u16);
impl fmt::Display for CpuError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"unsupported opcode 0x{:02X} at 0x{:04X}",self.0,self.1)}}
impl std::error::Error for CpuError{}
#[derive(Clone,Copy,Debug)]pub struct Cpu{pub a:u8,pub x:u8,pub y:u8,pub sp:u8,pub pc:u16,pub p:u8,pub cycles:u64}
impl Default for Cpu{fn default()->Self{Self{a:0,x:0,y:0,sp:0xfd,pc:0,p:0x24,cycles:0}}}
impl Cpu{
 const C:u8=1;const Z:u8=2;const I:u8=4;const V:u8=64;const N:u8=128;
 pub fn view(&self)->CpuView{CpuView{a:self.a,x:self.x,y:self.y,sp:self.sp,pc:self.pc,cycles:self.cycles}}
 fn fetch<B:Bus>(&mut self,b:&mut B)->u8{let v=b.read(self.pc);self.pc=self.pc.wrapping_add(1)&0x1fff;v}
 fn word<B:Bus>(&mut self,b:&mut B)->u16{let l=self.fetch(b)as u16;l|((self.fetch(b)as u16)<<8)}
 fn nz(&mut self,v:u8){self.p=(self.p&!(Self::N|Self::Z))|if v==0{Self::Z}else{0}|(v&Self::N)}
 fn push<B:Bus>(&mut self,b:&mut B,v:u8){b.write(0x100|self.sp as u16,v);self.sp=self.sp.wrapping_sub(1)}
 fn pop<B:Bus>(&mut self,b:&mut B)->u8{self.sp=self.sp.wrapping_add(1);b.read(0x100|self.sp as u16)}
 fn branch<B:Bus>(&mut self,b:&mut B,t:bool)->u8{let o=self.fetch(b)as i8;if !t{return 0}let old=self.pc;self.pc=self.pc.wrapping_add_signed(o as i16)&0x1fff;2+u8::from((old&0xff00)!=(self.pc&0xff00))}
 pub fn reset<B:Bus>(&mut self,b:&mut B){self.sp=0xfd;self.p=0x24;self.pc=b.read(0x1ffc)as u16|((b.read(0x1ffd)as u16)<<8);self.cycles=7}
 pub fn step<B:Bus>(&mut self,b:&mut B)->Result<u8,CpuError>{let pc=self.pc;let op=self.fetch(b);let c=match op{
 0xea=>2,
 0xa9=>{self.a=self.fetch(b);self.nz(self.a);2},0xa2=>{self.x=self.fetch(b);self.nz(self.x);2},0xa0=>{self.y=self.fetch(b);self.nz(self.y);2},
 0xa5|0xa6|0xa4=>{let a=self.fetch(b)as u16;let v=b.read(a);match op{0xa5=>self.a=v,0xa6=>self.x=v,_=>self.y=v}self.nz(v);3},
 0xad|0xae|0xac=>{let a=self.word(b);let v=b.read(a);match op{0xad=>self.a=v,0xae=>self.x=v,_=>self.y=v}self.nz(v);4},
 0xbd|0xb9=>{let base=self.word(b);let a=base.wrapping_add((if op==0xbd{self.x}else{self.y}) as u16);self.a=b.read(a);self.nz(self.a);4+u8::from(base&0xff00!=a&0xff00)},
 0x85|0x86|0x84=>{let a=self.fetch(b)as u16;b.write(a,match op{0x85=>self.a,0x86=>self.x,_=>self.y});3},
 0x8d|0x8e|0x8c=>{let a=self.word(b);b.write(a,match op{0x8d=>self.a,0x8e=>self.x,_=>self.y});4},
 0xaa=>{self.x=self.a;self.nz(self.x);2},0x8a=>{self.a=self.x;self.nz(self.a);2},0xa8=>{self.y=self.a;self.nz(self.y);2},0x98=>{self.a=self.y;self.nz(self.a);2},
 0xe8=>{self.x=self.x.wrapping_add(1);self.nz(self.x);2},0xc8=>{self.y=self.y.wrapping_add(1);self.nz(self.y);2},0xca=>{self.x=self.x.wrapping_sub(1);self.nz(self.x);2},0x88=>{self.y=self.y.wrapping_sub(1);self.nz(self.y);2},
 0x4c=>{self.pc=self.word(b)&0x1fff;3},0x20=>{let a=self.word(b);let r=self.pc.wrapping_sub(1);self.push(b,(r>>8)as u8);self.push(b,r as u8);self.pc=a&0x1fff;6},0x60=>{let l=self.pop(b)as u16;let h=self.pop(b)as u16;self.pc=(l|(h<<8)).wrapping_add(1)&0x1fff;6},
 0x10=>2+self.branch(b,self.p&Self::N==0),0x30=>2+self.branch(b,self.p&Self::N!=0),0x50=>2+self.branch(b,self.p&Self::V==0),0x70=>2+self.branch(b,self.p&Self::V!=0),0x90=>2+self.branch(b,self.p&Self::C==0),0xb0=>2+self.branch(b,self.p&Self::C!=0),0xd0=>2+self.branch(b,self.p&Self::Z==0),0xf0=>2+self.branch(b,self.p&Self::Z!=0),
 0x18=>{self.p&=!Self::C;2},0x38=>{self.p|=Self::C;2},0x58=>{self.p&=!Self::I;2},0x78=>{self.p|=Self::I;2},
 0x29=>{self.a&=self.fetch(b);self.nz(self.a);2},0x09=>{self.a|=self.fetch(b);self.nz(self.a);2},0x49=>{self.a^=self.fetch(b);self.nz(self.a);2},
 0x69|0xe9=>{let v=self.fetch(b);let v=if op==0xe9{!v}else{v};let s=self.a as u16+v as u16+(self.p&Self::C)as u16;let r=s as u8;self.p=(self.p&!(Self::C|Self::V))|if s>255{Self::C}else{0}|if (!(self.a^v)&(self.a^r)&128)!=0{Self::V}else{0};self.a=r;self.nz(r);2},
 0xc9|0xe0|0xc0=>{let v=self.fetch(b);let a=match op{0xc9=>self.a,0xe0=>self.x,_=>self.y};let r=a.wrapping_sub(v);self.p=(self.p&!Self::C)|if a>=v{Self::C}else{0};self.nz(r);2},
 0x48=>{self.push(b,self.a);3},0x68=>{self.a=self.pop(b);self.nz(self.a);4},0x08=>{self.push(b,self.p|0x30);3},0x28=>{self.p=(self.pop(b)&!0x30)|0x20;4},
 _=>return Err(CpuError(op,pc))};self.cycles+=c as u64;Ok(c)}
}
