//! gt4rs: Gran Turismo 4 (and the Spec II mod) read from a disc image, written from the documented formats.
//!
//! Layers, bottom up: [`iso`] (the disc's file system), [`vol`] (GT4.VOL's file index), [`elf`] (the boot program),
//! [`adc`] (the menus' compiled scripts). [`disc::Disc`] ties them together.

pub mod actors;
pub mod adc;
pub mod classes;
pub mod disc;
pub mod ee_float;
pub mod elf;
pub mod float_text;
pub mod iso;
pub mod layout;
pub mod members;
pub mod native;
pub mod packing;
pub mod project;
pub mod runtime;
pub mod vm;
pub mod vol;
pub mod widget;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Format(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn fmt_err<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Format(s.into()))
}

pub(crate) fn u16le(b: &[u8], at: usize) -> Result<u16> {
    match b.get(at..at + 2) {
        Some(s) => Ok(u16::from_le_bytes([s[0], s[1]])),
        None => fmt_err("read past the end"),
    }
}

pub(crate) fn u32le(b: &[u8], at: usize) -> Result<u32> {
    match b.get(at..at + 4) {
        Some(s) => Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]])),
        None => fmt_err("read past the end"),
    }
}
