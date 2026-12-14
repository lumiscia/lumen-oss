//! Keep decoded PCM in its transferred JS buffer. Only adjacent blocks needed by the
//! mixer enter linear memory, including both sides of an interpolation boundary.
use std::cell::RefCell;

use js_sys::Float32Array;
use lumen_engine::audio::PlanSource;

const BLOCK: usize = 4096 * 2;

#[derive(Default)]
struct Block {
    index: Option<usize>,
    samples: Vec<f32>,
}

pub(in crate::preview) struct PreviewSource {
    samples: Float32Array,
    len: usize,
    blocks: [RefCell<Block>; 2],
}

impl PreviewSource {
    pub fn new(samples: Float32Array) -> Self {
        Self {
            len: samples.length() as usize,
            samples,
            blocks: Default::default(),
        }
    }
}

impl PlanSource for PreviewSource {
    fn frames(&self) -> usize {
        self.len / 2
    }

    fn frame(&self, at: usize) -> [f32; 2] {
        if at >= self.len / 2 {
            return [0.0; 2];
        }
        let offset = at * 2;
        let index = offset / BLOCK;
        let mut block = self.blocks[index % self.blocks.len()].borrow_mut();
        if block.index != Some(index) {
            let start = index * BLOCK;
            let end = start.saturating_add(BLOCK).min(self.len);
            block.samples.resize(end - start, 0.0);
            self.samples
                .subarray(start as u32, end as u32)
                .copy_to(&mut block.samples);
            block.index = Some(index);
        }
        let pos = offset % BLOCK;
        [block.samples[pos], block.samples[pos + 1]]
    }
}
