use std::fmt::Write as _;

use comrak::html::{escape, escape_href};
use lb_rs::Uuid;
use workspace_rs::file_cache::{path_segments, wiki_title, FilesExt};
use workspace_rs::note_index::{is_note, Backlink};
use workspace_rs::theme::palette_v2::{Mode, Palette, Theme};

use crate::graph::Graph;
use crate::Site;

pub fn page(site: &Site, graph: &Graph, id: Uuid, body: &str) -> String {
    let mut tree = String::new();
    self::tree(site, site.files.root().id, id, &mut tree);
    format!(
        include_str!("page.html"),
        name = text(site.name(id)),
        site = text(&site.title),
        up = site.up(id),
        tree = tree,
        recent = recent(site, id),
        path = text(&path(site, id)),
        body = body,
        graph = graph.svg(site, id),
        linked_from = linked_from(site, id),
        links_to = links_to(site, id),
    )
}

pub fn style() -> String {
    let colors = |mode| {
        let theme = Theme::intellij(mode);
        [
            ("bg", theme.neutral_bg()),
            ("bg2", theme.neutral_bg_secondary()),
            ("bg3", theme.neutral_bg_tertiary()),
            ("line", theme.neutral()),
            ("fg", theme.neutral_fg()),
            ("fg2", theme.neutral_fg_secondary()),
            ("accent", theme.accent()),
            ("keyword", theme.fg().get_color(Palette::Magenta)),
            ("name", theme.fg().get_color(Palette::Blue)),
            ("value", theme.fg().get_color(Palette::Green)),
        ]
        .map(|(name, c)| format!("--{name}:#{:02x}{:02x}{:02x};", c.r(), c.g(), c.b()))
        .concat()
    };
    format!(
        ":root{{color-scheme:light dark;{}}}\n@media (prefers-color-scheme:dark){{:root{{{}}}}}\n{}",
        colors(Mode::Light),
        colors(Mode::Dark),
        include_str!("style.css")
    )
}

fn tree(site: &Site, folder: Uuid, here: Uuid, html: &mut String) {
    html.push_str("<ul>");
    for child in site.files.children(folder) {
        let within = site.files.descendents(child.id);
        if child.is_folder() && within.iter().any(|f| is_note(f)) {
            let open = if within.iter().any(|f| f.id == here) {
                " open"
            } else {
                ""
            };
            write!(
                html,
                "<li><details{open}><summary>{}</summary>",
                text(&child.name)
            )
            .unwrap();
            tree(site, child.id, here, html);
            html.push_str("</details></li>");
        } else if is_note(child) {
            let current = if child.id == here {
                " aria-current=\"page\""
            } else {
                ""
            };
            let name = text(wiki_title(&child.name));
            write!(
                html,
                "<li>{}{current}>{name}</a></li>",
                link(site, here, child.id)
            )
            .unwrap();
        }
    }
    html.push_str("</ul>");
}

fn recent(site: &Site, here: Uuid) -> String {
    let mut html = String::new();
    for (id, date) in site.recent() {
        write!(
            html,
            "<li>{}>{}<time>{date}</time></a></li>",
            link(site, here, id),
            text(site.name(id))
        )
        .unwrap();
    }
    html
}

fn linked_from(site: &Site, id: Uuid) -> String {
    let mut html = String::new();
    for Backlink { note, link } in site.linked_from(id) {
        let (before, label, after) = (
            text(&link.context[..link.label.start]),
            text(&link.context[link.label.clone()]),
            text(&link.context[link.label.end..]),
        );
        write!(
            html,
            "<li>{}>{}</a><p>{before}<mark>{label}</mark>{after}</p></li>",
            self::link(site, id, note),
            text(&path(site, note))
        )
        .unwrap();
    }
    match html.is_empty() {
        true => "<p>No pages link here.</p>".to_string(),
        false => format!("<ul>{html}</ul>"),
    }
}

fn links_to(site: &Site, id: Uuid) -> String {
    let mut html = String::new();
    for to in site.links_to(id) {
        write!(
            html,
            "<li>{}>{}</a></li>",
            link(site, id, to),
            text(&path(site, to))
        )
        .unwrap();
    }
    match html.is_empty() {
        true => "<p>This page links to no other pages.</p>".to_string(),
        false => format!("<ul>{html}</ul>"),
    }
}

fn link(site: &Site, from: Uuid, to: Uuid) -> String {
    let mut html = String::from("<a href=\"");
    escape_href(&mut html, &site.href(from, to), false).unwrap();
    html.push('"');
    html
}

fn path(site: &Site, id: Uuid) -> String {
    let path = site.files.path(id);
    path_segments(wiki_title(&path)).join(" / ")
}

fn text(text: &str) -> String {
    let mut html = String::new();
    escape(&mut html, text).unwrap();
    html
}
