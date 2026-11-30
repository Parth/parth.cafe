use std::fmt::Write as _;

use comrak::html::{escape, escape_href};
use lb_rs::Uuid;
use workspace_rs::file_cache::FilesExt;

use crate::Site;

const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 380.0;
const MARGIN: (f32, f32) = (80.0, 30.0);
const APART: f32 = 30.0;
const CLEAR: f32 = 15.0;
const TEXT: [(f32, f32, f32); 2] = [(6.2, 10.0, 3.0), (10.0, 15.0, 5.0)];
const STEPS: usize = 400;
const LINK_PULL: f32 = 0.12;
const SIBLING_PULL: f32 = 0.03;
const GRAVITY: f32 = 0.6;

pub struct Graph {
    nodes: Vec<Uuid>,
    edges: Vec<(usize, usize)>,
    at: Vec<(f32, f32)>,
    groups: Vec<usize>,
    keys: Vec<String>,
    words: Vec<usize>,
}

impl Graph {
    pub fn new(site: &Site) -> Self {
        let mut nodes = site.notes();
        nodes.sort();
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

        let root = site.files.root().id;
        let tops: Vec<_> = nodes
            .iter()
            .map(|&id| {
                let mut file = site.files.get_by_id(id).unwrap();
                while file.parent != root {
                    file = site.files.get_by_id(file.parent).unwrap();
                }
                file
            })
            .collect();
        let mut keys: Vec<String> = tops
            .iter()
            .filter(|file| file.is_folder())
            .map(|file| file.name.clone())
            .collect();
        keys.sort();
        keys.dedup();
        let groups = tops
            .iter()
            .map(|file| {
                keys.iter()
                    .position(|key| file.is_folder() && *key == file.name)
                    .map_or(0, |key| key + 1)
            })
            .collect();

        let mut at: Vec<(f32, f32)> = nodes
            .iter()
            .map(|id| {
                let seed = id.as_u128();
                let [a, b] = [seed as u16, (seed >> 16) as u16].map(|n| n as f32 / u16::MAX as f32);
                let (radius, angle) = ((a * nodes.len() as f32).sqrt(), b * std::f32::consts::TAU);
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

        for _ in 0..50 {
            for a in 0..at.len() {
                for b in 0..a {
                    let (dx, dy) = (at[a].0 - at[b].0, at[a].1 - at[b].1);
                    let distance = dx.hypot(dy).max(0.01);
                    let shift = (APART - distance).max(0.0) / 2.0 / distance;
                    at[a] = (at[a].0 + dx * shift, at[a].1 + dy * shift);
                    at[b] = (at[b].0 - dx * shift, at[b].1 - dy * shift);
                }
            }
            for p in &mut at {
                p.0 = p.0.clamp(MARGIN.0, WIDTH - MARGIN.0);
                p.1 = p.1.clamp(MARGIN.1, HEIGHT - MARGIN.1);
            }
        }

        let seed = nodes.iter().fold(1, |seed, id| seed ^ id.as_u128() as u64);
        let at = untangle(&at, &edges, seed | 1);

        let words = nodes
            .iter()
            .map(|&id| {
                let mut code = false;
                site.text(id)
                    .lines()
                    .filter(|line| {
                        let fence = line.trim_start().starts_with("```");
                        code ^= fence;
                        !code && !fence
                    })
                    .map(|line| line.split_whitespace().count())
                    .sum()
            })
            .collect();

        Graph {
            nodes,
            edges,
            at,
            groups,
            keys,
            words,
        }
    }

    pub fn svg(&self, site: &Site, here: Uuid) -> String {
        let here = self.nodes.iter().position(|&id| id == here).unwrap();
        let touches = |i: usize| self.edges.iter().filter(move |&&(a, b)| a == i || b == i);
        let most = self.words.iter().copied().max().unwrap_or(0).max(1) as f32;
        let radius = |i: usize| (16.0 + 105.0 * self.words[i] as f32 / most).sqrt();
        let near: Vec<usize> = touches(here)
            .map(|&(a, b)| if a == here { b } else { a })
            .collect();
        let ring = |i: usize| match i {
            _ if i == here => radius(i) + 3.0,
            _ if near.contains(&i) => radius(i) + 2.5,
            _ => 0.0,
        };

        let text = |i: usize| {
            let (name, words) = (site.name(self.nodes[i]), self.words[i]);
            match (i == here, words) {
                (true, _) => name.to_string(),
                (false, 1) => format!("{name} · 1 word"),
                (false, _) => format!("{name} · {words} words"),
            }
        };
        let frame =
            |i: usize, (anchor, x, y): (&str, f32, f32), (letter, rise, drop): (f32, f32, f32)| {
                let width = text(i).chars().count() as f32 * letter;
                let left = match anchor {
                    "start" => x,
                    "end" => x - width,
                    _ => x - width / 2.0,
                };
                (left, left + width, y - rise, y + drop)
            };
        let place = |i: usize, taken: Option<(&'static str, f32, f32)>| {
            let (x, y) = self.at[i];
            let half = text(i).chars().count() as f32 * TEXT[0].0 / 2.0;
            let middle = x.clamp(half.min(WIDTH / 2.0), (WIDTH - half).max(WIDTH / 2.0));
            let spots: Vec<(&str, f32, f32)> = [6.0, 18.0, 30.0]
                .iter()
                .take(if taken.is_some() { 3 } else { 2 })
                .map(|out| radius(i).max(ring(i)) + out)
                .flat_map(|gap| {
                    [
                        ("middle", middle, y - gap),
                        ("middle", middle, y + gap + 8.0),
                        ("start", x + gap, y + 4.0),
                        ("end", x - gap, y + 4.0),
                        ("start", x + gap - 4.0, y - gap + 2.0),
                        ("end", x - gap + 4.0, y - gap + 2.0),
                        ("start", x + gap - 4.0, y + gap + 6.0),
                        ("end", x - gap + 4.0, y + gap + 6.0),
                        ("start", x - 4.0, y - gap),
                        ("end", x + 4.0, y - gap),
                        ("start", x - 4.0, y + gap + 8.0),
                        ("end", x + 4.0, y + gap + 8.0),
                    ]
                })
                .collect();
            let cost = |&spot: &(&str, f32, f32)| {
                TEXT.iter()
                    .zip([1.0, if taken.is_some() { 0.25 } else { 1.0 }])
                    .map(|(&size, weight)| {
                        let (left, right, top, bottom) = frame(i, spot, size);
                        let covers = |(x, y): (f32, f32), pad: f32| {
                            left - pad < x && x < right + pad && top - pad < y && y < bottom + pad
                        };
                        let dots = (0..self.nodes.len())
                            .filter(|&n| n != i)
                            .flat_map(|n| [(n, radius(n)), (n, radius(n) + 3.0)])
                            .filter(|&(n, pad)| covers(self.at[n], pad))
                            .count();
                        let lines = touches(i)
                            .map(|&(a, b)| self.at[if a == i { b } else { a }])
                            .flat_map(|to| (1..20).map(move |step| (to, step as f32 / 20.0)))
                            .filter(|&((tx, ty), along)| {
                                covers((x + (tx - x) * along, y + (ty - y) * along), 1.0)
                            })
                            .count();
                        let outside = (-left).max(right - WIDTH).max(-top).max(bottom - HEIGHT);
                        let names = taken.is_some_and(|taken| {
                            let (l, r, t, b) = frame(here, taken, size);
                            left < r && l < right && top < b && t < bottom
                        });
                        weight
                            * (dots as f32 * 40.0
                                + lines as f32
                                + outside.max(0.0) * 2.0
                                + if names { 40.0 } else { 0.0 })
                    })
                    .sum::<f32>()
            };
            *spots
                .iter()
                .min_by(|a, b| cost(a).total_cmp(&cost(b)))
                .unwrap()
        };
        let name = place(here, None);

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
                let (dx, dy) = (x2 - x1, y2 - y1);
                let length = dx.hypot(dy).max(0.01);
                let (from, to) = (ring(a) / length, 1.0 - ring(b) / length);
                let class = if on { " class=\"on\"" } else { "" };
                write!(
                    svg,
                    "<line{class} x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\"/>",
                    x1 + dx * from,
                    y1 + dy * from,
                    x1 + dx * to,
                    y1 + dy * to
                )
                .unwrap();
            }
        }
        for class in ["", "near", "here"] {
            for (i, &id) in self.nodes.iter().enumerate() {
                let is = match i {
                    _ if i == here => "here",
                    _ if near.contains(&i) => "near",
                    _ => "",
                };
                if is != class {
                    continue;
                }
                let ((x, y), radius, ring) = (self.at[i], radius(i), ring(i));
                let (anchor, label_x, label_y) = match i {
                    _ if i == here => name,
                    _ => place(i, Some(name)),
                };
                write!(svg, "<a class=\"f{} {class}\" href=\"", self.groups[i]).unwrap();
                escape_href(&mut svg, &site.href(self.nodes[here], id), false).unwrap();
                write!(
                    svg,
                    "\"><circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{radius:.1}\"/>"
                )
                .unwrap();
                if ring > 0.0 {
                    write!(
                        svg,
                        "<circle class=\"ring\" cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{ring:.1}\"/>"
                    )
                    .unwrap();
                }
                write!(
                    svg,
                    "<text text-anchor=\"{anchor}\" x=\"{label_x:.1}\" y=\"{label_y:.1}\">"
                )
                .unwrap();
                escape(&mut svg, &text(i)).unwrap();
                svg.push_str("</text></a>");
            }
        }
        svg.push_str("</svg><p class=\"key\">");
        let folders = self
            .keys
            .iter()
            .enumerate()
            .map(|(k, name)| (k + 1, name.as_str()));
        let loose = self.groups.contains(&0).then_some((0, "top level"));
        for (group, name) in folders.chain(loose) {
            let mine = if group == self.groups[here] {
                " mine"
            } else {
                ""
            };
            write!(svg, "<span class=\"f{group}{mine}\">").unwrap();
            escape(&mut svg, name).unwrap();
            svg.push_str("</span>");
        }
        svg.push_str("</p>");
        svg
    }
}

type Point = (f32, f32);

fn side(a: Point, b: Point, c: Point) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    (side(c, d, a) > 0.0) != (side(c, d, b) > 0.0) && (side(a, b, c) > 0.0) != (side(a, b, d) > 0.0)
}

fn apart(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn away(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
    let along = along.clamp(0.0, 1.0);
    apart(p, (a.0 + along * dx, a.1 + along * dy))
}

fn untangle(start: &[Point], edges: &[(usize, usize)], mut seed: u64) -> Vec<Point> {
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let free = |i: usize, spot: Point, at: &[Point]| {
        (MARGIN.0..=WIDTH - MARGIN.0).contains(&spot.0)
            && (MARGIN.1..=HEIGHT - MARGIN.1).contains(&spot.1)
            && (0..at.len()).all(|k| k == i || apart(spot, at[k]) >= APART - 0.5)
    };
    let crowded = |gap: f32| match gap < CLEAR {
        true => 200.0 + 20.0 * (CLEAR - gap),
        false => 0.0,
    };
    let burden = |i: usize, spot: Point, at: &[Point]| {
        let mut total = 0.6 * apart(spot, start[i]);
        for &(a, b) in edges {
            if a != i && b != i {
                total += crowded(away(spot, at[a], at[b]));
                continue;
            }
            let other = if a == i { b } else { a };
            total += 0.25 * apart(spot, at[other]);
            total += 1000.0
                * edges
                    .iter()
                    .filter(|&&(c, d)| ![c, d].contains(&i) && ![c, d].contains(&other))
                    .filter(|&&(c, d)| cross(spot, at[other], at[c], at[d]))
                    .count() as f32;
            total += (0..at.len())
                .filter(|&k| k != i && k != other)
                .map(|k| crowded(away(at[k], spot, at[other])))
                .sum::<f32>();
        }
        total
    };
    let tangled = |at: &[Point]| -> Vec<usize> {
        let mut nodes = vec![];
        for (k, &(a, b)) in edges.iter().enumerate() {
            for &(c, d) in &edges[..k] {
                let shared = a == c || a == d || b == c || b == d;
                if !shared && cross(at[a], at[b], at[c], at[d]) {
                    nodes.extend([a, b, c, d]);
                }
            }
        }
        nodes
    };
    let score = |at: &[Point]| {
        let tight = edges
            .iter()
            .flat_map(|&(a, b)| (0..at.len()).map(move |k| (a, b, k)))
            .filter(|&(a, b, k)| k != a && k != b && away(at[k], at[a], at[b]) < CLEAR)
            .count();
        tangled(at).len() * 1000 + tight
    };
    let settle = |at: &mut [Point], random: &mut dyn FnMut() -> f32| {
        for _ in 0..60 {
            let mut moved = false;
            for i in 0..at.len() {
                let (from, home) = (at[i], start[i]);
                let mut spots: Vec<Point> = [0.25, 0.5, 0.75, 1.0]
                    .iter()
                    .map(|back| {
                        (
                            from.0 + (home.0 - from.0) * back,
                            from.1 + (home.1 - from.1) * back,
                        )
                    })
                    .collect();
                for reach in [8.0, 16.0, 30.0, 50.0, 80.0, 120.0, 180.0] {
                    let turn = random() * std::f32::consts::TAU;
                    spots.extend((0..8).map(|k| {
                        let angle = turn + k as f32 * std::f32::consts::TAU / 8.0;
                        (from.0 + reach * angle.cos(), from.1 + reach * angle.sin())
                    }));
                }
                let mut best = (burden(i, from, at), from);
                for spot in spots {
                    if spot != from && free(i, spot, at) {
                        let cost = burden(i, spot, at);
                        if cost < best.0 - 0.01 {
                            best = (cost, spot);
                        }
                    }
                }
                if best.1 != from {
                    at[i] = best.1;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    };

    let mut at = start.to_vec();
    settle(&mut at, &mut random);
    for _ in 0..80 {
        let stuck = tangled(&at);
        if stuck.is_empty() {
            break;
        }
        let mut trial = at.clone();
        let i = stuck[(random() * stuck.len() as f32) as usize % stuck.len()];
        for _ in 0..200 {
            let spot = (
                MARGIN.0 + random() * (WIDTH - 2.0 * MARGIN.0),
                MARGIN.1 + random() * (HEIGHT - 2.0 * MARGIN.1),
            );
            if free(i, spot, &trial) {
                trial[i] = spot;
                break;
            }
        }
        settle(&mut trial, &mut random);
        if score(&trial) < score(&at) {
            at = trial;
        }
    }
    at
}
