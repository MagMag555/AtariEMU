use std::{fs,path::{Path,PathBuf}};
#[derive(Debug)] pub enum CartridgeError{Io(std::io::Error),UnsupportedSize(usize),Empty}
impl std::fmt::Display for CartridgeError{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{match self{Self::Io(e)=>write!(f,"could not read ROM: {e}"),Self::UnsupportedSize(n)=>write!(f,"unsupported ROM size: {n} bytes (this build supports 2 KiB and 4 KiB images)"),Self::Empty=>write!(f,"ROM file is empty")}}}
impl std::error::Error for CartridgeError{}
#[derive(Clone,Debug)] pub struct Cartridge{pub path:PathBuf,pub title:String,pub bytes:Vec<u8>}
impl Cartridge{
 pub fn load(path:impl AsRef<Path>)->Result<Self,CartridgeError>{let path=path.as_ref().to_path_buf();let bytes=fs::read(&path).map_err(CartridgeError::Io)?;if bytes.is_empty(){return Err(CartridgeError::Empty)}if !matches!(bytes.len(),2048|4096){return Err(CartridgeError::UnsupportedSize(bytes.len()))}let title=path.file_stem().and_then(|s|s.to_str()).unwrap_or("Untitled").to_owned();Ok(Self{path,title,bytes})}
 pub fn read(&self,address:u16)->u8{self.bytes[(address as usize)&(self.bytes.len()-1)]}
}
