mod graph;
mod page;
mod render;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use lb_rs::Uuid;
use lb_rs::model::file::File;
use lb_rs::model::file_metadata::FileType;
use workspace_rs::file_cache::{FilesExt, split_fragment, wiki_fragment, wiki_title};
use workspace_rs::links::{LinkKind, read_note};
use workspace_rs::note_index::{Backlink, NoteIndex, is_note, locate};
use workspace_rs::tab::markdown_editor::fragment::find_heading;

pub struct Site {
    pub title: String,
    pub files: Vec<File>,
    pub disk: HashMap<Uuid, PathBuf>,
    pub index: NoteIndex,
}

impl Site {
    fn read(title: String, src: &Path) -> Self {
        let root = Uuid::new_v4();
        let mut site = Site {
            title,
            files: vec![file(root, root, "", FileType::Folder)],
            disk: HashMap::new(),
            index: NoteIndex::default(),
        };
        site.walk(src, root);
        for note in site.notes() {
            let md = fs::read_to_string(&site.disk[&note]).unwrap();
            site.index.insert(note, read_note(&md));
        }
        site
    }

    fn walk(&mut self, dir: &Path, parent: Uuid) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let id = Uuid::new_v4();
            if entry.path().is_dir() {
                self.files.push(file(id, parent, &name, FileType::Folder));
                self.walk(&entry.path(), id);
            } else {
                self.files.push(file(id, parent, &name, FileType::Document));
                self.disk.insert(id, entry.path());
            }
        }
    }

    pub fn notes(&self) -> Vec<Uuid> {
        self.files
            .iter()
            .filter(|f| is_note(f))
            .map(|f| f.id)
            .collect()
    }

    pub fn is_note(&self, id: Uuid) -> bool {
        self.files.get_by_id(id).is_some_and(is_note)
    }

    pub fn name(&self, id: Uuid) -> &str {
        wiki_title(&self.files.get_by_id(id).unwrap().name)
    }

    pub fn url(&self, id: Uuid) -> String {
        let path = self.files.path(id);
        let path = path.trim_start_matches('/');
        match path.strip_suffix(".md") {
            Some(stem) => format!("{stem}.html"),
            None => path.to_string(),
        }
    }

    pub fn up(&self, from: Uuid) -> String {
        "../".repeat(self.url(from).matches('/').count())
    }

    pub fn href(&self, from: Uuid, to: Uuid) -> String {
        format!("{}{}", self.up(from), self.url(to))
    }

    pub fn dest(&self, from: Uuid, dest: &str, kind: LinkKind) -> String {
        let (located, fragment) = match kind {
            LinkKind::Wiki => (self.files.locate_wikilink(dest, from), wiki_fragment(dest).1),
            _ => (self.files.locate_link(dest, from), split_fragment(dest).1),
        };
        let Some((to, _)) = located else { return dest.to_string() };
        let anchor = fragment
            .and_then(|fragment| {
                let headings = self.index.headings(to)?;
                let heading = find_heading(&headings, fragment)?;
                Some(format!("#{}", headings[heading].slug))
            })
            .unwrap_or_default();
        format!("{}{anchor}", self.href(from, to))
    }

    pub fn links_to(&self, from: Uuid) -> Vec<Uuid> {
        let mut out = vec![];
        for link in &self.index.note(from).unwrap().links {
            match locate(&self.files, from, link) {
                Some((to, _)) if to != from && self.is_note(to) && !out.contains(&to) => {
                    out.push(to)
                }
                _ => {}
            }
        }
        out
    }

    pub fn linked_from(&self, to: Uuid) -> Vec<Backlink> {
        self.index.backlinks(&self.files, to)
    }
}

fn file(id: Uuid, parent: Uuid, name: &str, file_type: FileType) -> File {
    File {
        id,
        parent,
        name: name.to_string(),
        file_type,
        last_modified: 0,
        last_modified_by: String::new(),
        owner: String::new(),
        shares: vec![],
        size_bytes: 0,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [src, out, title, home] = &args[..] else {
        eprintln!("usage: lb-site <src> <out> <title> <home>");
        std::process::exit(1);
    };
    let out = Path::new(out);
    let site = Site::read(title.clone(), Path::new(src));
    let graph = graph::Graph::new(&site);
    let mut code = render::Code::default();

    for (&id, path) in &site.disk {
        let to = out.join(site.url(id));
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        if site.is_note(id) {
            let body = render::body(&site, id, &fs::read_to_string(path).unwrap(), &mut code);
            fs::write(to, page::page(&site, &graph, id, &body)).unwrap();
        } else {
            fs::copy(path, to).unwrap();
        }
    }
    fs::write(out.join("style.css"), page::style()).unwrap();
    fs::write(out.join("favicon.svg"), include_str!("favicon.svg")).unwrap();
    fs::copy(out.join(home).with_extension("html"), out.join("index.html")).unwrap();
}
