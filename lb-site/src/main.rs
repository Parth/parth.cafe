mod graph;
mod page;
mod render;

use std::fs;
use std::path::Path;

use lb_rs::blocking::Lb;
use lb_rs::model::core_config::Config;
use lb_rs::model::file::File;
use lb_rs::Uuid;
use workspace_rs::file_cache::{split_fragment, wiki_fragment, wiki_title, FilesExt};
use workspace_rs::links::{read_note, LinkKind};
use workspace_rs::note_index::{is_note, locate, Backlink, NoteIndex};
use workspace_rs::tab::markdown_editor::fragment::find_heading;

const RECENT: usize = 6;

pub struct Site {
    pub title: String,
    pub lb: Lb,
    pub files: Vec<File>,
    pub index: NoteIndex,
}

impl Site {
    fn read(folder: &str) -> Self {
        let lb = Lb::init(Config::cli_config("cli")).unwrap();
        if lb.get_account().is_err() {
            let key = std::env::var("LB_ACCOUNT_SECRET").unwrap();
            lb.import_account(key.trim(), std::env::var("API_URL").ok().as_deref())
                .unwrap();
        }
        lb.sync().unwrap();

        let root = lb.get_by_path(folder).unwrap().id;
        let mut files = lb.get_and_get_children_recursively(&root).unwrap();
        for file in &mut files {
            if file.id == root {
                file.parent = root;
            }
        }
        let mut site = Site {
            title: folder.to_string(),
            lb,
            files,
            index: NoteIndex::default(),
        };
        for note in site.notes() {
            let text = read_note(&site.text(note));
            let draft = ("draft".into(), vec!["true".into()]);
            if text.properties.contains(&draft) {
                site.files.retain(|file| file.id != note);
            } else {
                site.index.insert(note, text);
            }
        }
        site
    }

    pub fn text(&self, id: Uuid) -> String {
        String::from_utf8_lossy(&self.lb.read_document(id, false).unwrap()).into_owned()
    }

    pub fn recent(&self) -> Vec<(Uuid, String)> {
        let mut notes: Vec<&File> = self.files.iter().filter(|f| is_note(f)).collect();
        notes.sort_by_key(|f| std::cmp::Reverse(f.last_modified));
        notes
            .into_iter()
            .take(RECENT)
            .map(|f| {
                let changed = chrono::DateTime::from_timestamp_millis(f.last_modified as i64);
                (f.id, changed.unwrap().format("%Y-%m-%d").to_string())
            })
            .collect()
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
        let url = self.url(to);
        format!(
            "{}{}",
            self.up(from),
            url.strip_suffix(".html").unwrap_or(&url)
        )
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

fn write(to: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, bytes).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, mirror, out, home] = &args[..] else {
        eprintln!("usage: lb-site <folder> <mirror> <out> <home>");
        std::process::exit(1);
    };
    let (mirror, out) = (Path::new(mirror), Path::new(out));
    let site = Site::read(folder);
    let graph = graph::Graph::new(&site);
    let mut code = render::Code::default();

    for file in site.files.iter().filter(|f| f.is_document()) {
        let bytes = site.lb.read_document(file.id, false).unwrap();
        write(
            &mirror.join(site.files.path(file.id).trim_start_matches('/')),
            &bytes,
        );
        if is_note(file) {
            let body = render::body(&site, file.id, &String::from_utf8_lossy(&bytes), &mut code);
            write(
                &out.join(site.url(file.id)),
                page::page(&site, &graph, file.id, &body),
            );
        } else {
            write(&out.join(site.url(file.id)), &bytes);
        }
    }
    write(&out.join("style.css"), page::style());
    write(&out.join("favicon.svg"), include_str!("favicon.svg"));
    fs::copy(
        out.join(home).with_extension("html"),
        out.join("index.html"),
    )
    .unwrap();
}
