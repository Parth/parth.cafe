mod graph;
mod page;
mod render;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use lb_rs::model::file::File;
use lb_rs::model::file_metadata::FileType;
use lb_rs::Uuid;
use workspace_rs::file_cache::{split_fragment, wiki_fragment, wiki_title, FilesExt};
use workspace_rs::links::{read_note, LinkKind};
use workspace_rs::note_index::{is_note, locate, Backlink, NoteIndex};
use workspace_rs::tab::markdown_editor::fragment::find_heading;

const RECENT: usize = 6;

pub struct Site {
    pub title: String,
    pub files: Vec<File>,
    pub disk: HashMap<Uuid, PathBuf>,
    pub index: NoteIndex,
    pub recent: Vec<(Uuid, String)>,
}

impl Site {
    fn read(title: String, src: &Path) -> Self {
        let root = Uuid::new_v4();
        let mut site = Site {
            title,
            files: vec![file(root, root, "", FileType::Folder)],
            disk: HashMap::new(),
            index: NoteIndex::default(),
            recent: vec![],
        };
        site.walk(src, root);
        for note in site.notes() {
            let md = fs::read_to_string(&site.disk[&note]).unwrap();
            site.index.insert(note, read_note(&md));
        }
        site.recent = site.changes(src);
        site
    }

    fn changes(&self, src: &Path) -> Vec<(Uuid, String)> {
        let log = Command::new("git")
            .args([
                "-c",
                "core.quotepath=false",
                "log",
                "--format=%x00%cs",
                "--name-only",
                "--relative",
            ])
            .current_dir(src)
            .output()
            .map(|log| String::from_utf8_lossy(&log.stdout).into_owned())
            .unwrap_or_default();
        let mut recent: Vec<(Uuid, String)> = vec![];
        let mut date = "";
        for line in log.lines() {
            if let Some(committed) = line.strip_prefix('\0') {
                date = committed;
            } else if let Some(file) = self.files.by_path(&format!("/{line}")) {
                if is_note(file) && recent.iter().all(|(id, _)| *id != file.id) {
                    recent.push((file.id, date.to_string()));
                }
            }
        }
        recent.truncate(RECENT);
        recent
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
            LinkKind::Wiki => (
                self.files.locate_wikilink(dest, from),
                wiki_fragment(dest).1,
            ),
            _ => (self.files.locate_link(dest, from), split_fragment(dest).1),
        };
        let Some((to, _)) = located else {
            return dest.to_string();
        };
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
    fs::copy(
        out.join(home).with_extension("html"),
        out.join("index.html"),
    )
    .unwrap();
}
