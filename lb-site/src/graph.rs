use std::fmt::Write as _;

use comrak::html::{escape, escape_href};
use lb_rs::Uuid;
use workspace_rs::file_cache::FilesExt;

use crate::Site;

const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 300.0;
const MARGIN: (f32, f32) = (60.0, 24.0);
const STEPS: usize = 400;
const LINK_PULL: f32 = 0.12;
const SIBLING_PULL: f32 = 0.03;
const GRAVITY: f32 = 0.6;

pub struct Graph {
    nodes: Vec<Uuid>,
    edges: Vec<(usize, usize)>,
    at: Vec<(f32, f32)>,
}

impl Graph {
    pub fn new(site: &Site) -> Self {
        let nodes = site.notes();
        let mut edges = vec![];
        for (a, &from) in nodes.iter().enumerate() {
            for to in site.links_to(from) {
                let b = nodes.iter().position(|&id| id == to).unwrap();
                if !edges.contains(&(a.min(b), a.max(b))) {
                    edges.push((a.min(b), a.max(b)));
                }
            }
        }
        let folders: Vec<Uuid> = nodes
            .iter()
            .map(|&id| site.files.get_by_id(id).unwrap().parent)
            .collect();

        let mut at: Vec<(f32, f32)> = (0..nodes.len())
            .map(|i| {
                let (radius, angle) = ((i as f32 + 0.5).sqrt(), i as f32 * 2.4);
                (radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        for step in 0..STEPS {
            let heat = 1.0 - step as f32 / STEPS as f32;
            let mut push: Vec<(f32, f32)> = at
                .iter()
                .map(|&(x, y)| (-GRAVITY * x, -GRAVITY * y * WIDTH / HEIGHT))
                .collect();
            for a in 0..at.len() {
                for b in 0..a {
                    let (dx, dy) = (at[a].0 - at[b].0, at[a].1 - at[b].1);
                    let distance = (dx * dx + dy * dy).sqrt().max(0.05);
                    let pull = match (edges.contains(&(b, a)), folders[a] == folders[b]) {
                        (true, _) => LINK_PULL,
                        (false, true) => SIBLING_PULL,
                        (false, false) => 0.0,
                    };
                    let force = 1.0 / (distance * distance) - pull * distance;
                    push[a].0 += force * dx;
                    push[a].1 += force * dy;
                    push[b].0 -= force * dx;
                    push[b].1 -= force * dy;
                }
            }
            for (at, (dx, dy)) in at.iter_mut().zip(push) {
                let length = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
                let moved = length.min(heat);
                at.0 += dx / length * moved;
                at.1 += dy / length * moved;
            }
        }

        let span = |axis: fn(&(f32, f32)) -> f32| {
            let (low, high) = at
                .iter()
                .map(axis)
                .fold((f32::MAX, f32::MIN), |(low, high), v| {
                    (low.min(v), high.max(v))
                });
            (low, (high - low).max(f32::EPSILON))
        };
        let ((left, wide), (top, tall)) = (span(|p| p.0), span(|p| p.1));
        for p in &mut at {
            p.0 = MARGIN.0 + (p.0 - left) / wide * (WIDTH - 2.0 * MARGIN.0);
            p.1 = MARGIN.1 + (p.1 - top) / tall * (HEIGHT - 2.0 * MARGIN.1);
        }

        Graph { nodes, edges, at }
    }

    pub fn svg(&self, site: &Site, here: Uuid) -> String {
        let here = self.nodes.iter().position(|&id| id == here).unwrap();
        let touches = |i: usize| self.edges.iter().filter(move |&&(a, b)| a == i || b == i);
        let near = |i: usize| touches(here).any(|&(a, b)| a == i || b == i);
        let below = (0..self.nodes.len())
            .filter(|&i| near(i) && self.at[i].1 > self.at[here].1)
            .count();
        let above = touches(here).count() - below;

        let mut svg = format!(
            "<svg class=\"graph\" viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\" aria-label=\"Links between pages\">"
        );
        for on in [false, true] {
            for &(a, b) in self
                .edges
                .iter()
                .filter(|&&(a, b)| (a == here || b == here) == on)
            {
                let ((x1, y1), (x2, y2)) = (self.at[a], self.at[b]);
                let class = if on { " class=\"on\"" } else { "" };
                write!(
                    svg,
                    "<line{class} x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\"/>"
                )
                .unwrap();
            }
        }
        for class in ["", "near", "here"] {
            for (i, &id) in self.nodes.iter().enumerate() {
                let is = match i {
                    _ if i == here => "here",
                    _ if near(i) => "near",
                    _ => "",
                };
                if is != class {
                    continue;
                }
                let (x, y) = self.at[i];
                let radius = 3.5 + 1.3 * (touches(i).count() as f32).sqrt();
                let (anchor, label_x, label_y) = match class {
                    "near" if x < self.at[here].0 => ("end", x - radius - 5.0, y + 3.5),
                    "near" => ("start", x + radius + 5.0, y + 3.5),
                    "here" if below > above => ("middle", x, y - radius - 6.0),
                    _ => ("middle", x, y + radius + 12.0),
                };
                write!(svg, "<a class=\"{class}\" href=\"").unwrap();
                escape_href(&mut svg, &site.href(self.nodes[here], id), false).unwrap();
                write!(
                    svg,
                    "\"><circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{radius:.1}\"/><text text-anchor=\"{anchor}\" x=\"{label_x:.1}\" y=\"{label_y:.1}\">"
                )
                .unwrap();
                escape(&mut svg, site.name(id)).unwrap();
                svg.push_str("</text></a>");
            }
        }
        svg.push_str("</svg>");
        svg
    }
}
