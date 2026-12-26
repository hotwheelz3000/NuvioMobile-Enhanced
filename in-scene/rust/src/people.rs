//! Groups faces into people and names them from the title's own cast (from jellyfin-xray's FaceClusterer and
//! CastLabeller, with stricter limits: the small face model needs them to avoid naming people who are not cast).

use crate::scene::Span;
use crate::vision::{dot, normalize};

/// Mean likeness below which groups stay apart.
const MIN_GROUP: f32 = 0.35;
/// Likeness to a portrait below which a group stays unnamed.
const MIN_NAME: f32 = 0.25;
/// Likeness needed to add a further group to someone who already has one.
const MIN_EXTRA: f32 = 0.32;
/// Likeness needed to join a named group when no portrait matches. jellyfin-xray uses 0.25.
const MIN_ADOPT: f32 = 0.55;
/// How much closer that group must be than anyone else.
const MIN_ADOPT_MARGIN: f32 = 0.1;
/// A group may lose its best match to another group only for someone this close behind.
const MAX_COMPROMISE: f32 = 0.08;
/// How far billing order may tip a close call.
const BILLING_WEIGHT: f32 = 0.05;

pub struct Sighting<'a> {
    pub frame: usize,
    pub vector: &'a [f32],
    pub quality: f32,
}

pub struct Group {
    /// Indexes into the sightings.
    pub members: Vec<usize>,
    /// Frames they were seen in, in order.
    pub frames: Vec<usize>,
    pub vector: Vec<f32>,
    pub seconds: f64,
}

impl Group {
    fn shares_frame(&self, other: &Group) -> bool {
        shares(&self.frames, &other.frames)
    }
}

fn shares(a: &[usize], b: &[usize]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    false
}

struct Node {
    members: Vec<usize>,
    frames: Vec<usize>,
    sum: Vec<f32>,
    weight: f32,
}

impl Node {
    fn merge(a: Node, b: Node) -> Node {
        let mut frames = a.frames;
        frames.extend(b.frames);
        frames.sort_unstable();
        let mut members = a.members;
        members.extend(b.members);
        let sum = a.sum.iter().zip(&b.sum).map(|(x, y)| x + y).collect();
        Node { members, frames, sum, weight: a.weight + b.weight }
    }

    fn likeness(&self, other: &Node) -> f32 {
        dot(&self.sum, &other.sum) / (self.weight * other.weight)
    }
}

/// Average-linkage grouping where two faces in one frame are never one person, by nearest-neighbour chains.
/// `lengths` is how long each frame stands for.
pub fn group(sightings: &[Sighting], lengths: &[f64]) -> Vec<Group> {
    let mut nodes: Vec<Option<Node>> = sightings
        .iter()
        .enumerate()
        .map(|(i, s)| {
            Some(Node {
                members: vec![i],
                frames: vec![s.frame],
                sum: s.vector.iter().map(|v| v * s.quality).collect(),
                weight: s.quality,
            })
        })
        .collect();
    let mut active: Vec<usize> = (0..nodes.len()).collect();
    let mut chain: Vec<usize> = Vec::new();
    let mut finished = Vec::new();
    while let Some(&last) = active.last() {
        if chain.is_empty() {
            chain.push(last);
        }
        let current = chain[chain.len() - 1];
        let previous = (chain.len() > 1).then(|| chain[chain.len() - 2]);
        let node = nodes[current].as_ref().expect("active");
        // Starting from the previous link makes ties resolve to it, which is what ends a chain.
        let mut nearest = previous.map(|p| (p, node.likeness(nodes[p].as_ref().expect("active"))));
        for &other in &active {
            if other == current || Some(other) == previous {
                continue;
            }
            let candidate = nodes[other].as_ref().expect("active");
            let likeness = node.likeness(candidate);
            if nearest.is_none_or(|(_, best)| likeness > best) && !shares(&node.frames, &candidate.frames) {
                nearest = Some((other, likeness));
            }
        }
        match nearest {
            Some((other, likeness)) if likeness >= MIN_GROUP => {
                if Some(other) == previous {
                    chain.truncate(chain.len() - 2);
                    active.retain(|&n| n != current && n != other);
                    let (a, b) = (nodes[current].take().expect("active"), nodes[other].take().expect("active"));
                    nodes.push(Some(Node::merge(a, b)));
                    active.push(nodes.len() - 1);
                } else {
                    chain.push(other);
                }
            }
            _ => {
                // Nothing will ever come closer, so this group is finished.
                finished.push(nodes[current].take().expect("active"));
                active.retain(|&n| n != current);
                chain.pop();
            }
        }
    }
    let mut groups: Vec<Group> = finished
        .into_iter()
        .map(|node| {
            let mut vector = node.sum;
            normalize(&mut vector);
            let seconds = node.frames.iter().map(|&f| lengths[f]).sum();
            Group { members: node.members, frames: node.frames, vector, seconds }
        })
        .collect();
    groups.sort_by(|a, b| b.seconds.total_cmp(&a.seconds).then(a.frames[0].cmp(&b.frames[0])));
    groups
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    /// Index into the cast.
    pub person: usize,
    pub similarity: f32,
    pub confidence: f32,
}

/// `cast` holds each person's index and portrait vector, in billing order.
pub fn label(groups: &[Group], cast: &[(usize, &[f32])]) -> Vec<Option<Label>> {
    let mut labels: Vec<Option<Label>> = vec![None; groups.len()];
    if groups.is_empty() || cast.is_empty() {
        return labels;
    }
    let similarity: Vec<Vec<f32>> =
        groups.iter().map(|g| cast.iter().map(|(_, portrait)| dot(&g.vector, portrait)).collect()).collect();
    let longest = groups.iter().map(|g| g.seconds).fold(f64::MIN_POSITIVE, f64::max);
    let scores: Vec<Vec<f32>> = groups
        .iter()
        .zip(&similarity)
        .map(|(group, row)| {
            let best = row.iter().copied().fold(f32::MIN, f32::max);
            row.iter()
                .zip(cast)
                .map(|(&s, (index, _))| {
                    if s >= MIN_NAME && s >= best - MAX_COMPROMISE {
                        // People with a lot of screen time tend to be billed high.
                        s + BILLING_WEIGHT * (group.seconds / longest) as f32 / (1.0 + *index as f32 / 5.0)
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    let create = |g: usize, p: usize| {
        let runner_up = (0..cast.len()).filter(|&o| o != p).map(|o| similarity[g][o]).fold(f32::MIN, f32::max);
        let runner_up = if cast.len() == 1 { 0.0 } else { runner_up };
        let s = similarity[g][p];
        Label { person: cast[p].0, similarity: s, confidence: confidence(s, s - runner_up) }
    };
    for (g, p) in assign(&scores).into_iter().enumerate() {
        labels[g] = p.map(|p| create(g, p));
    }

    let shares_frame = |labels: &[Option<Label>], person: usize, g: usize| {
        (0..groups.len()).any(|o| labels[o].is_some_and(|l| l.person == person) && groups[o].shares_frame(&groups[g]))
    };
    // One person often splits into several groups, so the leftovers may join someone already named, as long as the
    // two are never on screen together.
    for g in 0..groups.len() {
        if labels[g].is_some() {
            continue;
        }
        let p = (0..cast.len()).max_by(|&a, &b| similarity[g][a].total_cmp(&similarity[g][b])).unwrap_or(0);
        if similarity[g][p] >= MIN_EXTRA && !shares_frame(&labels, cast[p].0, g) {
            labels[g] = Some(create(g, p));
        }
    }

    // Side profiles rarely match a headshot but do match the same person's other angles. Compare only with groups
    // named from portraits, so one mistake cannot spread.
    let named = labels.clone();
    for g in 0..groups.len() {
        if named[g].is_some() {
            continue;
        }
        let likeness = |o: usize| dot(&groups[g].vector, &groups[o].vector);
        let Some(best) = (0..groups.len())
            .filter(|&o| named[o].is_some())
            .max_by(|&a, &b| likeness(a).total_cmp(&likeness(b)))
        else {
            continue;
        };
        let source = named[best].expect("filtered");
        let rival = (0..groups.len())
            .filter(|&o| o != g)
            .filter(|&o| match named[o] {
                Some(label) => label.person != source.person,
                None => groups[o].seconds > groups[g].seconds,
            })
            .map(likeness)
            .fold(0.0, f32::max);
        let margin = likeness(best) - rival;
        if likeness(best) >= MIN_ADOPT && margin >= MIN_ADOPT_MARGIN && !shares_frame(&named, source.person, g) {
            labels[g] = Some(Label {
                person: source.person,
                similarity: likeness(best),
                confidence: confidence(likeness(best), margin).min(source.confidence),
            });
        }
    }
    labels
}

/// High only when the match is both strong and clearly ahead of the next person.
fn confidence(similarity: f32, margin: f32) -> f32 {
    ((similarity - 0.15) / 0.35).clamp(0.0, 1.0) * (0.5 + margin * 2.5).clamp(0.0, 1.0)
}

/// The pairing of rows with columns that has the highest total score (Hungarian method). Zero means no match.
fn assign(scores: &[Vec<f32>]) -> Vec<Option<usize>> {
    let rows = scores.len();
    let columns = scores[0].len();
    // A spare column per row lets anyone stay unmatched.
    let width = columns + rows;
    let cost = |r: usize, c: usize| if c < columns { -(scores[r][c] as f64) } else { 0.0 };
    let mut row_price = vec![0.0; rows + 1];
    let mut column_price = vec![0.0; width + 1];
    let mut matched = vec![0usize; width + 1];
    let mut way = vec![0usize; width + 1];
    for row in 1..=rows {
        matched[0] = row;
        let mut column = 0;
        let mut least = vec![f64::INFINITY; width + 1];
        let mut used = vec![false; width + 1];
        loop {
            used[column] = true;
            let current = matched[column];
            let (mut delta, mut next) = (f64::INFINITY, 0);
            for c in 1..=width {
                if used[c] {
                    continue;
                }
                let reduced = cost(current - 1, c - 1) - row_price[current] - column_price[c];
                if reduced < least[c] {
                    least[c] = reduced;
                    way[c] = column;
                }
                if least[c] < delta {
                    delta = least[c];
                    next = c;
                }
            }
            for c in 0..=width {
                if used[c] {
                    row_price[matched[c]] += delta;
                    column_price[c] -= delta;
                } else {
                    least[c] -= delta;
                }
            }
            column = next;
            if matched[column] == 0 {
                break;
            }
        }
        while column != 0 {
            matched[column] = matched[way[column]];
            column = way[column];
        }
    }
    let mut result = vec![None; rows];
    for c in 1..=columns {
        if matched[c] > 0 && scores[matched[c] - 1][c - 1] > 0.0 {
            result[matched[c] - 1] = Some(c - 1);
        }
    }
    result
}

/// Names stay up a little after someone is last seen, so they can be read and do not flicker.
const HOLD: f64 = 15.0;
/// Long enough for a conversation to cut away and back.
const MAX_GAP: f64 = 45.0;
/// Scene boundaries are not always right, so a short absence is not leaving even across one.
const MAX_GAP_BETWEEN_SCENES: f64 = 15.0;

/// When to list one person: from when they appear until shortly after they leave, kept through short cutaways.
pub fn stays(appearances: &[Span], scenes: &[Span]) -> Vec<Span> {
    let scene_end = |time: f64| scenes.iter().find(|s| time > s.start && time <= s.end).map_or(time, |s| s.end);
    let held = |stay: Span| Span { start: stay.start, end: stay.end.max((stay.end + HOLD).min(scene_end(stay.end))) };
    let mut result = Vec::new();
    let mut open: Option<Span> = None;
    for &next in appearances {
        open = Some(match open {
            None => next,
            Some(stay) => {
                let allowed = if next.start < scene_end(stay.end) { MAX_GAP } else { MAX_GAP_BETWEEN_SCENES };
                if next.start - stay.end <= allowed {
                    Span { start: stay.start, end: stay.end.max(next.end) }
                } else {
                    result.push(held(stay));
                    next
                }
            }
        });
    }
    result.extend(open.map(held));
    result
}
