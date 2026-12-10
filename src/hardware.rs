use crate::{cartridge::Cartridge,cpu::{Bus,Cpu,CpuError,CpuView}};
pub const WIDTH:usize=160;pub const HEIGHT:usize=192;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum VideoStandard{Ntsc,Pal}
impl Default for VideoStandard{fn default()->Self{Self::Ntsc}}
#[derive(Clone,Debug)]pub struct MachineView{pub cpu:CpuView,pub scanline:u16,pub frame:u64,pub ram_used:usize,pub cycles:u64,pub tia:[u8;64],pub riot_timer:u8,pub rom_name:Option<String>}
pub struct Atari{pub cpu:Cpu,pub video:VideoStandard,pub paused:bool,pub frame:u64,pub scanline:u16,ram:[u8;128],tia:[u8;64],riot:[u8;32],pub framebuffer:Vec<u32>,pub cartridge:Option<Cartridge>,riot_timer:u8}
impl Default for Atari{fn default()->Self{Self{cpu:Cpu::default(),video:VideoStandard::Ntsc,paused:true,frame:0,scanline:0,ram:[0;128],tia:[0;64],riot:[0;32],framebuffer:vec![0xff000000;WIDTH*HEIGHT],cartridge:None,riot_timer:0}}}
impl Atari{
 pub fn mount(&mut self,c:Cartridge){self.cartridge=Some(c);self.reset()}
 pub fn reset(&mut self){self.ram=[0;128];self.tia=[0;64];self.riot=[0;32];self.scanline=0;self.frame=0;self.cpu=Cpu::default();let mut b=MachineBus{ram:&mut self.ram,tia:&mut self.tia,riot:&mut self.riot,cart:self.cartridge.as_ref(),timer:&mut self.riot_timer};self.cpu.reset(&mut b)}
 pub fn step(&mut self)->Result<u8,CpuError>{let mut b=MachineBus{ram:&mut self.ram,tia:&mut self.tia,riot:&mut self.riot,cart:self.cartridge.as_ref(),timer:&mut self.riot_timer};let c=self.cpu.step(&mut b)?;drop(b);for _ in 0..c as usize*3{self.clock_pixel()}Ok(c)}
 fn clock_pixel(&mut self){let lines=if self.video==VideoStandard::Pal{312}else{262};if self.scanline<HEIGHT as u16{let color=atari_color(self.tia[9]);let y=self.scanline as usize;self.framebuffer[y*WIDTH..(y+1)*WIDTH].fill(color)}self.scanline+=1;if self.scanline>=lines{self.scanline=0;self.frame=self.frame.wrapping_add(1)}}
 pub fn view(&self)->MachineView{MachineView{cpu:self.cpu.view(),scanline:self.scanline,frame:self.frame,ram_used:self.ram.iter().filter(|v|**v!=0).count(),cycles:self.cpu.cycles,tia:self.tia,riot_timer:self.riot_timer,rom_name:self.cartridge.as_ref().map(|c|c.title.clone())}}
 pub fn peek(&self,a:u16)->u8{let a=a&0x1fff;if a&0x1000!=0{return self.cartridge.as_ref().map(|c|c.read(a)).unwrap_or(0xff)}if a&0x80==0{return self.tia[(a as usize)&63]}if a&0x200!=0{return if a&31==4{self.riot_timer}else{self.riot[(a as usize)&31]}}self.ram[(a as usize)&127]}
}
fn atari_color(v:u8)->u32{let h=v>>4;let l=(v&14)as u32*8+32;let(r,g,b)=match h{0=>(l,l,l),1|2|3=>(l,l/2,0),4=>(l,0,0),5|6=>(l,0,l/2),7=>(l/3,0,l),8=>(0,0,l),9|10=>(0,l/2,l),11=>(0,l,l/2),12=>(0,l,0),13|14=>(l,l/2,0),_=>(l/2,l/2,l/2)};0xff000000|((r&255)<<16)|((g&255)<<8)|(b&255)}
struct MachineBus<'a>{ram:&'a mut[u8;128],tia:&'a mut[u8;64],riot:&'a mut[u8;32],cart:Option<&'a Cartridge>,timer:&'a mut u8}
impl Bus for MachineBus<'_>{fn read(&mut self,a:u16)->u8{let a=a&0x1fff;if a&0x1000!=0{return self.cart.map(|c|c.read(a)).unwrap_or(0xff)}if a&0x80==0{return self.tia[(a as usize)&63]}if a&0x200!=0{return if a&31==4{*self.timer}else{self.riot[(a as usize)&31]}}self.ram[(a as usize)&127]}fn write(&mut self,a:u16,v:u8){let a=a&0x1fff;if a&0x1000!=0{return}if a&0x80==0{self.tia[(a as usize)&63]=v}else if a&0x200!=0{let i=(a as usize)&31;self.riot[i]=v;if i==4{*self.timer=v}}else{self.ram[(a as usize)&127]=v}}}
