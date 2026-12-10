use atari_emu::{cartridge::Cartridge,console,cpu::{Bus,Cpu},hardware::{Atari,HEIGHT,WIDTH}};
use std::path::PathBuf;
struct Ram([u8;8192]);
impl Bus for Ram{fn read(&mut self,a:u16)->u8{self.0[a as usize&8191]}fn write(&mut self,a:u16,v:u8){self.0[a as usize&8191]=v}}
#[test]fn cpu_executes_load_store_transfer_and_nop(){let mut mem=Ram([0;8192]);mem.0[..6].copy_from_slice(&[0xa9,0x2a,0x85,0x80,0xaa,0xea]);let mut cpu=Cpu::default();for _ in 0..4{cpu.step(&mut mem).unwrap();}assert_eq!(mem.0[0x80],0x2a);assert_eq!(cpu.x,0x2a);assert_eq!(cpu.cycles,9);}
#[test]fn unsupported_opcode_is_reported(){let mut mem=Ram([0;8192]);mem.0[0]=0x02;let mut cpu=Cpu::default();let e=cpu.step(&mut mem).unwrap_err();assert_eq!(e.0,0x02);assert_eq!(e.1,0);}
#[test]fn reset_reads_cartridge_reset_vector(){let mut bytes=vec![0;4096];bytes[0xffc]=0x00;bytes[0xffd]=0x10;let c=Cartridge{path:PathBuf::from("test.bin"),title:"test".into(),bytes};let mut m=Atari::default();m.mount(c);assert_eq!(m.cpu.pc,0x1000);}
#[test]fn console_reports_cpu_registers(){let mut m=Atari::default();assert!(console::execute("cpu registers",&mut m).contains("PC=0000"));}
#[test]fn framebuffer_has_visible_frame_size(){let m=Atari::default();assert_eq!(m.framebuffer.len(),WIDTH*HEIGHT);assert_eq!(HEIGHT,192);}
