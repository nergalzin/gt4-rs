// Translated from GT4 Revisited src/gt4r/menu/project.cpp (the parts the runtime reads: the layout, the text, `translate`)
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// A project is a folder of the disc: `projects/<name>/<name>.mproject` (the layout of its pages), the common text
// (`rtext/<LANG>.rt2`) and its own (`projects/<name>/<LANG>/rtext.rt2`), and its pictures (`<LANG>/<page>.gpb`).
// The text tables (RT03) and the picture packs are stage 4 of the port: until then a project has its layout and the text that
// has been put in it, and no pictures.

//! A project of the disc: its layout and its text.

use crate::layout::{Widget, parse_layout};
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Reads a file of the disc by its path ("projects/boot/boot.mproject"); none when there is not one.
pub type FileReader = Rc<dyn Fn(&str) -> Option<Vec<u8>>>;
/// The entries of a folder of the disc ("projects/"): a folder's name ends with a slash.
pub type FolderLister = Rc<dyn Fn(&str) -> Vec<String>>;

/// The texts of a project by page and key.
#[derive(Default, Clone)]
pub struct TextTable {
    pages: BTreeMap<String, BTreeMap<String, String>>,
}

impl TextTable {
    pub fn find(&self, page: &str, key: &str) -> Option<&String> {
        self.pages.get(page)?.get(key)
    }

    pub fn insert(&mut self, page: &str, key: &str, text: &str) {
        self.pages.entry(page.to_string()).or_default().insert(key.to_string(), text.to_string());
    }

    /// `other`'s texts over these.
    pub fn merge(&mut self, other: TextTable) {
        for (page, keys) in other.pages {
            self.pages.entry(page).or_default().extend(keys);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

/// The projects of the disc: the folders of `projects/` that hold their own `<name>.mproject`.
pub fn list_projects(list: &FolderLister) -> Vec<String> {
    let mut out = Vec::new();
    for e in list("projects/") {
        if e.is_empty() || !e.ends_with('/') {
            continue;
        }
        let name = &e[..e.len() - 1];
        if list(&format!("projects/{e}")).iter().any(|f| *f == format!("{name}.mproject")) {
            out.push(name.to_string());
        }
    }
    out
}

/// The languages a project has a folder for.
pub fn project_languages(list: &FolderLister, project: &str) -> Vec<String> {
    list(&format!("projects/{project}/"))
        .into_iter()
        .filter(|e| e.ends_with('/'))
        .map(|e| e[..e.len() - 1].to_string())
        .collect()
}

pub struct Project {
    pub name: String,
    pub language: String,
    pub layout: Widget,
    pub text: TextTable,
}

impl Project {
    /// Reads the project's layout (`Error::Format` when it has none or it does not read).
    pub fn open(read: &FileReader, name: &str, language: &str) -> Result<Project> {
        let path = format!("projects/{name}/{name}.mproject");
        let Some(bytes) = read(&path) else {
            return Err(Error::Format(format!("no layout for project {name}")));
        };
        let layout = parse_layout(&String::from_utf8_lossy(&bytes))?;
        Ok(Project { name: name.to_string(), language: language.to_string(), layout, text: TextTable::default() })
    }

    /// The layout's own name: the project widget's, the first part of the text's page names ("BootProject::MovieRoot").
    pub fn module_name(&self) -> String {
        self.layout.name()
    }

    /// The text of `key` on `page`, or the key.
    pub fn translate(&self, page: &str, key: &str) -> String {
        match self.text.find(&format!("{}::{page}", self.module_name()), key) {
            Some(t) => t.clone(),
            None => key.to_string(),
        }
    }

    /// Whether the pictures of `page` (and the packs loaded after) have `path`. Stage 4: no pictures yet.
    pub fn has_entry(&self, _page: &str, _path: &str) -> bool {
        false
    }

    /// `loadGpb(folder, name)`: more pictures for the pages shown. Stage 4: none found.
    pub fn load_pack(&self, _folder: &str, _name: &str) -> bool {
        false
    }

    pub fn unload_pack(&self, _name: &str) {}
}
