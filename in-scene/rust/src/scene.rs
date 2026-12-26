//! Splits a title into scenes by how its frames look (from jellyfin-xray's SceneDetector and FrameLook).

use crate::vision::{dot, normalize, Image};

const GRID: (usize, usize) = (64, 36);
const TILES: (usize, usize) = (8, 4);
const LEVELS: usize = 8;
pub const COLOURS: usize = LEVELS * LEVELS * LEVELS;
pub const TILE_VALUES: usize = TILES.0 * TILES.1 * 3;
/// How strongly a different layout counts against two frames with the same colours.
const LAYOUT_WEIGHT: f32 = 1.5;

const MAX_LINK_GAP: f64 = 30.0;
const MIN_LIKENESS: f32 = 0.69;
const MIN_DURATION: f64 = 20.0;
const MAX_DURATION: f64 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
}

/// A frame reduced to how much of each colour it has, and roughly where. One byte per value.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub colours: Vec<u8>,
    pub tiles: Vec<u8>,
}

impl Look {
    pub fn of(image: &Image) -> Self {
        let mut colours = vec![0f32; COLOURS];
        let mut tiles = vec![0f32; TILE_VALUES];
        for y in 0..GRID.1 {
            for x in 0..GRID.0 {
                let mean = average(image, x, y);
                let level = |c: usize| mean[c] as usize * LEVELS / 256;
                colours[(level(0) * LEVELS + level(1)) * LEVELS + level(2)] += 1.0;
                let tile = (y * TILES.1 / GRID.1 * TILES.0 + x * TILES.0 / GRID.0) * 3;
                for channel in 0..3 {
                    tiles[tile + channel] += mean[channel] as f32 * (TILES.0 * TILES.1) as f32 / (GRID.0 * GRID.1) as f32;
                }
            }
        }
        // Square roots stop one large flat area, such as a wall, from drowning out everything else.
        colours.iter_mut().for_each(|c| *c = c.sqrt());
        normalize(&mut colours);
        Self {
            colours: colours.iter().map(|c| (c * 255.0).round() as u8).collect(),
            tiles: tiles.iter().map(|t| t.round().min(255.0) as u8).collect(),
        }
    }
}

/// A look with its values as numbers, for comparing many times.
struct Unpacked {
    colours: Vec<f32>,
    tiles: Vec<f32>,
}

impl Unpacked {
    fn of(look: &Look) -> Self {
        let mut colours: Vec<f32> = look.colours.iter().map(|&c| c as f32).collect();
        normalize(&mut colours);
        Self { colours, tiles: look.tiles.iter().map(|&t| t as f32 / 255.0).collect() }
    }

    fn likeness(&self, other: &Self) -> f32 {
        let squares: f32 = self.tiles.iter().zip(&other.tiles).map(|(a, b)| (a - b) * (a - b)).sum();
        dot(&self.colours, &other.colours) - LAYOUT_WEIGHT * (squares / self.tiles.len().max(1) as f32).sqrt()
    }
}

fn average(image: &Image, cell_x: usize, cell_y: usize) -> [u32; 3] {
    let range = |cell: usize, length: usize, cells: usize| {
        let from = (cell * length / cells).min(length - 1);
        from..((cell + 1) * length / cells).clamp(from + 1, length)
    };
    let (columns, rows) = (range(cell_x, image.width, GRID.0), range(cell_y, image.height, GRID.1));
    let count = (columns.len() * rows.len()) as u32;
    let mut sums = [0u32; 3];
    for y in rows {
        for x in columns.clone() {
            let at = (y * image.width + x) * 3;
            for channel in 0..3 {
                sums[channel] += image.pixels[at + channel] as u32;
            }
        }
    }
    sums.map(|sum| sum / count)
}

/// Contiguous scenes made of whole views. A conversation cuts between the same few views, so a cut with closely
/// matching views on both sides is inside a scene, and one without is a scene change.
pub fn detect(views: &[Span], looks: &[&Look]) -> Vec<Span> {
    if views.is_empty() {
        return Vec::new();
    }
    let looks: Vec<Unpacked> = looks.iter().map(|look| Unpacked::of(look)).collect();
    let mut likeness = vec![0f32; views.len()];
    for i in 0..views.len() {
        for j in i + 1..views.len() {
            if views[j].start - views[i].end > MAX_LINK_GAP {
                break;
            }
            let best = looks[i].likeness(&looks[j]);
            for cut in &mut likeness[i + 1..=j] {
                *cut = cut.max(best);
            }
        }
    }
    let span = |first: usize, next: usize| Span { start: views[first].start, end: views[next - 1].end };
    let mut starts: Vec<usize> = (0..views.len()).filter(|&i| i == 0 || likeness[i] < MIN_LIKENESS).collect();
    starts.push(views.len());

    // Short scenes join whichever neighbour looks more alike.
    while starts.len() > 2 {
        let shortest = (0..starts.len() - 1)
            .min_by(|&a, &b| span(starts[a], starts[a + 1]).length().total_cmp(&span(starts[b], starts[b + 1]).length()))
            .unwrap_or(0);
        if span(starts[shortest], starts[shortest + 1]).length() >= MIN_DURATION {
            break;
        }
        let before = if shortest > 0 { likeness[starts[shortest]] } else { f32::NEG_INFINITY };
        let after = if shortest + 2 < starts.len() { likeness[starts[shortest + 1]] } else { f32::NEG_INFINITY };
        starts.remove(if before >= after { shortest } else { shortest + 1 });
    }

    // Long ones are split at their weakest cut: dark places look alike and would otherwise run together.
    let mut s = 0;
    while s + 1 < starts.len() {
        let (first, next) = (starts[s], starts[s + 1]);
        let weakest = (first + 1..next)
            .filter(|&cut| span(first, cut).length() >= MIN_DURATION && span(cut, next).length() >= MIN_DURATION)
            .min_by(|&a, &b| likeness[a].total_cmp(&likeness[b]));
        match weakest {
            Some(cut) if span(first, next).length() > MAX_DURATION => starts.insert(s + 1, cut),
            _ => s += 1,
        }
    }
    starts.windows(2).map(|pair| span(pair[0], pair[1])).collect()
}
