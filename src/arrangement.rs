//! All coordinates are relative to the top of the scrollable contents.
//! Painting, hit-testing, arrow navigation and drag selection use the same rectangles.
use crate::Asset;
use eframe::egui::{Rect, pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrangement {
    #[default]
    Grid,
    Justified,
    Masonry,
    List,
}

#[derive(Default)]
pub struct Placement {
    pub bounds: Vec<Rect>,
    pub height: f32,
    pub columns: usize,
    pub view: Arrangement,
    pub width: f32,
    pub thumb: f32,
}

fn ratio(a: &Asset) -> f32 {
    if a.width != 0 && a.height != 0 {
        (a.width as f32 / a.height as f32).clamp(0.42, 3.)
    } else if a.kind == "audio" {
        2.
    } else if a.kind == "video" {
        16. / 9.
    } else {
        1.
    }
}

impl Placement {
    pub fn new(items: &[Asset], width: f32, thumb: f32, view: Arrangement) -> Self {
        let gap = 7.;
        let cols = if view == Arrangement::List {
            1
        } else {
            ((width + gap) / (thumb + gap)).round().max(1.) as usize
        };
        let cell = (width + gap) / cols as f32 - gap;
        let mut bounds = Vec::with_capacity(items.len());
        match view {
            Arrangement::Grid | Arrangement::List => {
                let (h, spacing) = if view == Arrangement::List {
                    (50., 2.)
                } else {
                    ((cell * 0.67).clamp(70., 255.) + 25., 7.)
                };
                for i in 0..items.len() {
                    let p = pos2(
                        (i % cols) as f32 * (cell + gap),
                        (i / cols) as f32 * (h + spacing),
                    );
                    bounds.push(Rect::from_min_size(p, vec2(cell, h)));
                }
            }
            Arrangement::Justified => {
                let mut y = 0.;
                let target = (thumb * 0.76).min(width * 0.8);
                let mut start = 0;
                while start < items.len() {
                    let mut end = start;
                    let mut sum = 0.;
                    while end < items.len() {
                        let next = sum + ratio(&items[end]);
                        let next_width = next * target + (end - start) as f32 * gap;
                        if end > start
                            && next_width > width
                            && next_width - width
                                > width - (sum * target + (end - start - 1) as f32 * gap)
                        {
                            break;
                        }
                        sum = next;
                        end += 1;
                        if next_width >= width {
                            break;
                        }
                    }
                    let fit = (width - (end - start - 1) as f32 * gap) / sum;
                    // Leave a short last row at its natural size.
                    let h = if end == items.len() {
                        fit.min(target)
                    } else {
                        fit.min(target * 1.55)
                    };
                    let mut x = 0.;
                    for a in &items[start..end] {
                        let w = h * ratio(a);
                        bounds.push(Rect::from_min_size(pos2(x, y), vec2(w, h + 25.)));
                        x += w + gap;
                    }
                    y += h + 25. + gap;
                    start = end;
                }
            }
            Arrangement::Masonry => {
                let mut bottom = vec![0f32; cols];
                for a in items {
                    let col = bottom
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| a.total_cmp(b))
                        .map_or(0, |(i, _)| i);
                    let h = cell / ratio(a) + 25.;
                    let r = Rect::from_min_size(
                        pos2(col as f32 * (cell + gap), bottom[col]),
                        vec2(cell, h),
                    );
                    bottom[col] = r.bottom() + gap;
                    bounds.push(r);
                }
            }
        }
        let height = bounds.iter().map(Rect::bottom).fold(0f32, f32::max);
        Self {
            bounds,
            height,
            columns: cols,
            view,
            width,
            thumb,
        }
    }

    pub fn vertical(&self, idx: usize, down: bool, x: f32) -> Option<usize> {
        let current = self.bounds.get(idx)?;
        let distance = |r: &Rect| {
            if down {
                r.top() - current.bottom()
            } else {
                current.top() - r.bottom()
            }
        };
        self.bounds
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                distance(r) > 0.
                    && (self.view != Arrangement::Masonry
                        || (r.left() - current.left()).abs() < 0.1)
            })
            .min_by(|(_, a), (_, b)| {
                distance(a).total_cmp(&distance(b)).then_with(|| {
                    (a.center().x - x)
                        .abs()
                        .total_cmp(&(b.center().x - x).abs())
                })
            })
            .map(|(i, _)| i)
    }

    pub fn horizontal(&self, idx: usize, right: bool) -> Option<usize> {
        let current = self.bounds.get(idx)?;
        if self.view != Arrangement::Masonry {
            return idx
                .checked_add_signed(if right { 1 } else { -1 })
                .filter(|i| *i < self.bounds.len());
        }
        let side = if right {
            current.right() + 7.
        } else {
            current.left() - current.width() - 7.
        };
        self.bounds
            .iter()
            .enumerate()
            .filter(|(_, r)| (r.left() - side).abs() < 0.1)
            .min_by(|(_, a), (_, b)| {
                (a.center().y - current.center().y)
                    .abs()
                    .total_cmp(&(b.center().y - current.center().y).abs())
            })
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_aspect_rows_fit_and_neighbors_follow_the_picture() {
        let items: Vec<_> = (0..53)
            .map(|i| Asset {
                width: [480, 120, 220, 720, 450][i % 5],
                height: 300,
                ..Default::default()
            })
            .collect();
        for w in [350., 720., 1260.] {
            for view in [
                Arrangement::Grid,
                Arrangement::List,
                Arrangement::Masonry,
                Arrangement::Justified,
            ] {
                let p = Placement::new(&items, w, 158., view);
                for (i, r) in p.bounds.iter().enumerate() {
                    assert!(r.is_positive() && r.left() >= 0. && r.right() <= w + 0.01);
                    assert!(!p.bounds[..i].iter().any(|o| o.intersects(*r)));
                    if let Some(next) = p.vertical(i, true, r.center().x) {
                        assert!(p.bounds[next].top() > r.bottom());
                        assert_eq!(p.vertical(next, false, r.center().x), Some(i));
                    }
                }
            }
        }
    }
}
