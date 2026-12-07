//! A disc image: its file system, its volumes' files together, its boot program.

use crate::elf::Image;
use crate::iso::Iso;
use crate::vol::{VolFile, Volume};
use crate::{Result, fmt_err};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct Info {
    /// "SCUS_974.36" from SYSTEM.CNF's BOOT2.
    pub serial: String,
    pub version: String,
    pub video: String,
    pub volume_id: String,
}

impl Info {
    /// "SCUS-97436": where the game keeps its saves.
    pub fn key(&self) -> String {
        self.serial.replace('_', "-").replace('.', "")
    }

    /// Spec II is built on the Online Public Beta's disc (SCUS-97436).
    pub fn is_online_beta_based(&self) -> bool {
        self.serial == "SCUS_974.36"
    }
}

pub struct Disc {
    pub iso: Iso,
    pub info: Info,
    pub volumes: Vec<Volume>,
    by_path: HashMap<String, (usize, usize)>,
}

fn parse_cnf(text: &str) -> Info {
    let mut info = Info::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "BOOT2" => {
                let name = v.rsplit(['\\', '/', ':']).next().unwrap_or(v);
                info.serial = name.split(';').next().unwrap_or(name).to_string();
            }
            "VER" => info.version = v.to_string(),
            "VMODE" => info.video = v.to_string(),
            _ => {}
        }
    }
    info
}

impl Disc {
    pub fn open(path: impl AsRef<Path>) -> Result<Disc> {
        let iso = Iso::open(path)?;
        let mut info = match iso.find("SYSTEM.CNF")? {
            Some(e) => parse_cnf(&String::from_utf8_lossy(&iso.read_file(&e)?)),
            None => Info::default(),
        };
        info.volume_id = iso.volume_id.clone();
        let mut volumes = Vec::new();
        for e in iso.list("")? {
            if e.is_dir || !e.name.to_ascii_lowercase().ends_with(".vol") || e.size < 0x14 {
                continue;
            }
            let base = e.lba as u64 * crate::iso::SECTOR;
            // (a dual-layer disc's volume reaches to the end of its layer whatever size its entry gives)
            let length = (e.size as u64).min(iso.len().saturating_sub(base));
            if let Some(v) = Volume::open(&iso, &e.name, base, length)? {
                volumes.push(v);
            }
        }
        if volumes.is_empty() {
            return fmt_err("this is not a Gran Turismo 4 disc image: no volume with the game's files");
        }
        let mut by_path = HashMap::new();
        for (vi, v) in volumes.iter().enumerate() {
            for (fi, f) in v.files.iter().enumerate() {
                by_path.entry(f.path.clone()).or_insert((vi, fi)); // a path an earlier volume has stays that volume's
            }
        }
        Ok(Disc { iso, info, volumes, by_path })
    }

    pub fn file_count(&self) -> usize {
        self.by_path.len()
    }

    /// Every file's path, sorted.
    pub fn paths(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.by_path.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    pub fn file(&self, path: &str) -> Option<&VolFile> {
        self.by_path.get(path).map(|&(v, f)| &self.volumes[v].files[f])
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let &(v, f) =
            self.by_path.get(path).ok_or_else(|| crate::Error::Format(format!("no file {path} on the disc")))?;
        self.volumes[v].read(&self.iso, &self.volumes[v].files[f])
    }

    /// The game program. Discs built on the Online Public Beta have no CORE.GT4: the boot ELF is the program.
    pub fn program(&self) -> Result<Image> {
        if self.iso.find("CORE.GT4")?.is_some() {
            return fmt_err(
                "this disc keeps its program packed in CORE.GT4, which this does not read yet (Spec II does not)",
            );
        }
        match self.iso.find(&self.info.serial)? {
            Some(e) => Image::from_elf(&self.iso.read_file(&e)?),
            None => fmt_err("the boot program is not on the disc"),
        }
    }
}
