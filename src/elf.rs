//! The boot ELF, which on the Online Public Beta's disc (and so Spec II's) is the game program itself.

use crate::{Result, fmt_err, u16le, u32le};

/// The loaded segments laid out as one image from the lowest load address, the gaps zero.
pub struct Image {
    pub entry: u32,
    pub load_address: u32,
    pub bytes: Vec<u8>,
}

impl Image {
    pub fn from_elf(elf: &[u8]) -> Result<Image> {
        if elf.get(..4) != Some(b"\x7fELF") {
            return fmt_err("the boot program is not an ELF");
        }
        let phoff = u32le(elf, 0x1C)? as usize;
        let phsize = u16le(elf, 0x2A)? as usize;
        let phnum = u16le(elf, 0x2C)? as usize;
        let mut segs = Vec::new(); // (vaddr, bytes)
        for i in 0..phnum {
            let at = phoff + i * phsize;
            if u32le(elf, at)? != 1 {
                continue; // PT_LOAD only
            }
            let (offset, vaddr, filesz) =
                (u32le(elf, at + 4)? as usize, u32le(elf, at + 8)?, u32le(elf, at + 16)? as usize);
            if filesz == 0 {
                continue;
            }
            let Some(b) = elf.get(offset..offset + filesz) else { return fmt_err("an ELF segment runs past the file") };
            segs.push((vaddr, b));
        }
        let Some(lo) = segs.iter().map(|s| s.0).min() else { return fmt_err("the ELF has no loaded segments") };
        let hi = segs.iter().map(|s| s.0 + s.1.len() as u32).max().unwrap_or(lo);
        let mut bytes = vec![0u8; (hi - lo) as usize];
        for (v, b) in segs {
            let at = (v - lo) as usize;
            bytes[at..at + b.len()].copy_from_slice(b); // in order: a later segment lies over an earlier one
        }
        Ok(Image { entry: u32le(elf, 0x18)?, load_address: lo, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elf(segs: &[(u32, &[u8])]) -> Vec<u8> {
        let mut h = vec![0u8; 0x34];
        h[..4].copy_from_slice(b"\x7fELF");
        h[0x18..0x1C].copy_from_slice(&0x100008u32.to_le_bytes());
        h[0x1C..0x20].copy_from_slice(&0x34u32.to_le_bytes());
        h[0x2A..0x2C].copy_from_slice(&32u16.to_le_bytes());
        h[0x2C..0x2E].copy_from_slice(&(segs.len() as u16).to_le_bytes());
        let mut data_at = 0x34 + 32 * segs.len();
        let mut ph = Vec::new();
        let mut body = Vec::new();
        for (v, b) in segs {
            let mut p = vec![0u8; 32];
            p[..4].copy_from_slice(&1u32.to_le_bytes());
            p[4..8].copy_from_slice(&(data_at as u32).to_le_bytes());
            p[8..12].copy_from_slice(&v.to_le_bytes());
            p[16..20].copy_from_slice(&(b.len() as u32).to_le_bytes());
            ph.extend(p);
            body.extend(*b);
            data_at += b.len();
        }
        [h, ph, body].concat()
    }

    #[test]
    fn segments_are_laid_out_from_the_lowest_address() {
        let img = Image::from_elf(&elf(&[(0x100, &[1, 2, 3, 4]), (0x108, &[9, 9])])).unwrap();
        assert_eq!((img.load_address, img.entry), (0x100, 0x100008));
        assert_eq!(img.bytes, vec![1, 2, 3, 4, 0, 0, 0, 0, 9, 9]);
    }

    #[test]
    fn a_later_segment_lies_over_an_earlier_one() {
        let img = Image::from_elf(&elf(&[(0x100, &[1, 1, 1, 1]), (0x101, &[7, 7])])).unwrap();
        assert_eq!(img.bytes, vec![1, 7, 7, 1]);
    }

    #[test]
    fn no_elf_is_an_error() {
        assert!(Image::from_elf(b"nope").is_err());
    }
}
