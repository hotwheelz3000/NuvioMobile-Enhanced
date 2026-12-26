//! Everything known about one title: its cast, the frames looked at so far, and the viewer's name fixes.

use std::io::{Read, Write};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::people::{self, Group, Label, Sighting};
use crate::scene::{self, Look, Span, COLOURS, TILE_VALUES};
use crate::vision::{dot, normalize, Image, Result, Vision};

/// How far either side of a frame its faces are assumed to stay, in seconds.
const MAX_REACH: f64 = 5.0;
/// Faces whose raw vector is shorter than this are too unclear to identify anyone.
const MIN_FACE_QUALITY: f32 = 10.0;
const MIN_FACE_SCORE: f32 = 0.5;
/// Frames closer together than this are the same one, in milliseconds.
const SAME_FRAME_MS: i64 = 400;
/// How alike a group must be to one the viewer has named.
const MIN_FIX_LIKENESS: f32 = 0.7;
const MAX_THUMBNAILS: usize = 10;
const THUMBNAIL_SPACING: f64 = 10.0;
const MAGIC: &[u8; 5] = b"INSC1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub tmdb_id: Option<String>,
    /// Address of their picture, kept so the app can show it again later.
    #[serde(default)]
    pub photo: Option<String>,
}

#[derive(Clone)]
struct SeenFace {
    /// Fractions of the frame: left, top, right, bottom.
    bounds: [f32; 4],
    quality: f32,
    vector: Vec<f32>,
}

#[derive(Clone)]
struct Frame {
    time_ms: i64,
    look: Look,
    faces: Vec<SeenFace>,
}

struct Fix {
    vector: Vec<f32>,
    /// None: this is nobody in the cast.
    person: Option<usize>,
}

pub struct Title {
    duration_ms: i64,
    people: Vec<Person>,
    portraits: Vec<Option<Vec<f32>>>,
    frames: Vec<Frame>,
    fixes: Vec<Fix>,
    solved: Solved,
}

#[derive(Default)]
struct Solved {
    spans: Vec<Span>,
    scenes: Vec<Span>,
    groups: Vec<Group>,
    labels: Vec<Option<Label>>,
    corrected: Vec<bool>,
}

impl Title {
    pub fn new(duration_ms: i64, people: Vec<Person>) -> Self {
        let portraits = vec![None; people.len()];
        Self { duration_ms, people, portraits, frames: Vec::new(), fixes: Vec::new(), solved: Solved::default() }
    }

    /// Learns what a cast member looks like. False when the picture shows no face.
    pub fn add_portrait(&mut self, vision: &mut Vision, person: usize, jpeg: &[u8]) -> Result<bool> {
        let slot = self.portraits.get_mut(person).ok_or("no such person")?;
        *slot = vision.portrait(&Image::from_jpeg(jpeg)?)?;
        Ok(slot.is_some())
    }

    /// Looks at one frame and returns how many usable faces it shows.
    pub fn add_frame(&mut self, vision: &mut Vision, time_ms: i64, jpeg: &[u8]) -> Result<usize> {
        let image = Image::from_jpeg(jpeg)?;
        let (width, height) = (image.width as f32, image.height as f32);
        let faces: Vec<SeenFace> = vision
            .faces(&image, MIN_FACE_SCORE)?
            .into_iter()
            .filter(|f| f.quality >= MIN_FACE_QUALITY)
            .map(|f| SeenFace {
                bounds: [f.bounds[0] / width, f.bounds[1] / height, f.bounds[2] / width, f.bounds[3] / height],
                quality: f.quality,
                vector: f.vector,
            })
            .collect();
        let count = faces.len();
        self.insert(Frame { time_ms, look: Look::of(&image), faces });
        Ok(count)
    }

    fn insert(&mut self, frame: Frame) {
        let at = self.frames.partition_point(|f| f.time_ms < frame.time_ms);
        let near = [at.wrapping_sub(1), at]
            .into_iter()
            .find(|&i| self.frames.get(i).is_some_and(|f| (f.time_ms - frame.time_ms).abs() < SAME_FRAME_MS));
        match near {
            Some(i) => self.frames[i] = Frame { time_ms: self.frames[i].time_ms, ..frame },
            None => self.frames.insert(at, frame),
        }
    }

    /// Works out who is who from everything seen so far. Returns how many groups have a name.
    pub fn solve(&mut self) -> usize {
        let spans = self.spans();
        let looks: Vec<&Look> = self.frames.iter().map(|f| &f.look).collect();
        let scenes = scene::detect(&spans, &looks);
        let sightings: Vec<Sighting> = self
            .frames
            .iter()
            .enumerate()
            .flat_map(|(i, frame)| {
                frame.faces.iter().map(move |face| Sighting { frame: i, vector: &face.vector, quality: face.quality })
            })
            .collect();
        let lengths: Vec<f64> = spans.iter().map(Span::length).collect();
        let groups = people::group(&sightings, &lengths);
        self.solved = Solved { spans, scenes, groups, ..Solved::default() };
        self.relabel()
    }

    fn relabel(&mut self) -> usize {
        let cast: Vec<(usize, &[f32])> =
            self.portraits.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_deref()?))).collect();
        let mut labels = people::label(&self.solved.groups, &cast);
        let mut corrected = vec![false; labels.len()];
        for (g, group) in self.solved.groups.iter().enumerate() {
            let fix = self
                .fixes
                .iter()
                .map(|fix| (dot(&fix.vector, &group.vector), fix))
                .filter(|(likeness, _)| *likeness >= MIN_FIX_LIKENESS)
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((similarity, fix)) = fix {
                labels[g] = fix.person.map(|person| Label { person, similarity, confidence: 1.0 });
                corrected[g] = true;
            }
        }
        self.solved.labels = labels;
        self.solved.corrected = corrected;
        self.solved.labels.iter().flatten().count()
    }

    /// The viewer says that `person`, as listed at `time_ms`, is really `actual`, or nobody in the cast.
    /// Returns how many groups that settled.
    pub fn fix(&mut self, time_ms: i64, person: usize, actual: Option<usize>) -> usize {
        if actual.is_some_and(|a| a >= self.people.len()) {
            return 0;
        }
        let time = time_ms as f64 / 1000.0;
        let listed: Vec<usize> =
            (0..self.solved.groups.len()).filter(|&g| self.solved.labels[g].is_some_and(|l| l.person == person)).collect();
        // Several groups can carry one name: the wrong one is whichever is on screen around now.
        let distance = |g: usize| {
            self.appearances(g)
                .iter()
                .map(|s| if time < s.start { s.start - time } else { (time - s.end).max(0.0) })
                .fold(f64::INFINITY, f64::min)
        };
        let Some(nearest) = listed.into_iter().min_by(|&a, &b| distance(a).total_cmp(&distance(b))) else {
            return 0;
        };
        let vector = self.solved.groups[nearest].vector.clone();
        // A newer answer about the same face replaces the old one.
        self.fixes.retain(|fix| dot(&fix.vector, &vector) < MIN_FIX_LIKENESS);
        self.fixes.push(Fix { vector, person: actual });
        self.relabel();
        1
    }

    /// Gives each frame the stretch of the title nearest to it, up to a few seconds either side.
    fn spans(&self) -> Vec<Span> {
        let times: Vec<f64> = self.frames.iter().map(|f| f.time_ms as f64 / 1000.0).collect();
        (0..times.len())
            .map(|i| Span {
                start: if i == 0 { (times[i] - MAX_REACH).max(0.0) } else { ((times[i - 1] + times[i]) / 2.0).max(times[i] - MAX_REACH) },
                end: if i + 1 == times.len() { times[i] + MAX_REACH } else { ((times[i] + times[i + 1]) / 2.0).min(times[i] + MAX_REACH) },
            })
            .collect()
    }

    fn appearances(&self, group: usize) -> Vec<Span> {
        merge(self.solved.groups[group].frames.iter().map(|&f| self.solved.spans[f]).collect())
    }

    /// What the app needs while playing: who to list when, and which moments have been looked at.
    pub fn timeline_json(&self) -> String {
        #[derive(Serialize)]
        struct Stay {
            person: usize,
            start: i64,
            end: i64,
        }
        #[derive(Serialize)]
        struct Timeline<'a> {
            people: &'a [Person],
            portraits: Vec<bool>,
            stays: Vec<Stay>,
            frames: Vec<i64>,
        }
        let mut stays = Vec::new();
        for person in 0..self.people.len() {
            let seen: Vec<Span> = (0..self.solved.groups.len())
                .filter(|&g| self.solved.labels[g].is_some_and(|l| l.person == person))
                .flat_map(|g| self.appearances(g))
                .collect();
            for stay in people::stays(&merge(seen), &self.solved.scenes) {
                stays.push(Stay { person, start: (stay.start * 1000.0) as i64, end: (stay.end * 1000.0) as i64 });
            }
        }
        let timeline = Timeline {
            people: &self.people,
            portraits: self.portraits.iter().map(Option::is_some).collect(),
            stays,
            frames: self.frames.iter().map(|f| f.time_ms).collect(),
        };
        serde_json::to_string(&timeline).unwrap_or_default()
    }

    /// The result in jellyfin-xray's own file format (version 1).
    pub fn document_json(&self, unix_seconds: i64) -> String {
        let round = |value: f64, places: i32| (value * 10f64.powi(places)).round() / 10f64.powi(places);
        let span = |s: &Span| serde_json::json!({ "start": round(s.start, 3), "end": round(s.end, 3) });
        let people: Vec<_> = self
            .people
            .iter()
            .enumerate()
            .map(|(id, p)| serde_json::json!({ "id": id, "name": p.name, "role": p.role, "tmdbId": p.tmdb_id }))
            .collect();
        let every_face: Vec<(usize, &SeenFace)> =
            self.frames.iter().enumerate().flat_map(|(i, f)| f.faces.iter().map(move |face| (i, face))).collect();
        let clusters: Vec<_> = self
            .solved
            .groups
            .iter()
            .enumerate()
            .map(|(id, group)| {
                let label = self.solved.labels[id];
                let mut faces: Vec<_> = group.members.iter().filter_map(|&m| every_face.get(m)).collect();
                faces.sort_by(|a, b| b.1.quality.total_cmp(&a.1.quality));
                let mut moments = Vec::new();
                let mut thumbnails = Vec::new();
                for (frame, face) in faces {
                    let time = self.frames[*frame].time_ms as f64 / 1000.0;
                    let moment = (time / THUMBNAIL_SPACING) as i64;
                    if moments.contains(&moment) || thumbnails.len() >= MAX_THUMBNAILS {
                        continue;
                    }
                    moments.push(moment);
                    let [left, top, right, bottom] = face.bounds.map(f64::from);
                    thumbnails.push(serde_json::json!({
                        "time": round(time, 3), "left": round(left, 4), "top": round(top, 4),
                        "width": round(right - left, 4), "height": round(bottom - top, 4),
                    }));
                }
                serde_json::json!({
                    "id": id,
                    "personId": label.map(|l| l.person),
                    "confidence": round(label.map_or(0.0, |l| l.confidence as f64), 3),
                    "similarity": round(label.map_or(0.0, |l| l.similarity as f64), 3),
                    "thumbnails": thumbnails,
                    "appearances": self.appearances(id).iter().map(span).collect::<Vec<_>>(),
                    "corrected": self.solved.corrected[id],
                    "signature": base64::engine::general_purpose::STANDARD
                        .encode(pack(&group.vector).iter().map(|&v| v as u8).collect::<Vec<_>>()),
                })
            })
            .collect();
        let made = iso_time(unix_seconds);
        serde_json::json!({
            "version": 1,
            "preview": false,
            "generatedAt": made,
            "duration": self.duration_ms as f64 / 1000.0,
            // A stream has no file size or date to go by.
            "media": { "size": 0, "modifiedUtc": made },
            "people": people,
            "scenes": self.solved.scenes.iter().map(span).collect::<Vec<_>>(),
            "clusters": clusters,
        })
        .to_string()
    }

    /// Everything needed to carry on later without looking at any frame or portrait again.
    pub fn save(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        out.extend(self.duration_ms.to_le_bytes());
        let people = serde_json::to_vec(&self.people).map_err(|e| e.to_string())?;
        out.extend((people.len() as u32).to_le_bytes());
        out.extend(people);
        for portrait in &self.portraits {
            out.push(portrait.is_some() as u8);
            portrait.iter().for_each(|p| write_vector(&mut out, p));
        }
        out.extend((self.fixes.len() as u32).to_le_bytes());
        for fix in &self.fixes {
            out.extend(fix.person.map_or(-1, |p| p as i32).to_le_bytes());
            write_vector(&mut out, &fix.vector);
        }
        out.extend((self.frames.len() as u32).to_le_bytes());
        for frame in &self.frames {
            out.extend(frame.time_ms.to_le_bytes());
            out.extend(&frame.look.colours);
            out.extend(&frame.look.tiles);
            out.extend((frame.faces.len() as u16).to_le_bytes());
            for face in &frame.faces {
                face.bounds.iter().for_each(|b| out.extend(b.to_le_bytes()));
                out.extend(face.quality.to_le_bytes());
                write_vector(&mut out, &face.vector);
            }
        }
        let mut packed = flate2::write::DeflateEncoder::new(MAGIC.to_vec(), flate2::Compression::fast());
        packed.write_all(&out).map_err(|e| e.to_string())?;
        packed.finish().map_err(|e| e.to_string())
    }

    pub fn load(bytes: &[u8]) -> Result<Self> {
        let packed = bytes.strip_prefix(MAGIC).ok_or("not an In scene file")?;
        let mut raw = Vec::new();
        flate2::read::DeflateDecoder::new(packed).read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let mut input = Reader(&raw);
        let duration_ms = i64::from_le_bytes(input.array()?);
        let length = u32::from_le_bytes(input.array()?) as usize;
        let people: Vec<Person> = serde_json::from_slice(input.take(length)?).map_err(|e| e.to_string())?;
        let mut portraits = Vec::new();
        for _ in 0..people.len() {
            portraits.push(if input.take(1)?[0] == 1 { Some(input.vector()?) } else { None });
        }
        let mut fixes = Vec::new();
        for _ in 0..u32::from_le_bytes(input.array()?) {
            let person = usize::try_from(i32::from_le_bytes(input.array()?)).ok().filter(|&p| p < people.len());
            fixes.push(Fix { person, vector: input.vector()? });
        }
        let mut frames = Vec::new();
        for _ in 0..u32::from_le_bytes(input.array()?) {
            let time_ms = i64::from_le_bytes(input.array()?);
            let look = Look { colours: input.take(COLOURS)?.to_vec(), tiles: input.take(TILE_VALUES)?.to_vec() };
            let mut faces = Vec::new();
            for _ in 0..u16::from_le_bytes(input.array()?) {
                let mut number = || Ok::<f32, String>(f32::from_le_bytes(input.array()?));
                let bounds = [number()?, number()?, number()?, number()?];
                let quality = number()?;
                faces.push(SeenFace { bounds, quality, vector: input.vector()? });
            }
            frames.push(Frame { time_ms, look, faces });
        }
        let mut title = Self { duration_ms, people, portraits, frames, fixes, solved: Solved::default() };
        title.solve();
        Ok(title)
    }
}

fn merge(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<Span> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start - last.end <= 1e-6 => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

const VECTOR: usize = 512;

/// One byte per value is precise enough to compare and small enough to save.
fn pack(vector: &[f32]) -> Vec<i8> {
    let largest = vector.iter().fold(0f32, |m, v| m.max(v.abs())).max(f32::MIN_POSITIVE);
    vector.iter().map(|v| (v / largest * 127.0).round() as i8).collect()
}

fn write_vector(out: &mut Vec<u8>, vector: &[f32]) {
    out.extend(pack(vector).iter().map(|&v| v as u8));
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.0.len() < count {
            return Err("the In scene file is cut short".into());
        }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| "unreachable".to_string())
    }

    fn vector(&mut self) -> Result<Vec<f32>> {
        let mut vector: Vec<f32> = self.take(VECTOR)?.iter().map(|&v| v as i8 as f32).collect();
        normalize(&mut vector);
        Ok(vector)
    }
}

fn iso_time(unix_seconds: i64) -> String {
    let (days, seconds) = (unix_seconds.div_euclid(86_400), unix_seconds.rem_euclid(86_400));
    // Days to a calendar date, counting years from March so that leap days fall at the end.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year_of_era + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up face: person `who`, with a little of its own direction so no two are identical.
    fn face(who: usize, wobble: usize) -> SeenFace {
        let mut vector = vec![0.0; VECTOR];
        vector[who] = 1.0;
        vector[100 + wobble % 300] = 0.4;
        normalize(&mut vector);
        SeenFace { bounds: [0.1, 0.1, 0.2, 0.3], quality: 20.0, vector }
    }

    fn frame(seconds: i64, who: &[usize]) -> Frame {
        let look = Look { colours: vec![10; COLOURS], tiles: vec![90; TILE_VALUES] };
        let faces = who.iter().map(|&w| face(w, seconds as usize + w * 7)).collect();
        Frame { time_ms: seconds * 1000, look, faces }
    }

    fn title(known: &[usize]) -> Title {
        let person = |i: usize| Person { name: format!("Actor {i}"), role: None, tmdb_id: Some(i.to_string()), photo: None };
        let mut title = Title::new(600_000, (0..3).map(person).collect());
        for &k in known {
            title.portraits[k] = Some(face(k, 299).vector);
        }
        for t in (0..60).step_by(3) {
            title.insert(frame(t, &[0, 1]));
        }
        for t in (60..120).step_by(3) {
            title.insert(frame(t, &[2]));
        }
        title.solve();
        title
    }

    fn listed(title: &Title, seconds: i64) -> Vec<usize> {
        let json: serde_json::Value = serde_json::from_str(&title.timeline_json()).unwrap();
        let ms = seconds * 1000;
        json["stays"].as_array().unwrap().iter()
            .filter(|s| s["start"].as_i64().unwrap() <= ms && s["end"].as_i64().unwrap() > ms)
            .map(|s| s["person"].as_u64().unwrap() as usize)
            .collect()
    }

    #[test]
    fn lists_who_is_on_screen() {
        let title = title(&[0, 1, 2]);
        assert_eq!(listed(&title, 30), [0, 1]);
        assert_eq!(listed(&title, 100), [2]);
    }

    #[test]
    fn someone_without_a_portrait_stays_hidden() {
        let title = title(&[0, 1]);
        assert_eq!(listed(&title, 100), Vec::<usize>::new());
    }

    #[test]
    fn a_short_cutaway_does_not_drop_anyone() {
        let mut title = title(&[0, 1, 2]);
        title.frames.retain(|f| f.time_ms < 20_000 || f.time_ms > 40_000);
        title.solve();
        assert_eq!(listed(&title, 30), [0, 1]);
    }

    #[test]
    fn a_fix_applies_to_the_whole_title_and_can_be_changed() {
        let mut title = title(&[0, 1]);
        assert_eq!(title.fix(30_000, 0, Some(2)), 1);
        assert_eq!(listed(&title, 3), [1, 2]);
        assert_eq!(listed(&title, 55), [1, 2]);
        assert_eq!(title.fix(30_000, 2, None), 1);
        assert_eq!(listed(&title, 30), [1]);
        assert_eq!(title.fixes.len(), 1);
        assert_eq!(title.fix(30_000, 2, Some(99)), 0);
    }

    #[test]
    fn saving_and_loading_keeps_everything() {
        let mut before = title(&[0, 1, 2]);
        before.fix(100_000, 2, None);
        let after = Title::load(&before.save().unwrap()).unwrap();
        assert_eq!(before.timeline_json(), after.timeline_json());
        assert!(Title::load(b"junk").is_err());
        let saved = before.save().unwrap();
        assert!(Title::load(&saved[..saved.len() / 2]).is_err());
    }

    #[test]
    fn frames_can_arrive_in_any_order() {
        let mut title = title(&[0, 1, 2]);
        title.insert(frame(200, &[1]));
        title.insert(frame(190, &[1]));
        title.insert(frame(200, &[1]));
        title.solve();
        assert!(title.frames.windows(2).all(|w| w[0].time_ms < w[1].time_ms));
        assert_eq!(listed(&title, 195), [1]);
    }

    #[test]
    fn writes_the_jellyfin_xray_format() {
        let json: serde_json::Value = serde_json::from_str(&title(&[0, 1, 2]).document_json(1_798_281_960)).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(json["generatedAt"], "2026-12-26T10:46:00Z");
        assert_eq!(json["clusters"].as_array().unwrap().len(), 3);
        assert_eq!(json["clusters"][0]["thumbnails"][0]["width"], 0.1);
    }
}
