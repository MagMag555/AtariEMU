use crate::hardware::Atari;
pub fn execute(line:&str,m:&mut Atari)->String{let p:Vec<_>=line.split_whitespace().collect();match p.as_slice(){
 ["help"]=>"help | version | system info|reset|pause|resume | rom info|unmount | cpu registers|cycles|step | tia status|scanline | riot status|timer | memory read <hex>".into(),
 ["version"]=>format!("AtariEMU {}",env!("CARGO_PKG_VERSION")),
 ["system","info"]=>{let v=m.view();format!("Atari 2600 {:?}; frame {}; scanline {}; ROM: {}",m.video,v.frame,v.scanline,v.rom_name.unwrap_or_else(||"none".into()))},
 ["system","reset"]=>{m.reset();"System reset".into()},["system","pause"]=>{m.paused=true;"Emulation paused".into()},["system","resume"]=>{m.paused=false;"Emulation resumed".into()},
 ["rom","info"]=>m.cartridge.as_ref().map(|c|format!("{} — {} bytes — {}",c.title,c.bytes.len(),c.path.display())).unwrap_or("No cartridge mounted".into()),
 ["rom","unmount"]=>{m.cartridge=None;m.reset();"Cartridge unloaded".into()},
 ["cpu","registers"]=>{let c=m.cpu.view();format!("A={:02X} X={:02X} Y={:02X} SP={:02X} PC={:04X}",c.a,c.x,c.y,c.sp,c.pc)},
 ["cpu","cycles"]=>format!("{}",m.cpu.cycles),["cpu","step"]=>match m.step(){Ok(c)=>format!("Executed instruction in {c} cycles"),Err(e)=>e.to_string()},
 ["tia","status"]=>{let v=m.view();format!("scanline={} frame={} COLUBK=0x{:02X}",v.scanline,v.frame,v.tia[9])},["tia","scanline"]=>format!("{}",m.scanline),
 ["riot","status"]=>format!("RIOT timer={}",m.view().riot_timer),["riot","timer"]=>format!("{}",m.view().riot_timer),
 ["memory","read",a]=>match u16::from_str_radix(a.trim_start_matches("0x").trim_start_matches('$'),16){Ok(a)=>format!("0x{a:04X}: 0x{:02X}",m.peek(a)),Err(_)=>"Invalid hexadecimal address".into()},
 _=>"Unknown command. Type help.".into()}}
