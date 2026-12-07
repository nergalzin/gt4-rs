//! GT4.VOL: the file index the game reads (docs/FORMATS.md "Volumes"), and the files' stored form.

use crate::iso::{Iso, SECTOR};
use crate::{Result, fmt_err, u16le, u32le};
use flate2::read::DeflateDecoder;
use std::collections::HashMap;
use std::io::Read;

pub const MAGIC: u32 = 0xACB9_90AD;
const PAGE: usize = 0x800;
const PACKED_MAGIC: [u8; 4] = [0xC5, 0xEE, 0xF7, 0xFF];

#[derive(Clone, Debug)]
pub struct VolFile {
    pub path: String,
    /// Where the stored bytes start in the disc image.
    pub offset: u64,
    /// Bytes on the disc.
    pub stored: u32,
    /// Bytes once unpacked.
    pub size: u32,
    pub packed: bool,
}

pub struct Volume {
    pub name: String,
    /// Where the volume starts in the image.
    pub base: u64,
    /// The bytes of the index (what a disc's fingerprint covers).
    pub index_size: u32,
    pub files: Vec<VolFile>,
}

/// Raw DEFLATE of at most `size` bytes (a stream may have no end marker).
fn inflate(data: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut out = vec![0u8; size];
    let mut d = DeflateDecoder::new(data);
    let mut got = 0;
    while got < size {
        match d.read(&mut out[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) => return fmt_err(format!("packed data does not inflate: {e}")),
        }
    }
    out.truncate(got);
    Ok(out)
}

impl Volume {
    /// The volume of `length` bytes at `base`; None when it is no volume with the index.
    pub fn open(iso: &Iso, name: &str, base: u64, length: u64) -> Result<Option<Volume>> {
        let mut head = [0u8; 8];
        iso.read_at(base, &mut head)?;
        if u32le(&head, 0)? != MAGIC {
            return Ok(None);
        }
        // The index starts on a later page with the magic followed by u16 1, u16 3.
        let mut at = None;
        let mut page = 1u64;
        while (page + 1) * PAGE as u64 <= length {
            iso.read_at(base + page * PAGE as u64, &mut head)?;
            if u32le(&head, 0)? == MAGIC && u16le(&head, 4)? == 1 && u16le(&head, 6)? == 3 {
                at = Some(page * PAGE as u64);
                break;
            }
            page += 1;
        }
        let Some(index_at) = at else { return Ok(None) };
        let header = iso.read_vec(base + index_at, 0x40)?;
        let index_size = u32le(&header, 8)?;
        let index_pages = u32le(&header, 12)? as u64;
        let page_size = u16le(&header, 0x10)? as usize;
        let count = u16le(&header, 0x12)? as usize;
        if page_size != PAGE || index_size < 0x40 || count == 0 {
            return fmt_err("GT4.VOL: the index header is not one this reads");
        }
        let index = iso.read_vec(base + index_at, index_size as usize)?;
        let mut ends = Vec::with_capacity(count + 1);
        for i in 0..=count {
            ends.push((u32le(&index, 0x40 + 4 * i)? ^ (0x14AC_327Au32.wrapping_mul(i as u32 + 1))) as usize);
        }
        let data_start = index_at + (index_pages) * SECTOR_VOL;

        // Every page's entries; folders and files by id, paths worked out after.
        struct Raw {
            parent: u32,
            name: String,
            kind: u8,
            folder_id: u32,
            page: u32,
            stored: u32,
            size: u32,
        }
        let mut raws: Vec<Raw> = Vec::new();
        for i in 0..count {
            let (from, to) = (ends[i], ends[i + 1]);
            if from > to || to > index.len() {
                return fmt_err("GT4.VOL: a page runs outside the index");
            }
            let mut p = inflate(&index[from..to], PAGE)?;
            if p.len() < PAGE {
                return fmt_err("GT4.VOL: a page is short");
            }
            for b in p.iter_mut() {
                *b ^= 0x55;
            }
            let kind = i16::from_le_bytes([p[0], p[1]]);
            if kind != 0 {
                continue; // a search page: not needed to list the files
            }
            let items = i16::from_le_bytes([p[2], p[3]]) as usize;
            for e in 0..items / 2 {
                let rec = PAGE - 8 * (e + 1);
                let (ko, ks, vo, vs) = (
                    u16le(&p, rec)? as usize,
                    u16le(&p, rec + 2)? as usize,
                    u16le(&p, rec + 4)? as usize,
                    u16le(&p, rec + 6)? as usize,
                );
                let (Some(key), Some(val)) = (p.get(ko..ko + ks), p.get(vo..vo + vs)) else {
                    return fmt_err("GT4.VOL: an entry runs outside its page");
                };
                if key.len() < 4 || val.is_empty() {
                    return fmt_err("GT4.VOL: an entry is too short");
                }
                let parent = u32::from_be_bytes([key[0], key[1], key[2], key[3]]);
                let name = String::from_utf8_lossy(&key[4..]).to_string();
                let mut r = Raw { parent, name, kind: val[0], folder_id: 0, page: 0, stored: 0, size: 0 };
                match val[0] {
                    0 => r.folder_id = u32le(val, 1)?,
                    1 => r.page = u32le(val, 1)?, // time at 5
                    2 => r.page = u32le(val, 1)?,
                    k => return fmt_err(format!("GT4.VOL: an entry of kind {k}")),
                }
                match val[0] {
                    1 => r.size = u32le(val, 9)?,
                    2 => r.stored = u32le(val, 9)?, // then the size
                    _ => {}
                }
                if val[0] == 2 {
                    r.size = u32le(val, 13)?;
                }
                if val[0] == 1 {
                    r.stored = r.size;
                }
                raws.push(r);
            }
        }
        // Folder ids to (parent, name); the root is "." (id 1, parent 0).
        let mut folders: HashMap<u32, (u32, String)> = HashMap::new();
        for r in raws.iter().filter(|r| r.kind == 0) {
            folders.insert(r.folder_id, (r.parent, r.name.clone()));
        }
        let path_of = |mut id: u32| -> String {
            let mut parts = Vec::new();
            let mut guard = 0;
            while id != 0 && guard < 64 {
                match folders.get(&id) {
                    Some((parent, name)) => {
                        if name != "." {
                            parts.push(name.clone());
                        }
                        id = *parent;
                    }
                    None => break,
                }
                guard += 1;
            }
            parts.reverse();
            parts.join("/")
        };
        let mut files = Vec::new();
        for r in raws.iter().filter(|r| r.kind != 0) {
            let dir = path_of(r.parent);
            let path = if dir.is_empty() { r.name.clone() } else { format!("{dir}/{}", r.name) };
            files.push(VolFile {
                path,
                offset: base + data_start + r.page as u64 * SECTOR_VOL,
                stored: r.stored,
                size: r.size,
                packed: r.kind == 2,
            });
        }
        Ok(Some(Volume { name: name.to_string(), base, index_size, files }))
    }

    /// A file's bytes, unpacked.
    pub fn read(&self, iso: &Iso, f: &VolFile) -> Result<Vec<u8>> {
        let stored = iso.read_vec(f.offset, f.stored as usize)?;
        if !f.packed {
            return Ok(stored);
        }
        if stored.len() < 8 || stored[..4] != PACKED_MAGIC {
            return fmt_err(format!("{}: a packed file without its header", f.path));
        }
        let minus = i32::from_le_bytes([stored[4], stored[5], stored[6], stored[7]]);
        let size = minus.wrapping_neg() as usize;
        if size != f.size as usize {
            return fmt_err(format!("{}: packed size {} against the index's {}", f.path, size, f.size));
        }
        inflate(&stored[8..], size)
    }
}

const SECTOR_VOL: u64 = SECTOR;
