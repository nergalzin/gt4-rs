//! ISO 9660 with 2048-byte sectors: the primary volume descriptor, directories, files by path.

use crate::{Result, fmt_err, u32le};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub const SECTOR: u64 = 2048;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub lba: u32,
    pub size: u32,
    pub is_dir: bool,
}

pub struct Iso {
    file: File,
    len: u64,
    root: Entry,
    pub volume_id: String,
}

impl Iso {
    pub fn open(path: impl AsRef<Path>) -> Result<Iso> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut pvd = [0u8; 2048];
        file.read_exact_at(&mut pvd, 16 * SECTOR)
            .map_err(|_| crate::Error::Format("not a disc image: too small".into()))?;
        if &pvd[1..6] != b"CD001" || pvd[0] != 1 {
            return fmt_err("not a disc image: no ISO 9660 primary volume descriptor");
        }
        let volume_id = String::from_utf8_lossy(&pvd[40..72]).trim().to_string();
        let root = record(&pvd[156..190])?.1;
        Ok(Iso { file, len, root, volume_id })
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.file.read_exact_at(buf, offset)?;
        Ok(())
    }

    pub fn read_vec(&self, offset: u64, size: usize) -> Result<Vec<u8>> {
        let mut v = vec![0u8; size];
        self.read_at(offset, &mut v)?;
        Ok(v)
    }

    /// The entries of a directory ("" is the root; "IRX" or "IRX/SUB").
    pub fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        let mut at = self.root.clone();
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            let next = self.read_dir(&at)?.into_iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(part));
            match next {
                Some(e) => at = e,
                None => return fmt_err(format!("no folder {dir} on the disc")),
            }
        }
        self.read_dir(&at)
    }

    /// A file by its path, case ignored.
    pub fn find(&self, path: &str) -> Result<Option<Entry>> {
        let (dir, name) = match path.rsplit_once('/') {
            Some((d, n)) => (d, n),
            None => ("", path),
        };
        Ok(self.list(dir)?.into_iter().find(|e| !e.is_dir && e.name.eq_ignore_ascii_case(name)))
    }

    pub fn read_file(&self, e: &Entry) -> Result<Vec<u8>> {
        self.read_vec(e.lba as u64 * SECTOR, e.size as usize)
    }

    fn read_dir(&self, dir: &Entry) -> Result<Vec<Entry>> {
        let data = self.read_vec(dir.lba as u64 * SECTOR, dir.size as usize)?;
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < data.len() {
            let len = data[i] as usize;
            if len == 0 {
                i = (i / SECTOR as usize + 1) * SECTOR as usize; // records do not cross sectors
                continue;
            }
            let Some(rec) = data.get(i..i + len) else { break };
            let (skip, e) = record(rec)?;
            if !skip {
                out.push(e);
            }
            i += len;
        }
        Ok(out)
    }
}

/// One directory record: (is "." or "..", the entry). Names lose their ";1".
fn record(r: &[u8]) -> Result<(bool, Entry)> {
    if r.len() < 34 {
        return fmt_err("directory record too short");
    }
    let name_len = r[32] as usize;
    let raw = r.get(33..33 + name_len).ok_or_else(|| crate::Error::Format("directory name past the record".into()))?;
    let dot = name_len == 1 && (raw[0] == 0 || raw[0] == 1);
    let mut name = String::from_utf8_lossy(raw).to_string();
    if let Some(semi) = name.find(';') {
        name.truncate(semi);
    }
    if name.ends_with('.') {
        name.pop();
    }
    Ok((dot, Entry { name, lba: u32le(r, 2)?, size: u32le(r, 10)?, is_dir: r[25] & 2 != 0 }))
}
