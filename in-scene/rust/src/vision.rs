//! Finds faces (SCRFD) and turns each into an identity vector (ArcFace), like jellyfin-xray.

use std::io::{Cursor, Read};

use rten::{Model, ModelOptions, RunOptions, ThreadPool};
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use sha2::{Digest, Sha256};
use std::sync::Arc;

pub type Result<T> = std::result::Result<T, String>;

/// Few threads, so the video keeps the fast cores to itself.
const THREADS: usize = 2;

/// SHA-256 of the one model file this was tuned for: anything else is refused.
const MODEL_SHA256: &str = "57d31b56b6ffa911c8a73cfc1707c73cab76efe7f13b675a05223bf42de47c72";
const DETECTOR_FILE: &str = "det_500m.onnx";
const EMBEDDER_FILE: &str = "w600k_mbf.onnx";
const INPUT_SIZE: usize = 640;
const CROP: usize = 112;
const MAX_OVERLAP: f32 = 0.4;
/// Left eye, right eye, nose, left and right mouth corner, in the crop ArcFace was trained on.
const TEMPLATE: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// RGB, row by row.
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn from_jpeg(bytes: &[u8]) -> Result<Self> {
        use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(bytes, options);
        let pixels = decoder.decode().map_err(|e| format!("picture: {e:?}"))?;
        let (width, height) = decoder.dimensions().ok_or("picture has no size")?;
        if width == 0 || height == 0 || pixels.len() < width * height * 3 {
            return Err("picture is incomplete".into());
        }
        Ok(Self { width, height, pixels })
    }

    /// Adds a black border, which helps with portraits cropped tight around the face.
    pub fn padded(&self) -> Self {
        let (dx, dy) = (self.width / 2, self.height / 2);
        let (width, height) = (self.width + dx * 2, self.height + dy * 2);
        let mut pixels = vec![0; width * height * 3];
        for y in 0..self.height {
            let from = y * self.width * 3;
            let to = ((y + dy) * width + dx) * 3;
            pixels[to..to + self.width * 3].copy_from_slice(&self.pixels[from..from + self.width * 3]);
        }
        Self { width, height, pixels }
    }

    fn sample(&self, x: f32, y: f32) -> [f32; 3] {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let pixel = |x: i32, y: i32| -> [f32; 3] {
            if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
                return [0.0; 3];
            }
            let at = (y as usize * self.width + x as usize) * 3;
            [self.pixels[at] as f32, self.pixels[at + 1] as f32, self.pixels[at + 2] as f32]
        };
        let (a, b, c, d) = (pixel(x0, y0), pixel(x0 + 1, y0), pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
        })
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    /// Left, top, right, bottom in pixels.
    pub bounds: [f32; 4],
    pub score: f32,
    pub landmarks: [[f32; 2]; 5],
}

#[derive(Clone, Debug)]
pub struct Face {
    pub bounds: [f32; 4],
    /// Unit length.
    pub vector: Vec<f32>,
    /// Length of the raw vector: clear faces have longer ones.
    pub quality: f32,
}

pub struct Vision {
    detector: Model,
    embedder: Model,
    pool: Arc<ThreadPool>,
}

impl Vision {
    /// Reads both models from InsightFace's `buffalo_sc.zip`.
    pub fn from_zip(bytes: &[u8]) -> Result<Self> {
        let digest: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        if digest != MODEL_SHA256 {
            return Err("the face model file is damaged or has changed".into());
        }
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("model file: {e}"))?;
        let detector = read_model(&mut archive, DETECTOR_FILE)?;
        let embedder = read_model(&mut archive, EMBEDDER_FILE)?;
        Ok(Self { detector, embedder, pool: Arc::new(ThreadPool::with_num_threads(THREADS)) })
    }

    pub fn faces(&mut self, image: &Image, min_score: f32) -> Result<Vec<Face>> {
        self.detect(image, min_score)?.iter().map(|face| self.embed(image, face)).collect()
    }

    /// The identity vector of the biggest face in a portrait.
    pub fn portrait(&mut self, image: &Image) -> Result<Option<Vec<f32>>> {
        let mut found = self.detect(image, 0.3)?;
        let padded;
        let mut source = image;
        if found.is_empty() {
            padded = image.padded();
            found = self.detect(&padded, 0.3)?;
            source = &padded;
        }
        let biggest = found.into_iter().max_by(|a, b| {
            (a.bounds[2] - a.bounds[0]).total_cmp(&(b.bounds[2] - b.bounds[0]))
        });
        biggest.map(|face| self.embed(source, &face).map(|f| f.vector)).transpose()
    }

    pub fn detect(&mut self, image: &Image, min_score: f32) -> Result<Vec<Candidate>> {
        let scale = INPUT_SIZE as f32 / image.width.max(image.height) as f32;
        let fitted = |length: usize| ((length as f32 * scale) as usize).max(1);
        let (used_width, used_height) = (fitted(image.width), fitted(image.height));
        let (width, height) = (used_width.div_ceil(32) * 32, used_height.div_ceil(32) * 32);
        let plane = width * height;
        // What the model was fed for padding while the thresholds were tuned: black.
        let mut input = vec![-127.5 / 128.0; plane * 3];
        for y in 0..used_height {
            let sy = (y as f32 + 0.5) / scale - 0.5;
            for x in 0..used_width {
                let sx = (x as f32 + 0.5) / scale - 0.5;
                let colour = image.sample(sx.clamp(0.0, image.width as f32 - 1.0), sy.clamp(0.0, image.height as f32 - 1.0));
                for (channel, value) in colour.iter().enumerate() {
                    input[channel * plane + y * width + x] = (value - 127.5) / 128.0;
                }
            }
        }
        let outputs = run(&self.detector, &self.pool, input, [1, 3, height, width])?;
        let mut candidates = Vec::new();
        for (level, stride) in [8usize, 16, 32].into_iter().enumerate() {
            let (scores, boxes, points) = (&outputs[level], &outputs[level + 3], &outputs[level + 6]);
            let columns = width / stride;
            let step = stride as f32;
            for (i, &score) in scores.iter().enumerate() {
                if score < min_score {
                    continue;
                }
                let cell = i / 2;
                let (cx, cy) = ((cell % columns * stride) as f32, (cell / columns * stride) as f32);
                let edge = |n: usize| boxes[i * 4 + n] * step;
                candidates.push(Candidate {
                    bounds: [(cx - edge(0)) / scale, (cy - edge(1)) / scale, (cx + edge(2)) / scale, (cy + edge(3)) / scale],
                    score,
                    landmarks: std::array::from_fn(|p| {
                        [(cx + points[i * 10 + p * 2] * step) / scale, (cy + points[i * 10 + p * 2 + 1] * step) / scale]
                    }),
                });
            }
        }
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Candidate> = Vec::new();
        for candidate in candidates {
            if kept.iter().all(|other| overlap(&other.bounds, &candidate.bounds) <= MAX_OVERLAP) {
                kept.push(candidate);
            }
        }
        Ok(kept)
    }

    fn embed(&self, image: &Image, face: &Candidate) -> Result<Face> {
        let (a, b, tx, ty) = template_to_image(&face.landmarks);
        let plane = CROP * CROP;
        let mut input = vec![0.0; plane * 3];
        for y in 0..CROP {
            for x in 0..CROP {
                let (fx, fy) = (x as f32, y as f32);
                let colour = image.sample(a * fx - b * fy + tx, b * fx + a * fy + ty);
                for (channel, value) in colour.iter().enumerate() {
                    input[channel * plane + y * CROP + x] = (value - 127.5) / 127.5;
                }
            }
        }
        let mut vector = run(&self.embedder, &self.pool, input, [1, 3, CROP, CROP])?.swap_remove(0);
        let quality = normalize(&mut vector);
        Ok(Face { bounds: face.bounds, vector, quality })
    }
}

fn read_model(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Model> {
    let mut bytes = Vec::new();
    archive
        .by_name(name)
        .map_err(|e| format!("{name}: {e}"))?
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{name}: {e}"))?;
    ModelOptions::with_all_ops().load(bytes).map_err(|e| format!("{name}: {e}"))
}

fn run(model: &Model, pool: &Arc<ThreadPool>, input: Vec<f32>, shape: [usize; 4]) -> Result<Vec<Vec<f32>>> {
    let tensor = NdTensor::from_data(shape, input);
    let options = RunOptions::default().with_thread_pool(Some(pool.clone()));
    let outputs = model
        .run(vec![(model.input_ids()[0], tensor.view().into())], model.output_ids(), Some(options))
        .map_err(|e| format!("model: {e}"))?;
    outputs
        .into_iter()
        .map(|value| {
            let tensor: rten_tensor::Tensor<f32> = value.try_into().map_err(|e| format!("model output: {e:?}"))?;
            Ok(tensor.to_vec())
        })
        .collect()
}

/// Least-squares rotation, scale and shift from the template to the picture.
fn template_to_image(points: &[[f32; 2]; 5]) -> (f32, f32, f32, f32) {
    let mean = |set: &[[f32; 2]; 5], axis: usize| set.iter().map(|p| p[axis]).sum::<f32>() / 5.0;
    let (sx, sy, dx, dy) = (mean(&TEMPLATE, 0), mean(&TEMPLATE, 1), mean(points, 0), mean(points, 1));
    let (mut dot, mut cross, mut norm) = (0.0, 0.0, 0.0);
    for (from, to) in TEMPLATE.iter().zip(points) {
        let (fx, fy, tx, ty) = (from[0] - sx, from[1] - sy, to[0] - dx, to[1] - dy);
        dot += fx * tx + fy * ty;
        cross += fx * ty - fy * tx;
        norm += fx * fx + fy * fy;
    }
    let (a, b) = (dot / norm, cross / norm);
    (a, b, dx - a * sx + b * sy, dy - b * sx - a * sy)
}

pub fn overlap(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let width = a[2].min(b[2]) - a[0].max(b[0]);
    let height = a[3].min(b[3]) - a[1].max(b[1]);
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let area = |r: &[f32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    width * height / (area(a) + area(b) - width * height)
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight running sums, so the compiler can use the phone's vector unit.
    let mut sums = [0f32; 8];
    let (left, right) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = left.remainder().iter().zip(right.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in left.zip(right) {
        for i in 0..8 {
            sums[i] += x[i] * y[i];
        }
    }
    sums.iter().sum::<f32>() + rest
}

/// Scales to unit length and returns the old length.
pub fn normalize(vector: &mut [f32]) -> f32 {
    let length = dot(vector, vector).sqrt();
    if length > 0.0 {
        vector.iter_mut().for_each(|v| *v /= length);
    }
    length
}
