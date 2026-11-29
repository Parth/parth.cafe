use std::collections::HashSet;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use comrak::html::{escape, escape_href};
use comrak::nodes::{AstNode, NodeValue};
use comrak::Arena;
use lb_rs::Uuid;
use workspace_rs::links::LinkKind;
use workspace_rs::syntax::{Lang, Role};
use workspace_rs::tab::markdown_editor::fragment::headings_in;
use workspace_rs::tab::markdown_editor::MdRender;

use crate::Site;

pub fn body(site: &Site, id: Uuid, md: &str, code: &mut Code) -> String {
    let arena = Arena::new();
    let mut options = MdRender::comrak_options();
    options.render.hardbreaks = true;
    options.render.r#unsafe = true;
    let root = comrak::parse_document(&arena, md, &options);

    for (node, heading) in headings_in(root) {
        let anchor = format!(
            "<a class=\"anchor\" id=\"{0}\" href=\"#{0}\"></a>",
            heading.slug
        );
        node.prepend(arena.alloc(NodeValue::Raw(anchor).into()));
    }

    for node in root.descendants().collect::<Vec<_>>() {
        let value = node.data.borrow().value.clone();
        let raw = match value {
            NodeValue::Link(mut link) => {
                link.url = site.dest(id, &link.url, LinkKind::Link);
                node.data.borrow_mut().value = NodeValue::Link(link);
                None
            }
            NodeValue::WikiLink(link) if link.embed => {
                Some(image(&site.dest(id, &link.url, LinkKind::Wiki), ""))
            }
            NodeValue::WikiLink(mut link) => {
                link.url = site.dest(id, &link.url, LinkKind::Wiki);
                node.data.borrow_mut().value = NodeValue::WikiLink(link);
                None
            }
            NodeValue::Image(link) => Some(image(
                &site.dest(id, &link.url, LinkKind::Image),
                &text(node),
            )),
            NodeValue::CodeBlock(block) => code.block(&block.info, &block.literal),
            _ => None,
        };
        if let Some(raw) = raw {
            for child in node.children().collect::<Vec<_>>() {
                child.detach();
            }
            node.data.borrow_mut().value = NodeValue::Raw(raw);
        }
    }

    let mut html = String::new();
    comrak::format_html(root, &options, &mut html).unwrap();
    html
}

fn text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for child in node.descendants().skip(1) {
        if let NodeValue::Text(text) = &child.data.borrow().value {
            out.push_str(text);
        }
    }
    out
}

fn image(src: &str, alt: &str) -> String {
    let (alt, width) = match alt.rsplit_once('|') {
        Some((alt, width)) if width.parse::<u32>().is_ok() => (alt, Some(width)),
        _ => (alt, None),
    };
    let mut html = String::from("<img loading=\"lazy\" src=\"");
    escape_href(&mut html, src, false).unwrap();
    html.push_str("\" alt=\"");
    escape(&mut html, alt).unwrap();
    if let Some(width) = width {
        write!(html, "\" width=\"{width}").unwrap();
    }
    html.push_str("\">");
    html
}

#[derive(Default)]
pub struct Code {
    ctx: egui::Context,
    compiled: HashSet<Lang>,
}

impl Code {
    fn block(&mut self, info: &str, code: &str) -> Option<String> {
        let lang = Lang::from_info(info)?;
        let highlights = lang.highlights(code.to_string(), &self.ctx)?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let spans = loop {
            let spans = highlights.spans(0..code.len());
            if !spans.is_empty() || self.compiled.contains(&lang) || Instant::now() > deadline {
                break spans;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        self.compiled.insert(lang);

        let mut html = String::from("<pre><code>");
        let mut at = 0;
        for (role, range) in spans.iter() {
            escape(&mut html, &code[at..range.start]).unwrap();
            let class = match role {
                Role::Text => "",
                Role::Comment => "c",
                Role::Keyword | Role::Heading => "k",
                Role::Class | Role::Function | Role::Emphasis | Role::Strong => "f",
                Role::String | Role::Number => "s",
            };
            write!(html, "<span class=\"{class}\">").unwrap();
            escape(&mut html, &code[range.clone()]).unwrap();
            html.push_str("</span>");
            at = range.end;
        }
        escape(&mut html, &code[at..]).unwrap();
        html.push_str("</code></pre>\n");
        Some(html)
    }
}
