//! Isolated development captures only, excluded from normal builds.
use crate::*;
use egui::{Event, Key, Modifiers, Pos2, RawInput};
pub fn window_size() -> Option<[f32; 2]> {
    let size = std::env::var("XG_ASSETS_SIZE").ok()?;
    let (w, h) = size.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

#[derive(Default)]
pub struct Audit {
    start: Option<Instant>,
    view: String,
    target: Option<i64>,
    phase: usize,
    samples: Vec<serde_json::Value>,
    checkpoint: u128,
}

impl Audit {
    pub fn prepare(&mut self, ctx: &Context, b: &mut Browser, s: &mut Shared) {
        if self.start.is_some() || std::env::var_os("XG_ASSETS_CAPTURE").is_none() {
            return;
        }
        if let Ok(lang) = std::env::var("XG_ASSETS_LANG") {
            s.prefs.en = lang == "en";
        }
        if let Ok(scale) = std::env::var("XG_ASSETS_DPI")
            && let Ok(v) = scale.parse::<f32>()
        {
            ctx.set_pixels_per_point(v);
        }
        if s.imports.busy() || b.data.page.items.is_empty() {
            return;
        }
        self.view = std::env::var("XG_ASSETS_VIEW").unwrap_or_default();
        let (mode, kind) = self.view.split_once('-').unwrap_or((&self.view, ""));
        let kind = if mode == "keys" { "" } else { kind };
        let Some(a) = b
            .data
            .page
            .items
            .iter()
            .find(|a| kind.is_empty() || a.kind == kind || a.ext == kind)
        else {
            return;
        };
        self.target = Some(a.id);
        self.start = Some(Instant::now());
        if !matches!(
            mode,
            "" | "hover" | "hoverlist" | "marquee" | "leave" | "keys" | "select" | "overview"
        ) {
            b.selection.push(a.id);
            b.anchor = Some(a.id);
        }
        match mode {
            "ai" => b.ai_open = true,
            "share" => b.open_access(),
            "about" => b.about_open = true,
            "player" => b.set_preview(true),
            "windows" => {
                s.open = Some(b.q.clone());
                s.open_asset = self.target;
            }
            "keys" if self.view == "keys-list" => b.view = Arrangement::List,
            "keys" if self.view == "keys-wall" => b.view = Arrangement::Masonry,
            "keys" if self.view == "keys-fit" => b.view = Arrangement::Justified,
            "draft" => b.editor.demo_draft(&b.selection, a),
            "compare" if b.data.page.items.len() > 1 => {
                b.selection.push(b.data.page.items[1].id);
                b.compare_pair();
            }
            "list" | "hoverlist" => b.view = Arrangement::List,
            "marquee" => {
                s.prefs.hover_off = true;
            }
            "guard" => {
                b.editor.demo_draft(&b.selection, a);
                b.about_open = true;
            }
            "review" | "model" => {
                b.ai_open = true;
            }
            "wall" => b.view = Arrangement::Masonry,
            "fit" => b.view = Arrangement::Justified,
            "en" => {
                s.prefs.en = true;
                b.view = Arrangement::List;
            }
            _ => {}
        }
    }
    pub fn input(&mut self, ctx: &Context, raw: &mut RawInput, b: &Browser) {
        let Some(start) = self.start else {
            return;
        };
        let elapsed = start.elapsed().as_millis();
        if !matches!(
            self.view.split('-').next(),
            Some(
                "hover"
                    | "hoverlist"
                    | "leave"
                    | "keys"
                    | "select"
                    | "guard"
                    | "marquee"
                    | "review"
                    | "model"
            )
        ) {
            return;
        }
        // Keep development traces deterministic even if another window moved the cursor.
        raw.events.retain(|e| {
            !matches!(
                e,
                Event::PointerMoved(_)
                    | Event::PointerButton { .. }
                    | Event::PointerGone
                    | Event::MouseMoved(_)
                    | Event::MouseWheel { .. }
                    | Event::Key { .. }
            )
        });
        raw.focused = true;
        ctx.request_repaint_after(Duration::from_millis(20));
        if self.view.starts_with("hover") || self.view.starts_with("leave") {
            if let Some((_, rect)) = b.grid.zones.iter().find(|(id, _)| Some(*id) == self.target) {
                let x = if elapsed < 1900 { 0.22 } else { 0.75 };
                if elapsed >= 2700 && self.view.starts_with("leave") {
                    raw.events.push(Event::PointerGone);
                } else {
                    raw.events.push(Event::PointerMoved(Pos2::new(
                        rect.left() + rect.width() * x,
                        rect.center().y,
                    )));
                }
            }
        } else if elapsed >= 250 * (self.phase + 1) as u128 {
            if self.view == "guard" {
                if self.phase == 4 {
                    let modifiers = Modifiers {
                        ctrl: true,
                        command: true,
                        ..Default::default()
                    };
                    for pressed in [true, false] {
                        raw.events.push(Event::Key {
                            key: Key::S,
                            physical_key: Some(Key::S),
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
            } else if matches!(self.view.as_str(), "marquee" | "review" | "model") {
                let mut pos = if self.view == "marquee" {
                    let Some((_, first)) = b.grid.cells.first() else {
                        return;
                    };
                    if self.phase < 2 {
                        first.right_center() + egui::vec2(3.5, 0.)
                    } else {
                        b.grid
                            .cells
                            .get(b.columns + 2)
                            .map_or(first.center(), |(_, r)| r.center())
                    }
                } else if self.view == "model" {
                    Pos2::new(414., 224.)
                } else {
                    Pos2::new(638., 359.)
                };
                if self.view == "marquee" && self.phase == 2 {
                    pos.x -= 60.;
                }
                raw.events.push(Event::PointerMoved(pos));
                if self.phase == 1 || self.phase == if self.view == "marquee" { 4 } else { 2 } {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: self.phase == 1,
                        modifiers: Modifiers::default(),
                    });
                }
            } else if self.phase <= 2 {
                let Some((_, rect)) = b.grid.cells.iter().find(|(id, _)| Some(*id) == self.target)
                else {
                    return;
                };
                let pos = rect.center();
                raw.events.push(Event::PointerMoved(pos));
                if self.phase != 0 {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: self.phase == 1,
                        modifiers: Modifiers::default(),
                    });
                }
            } else if self.view.starts_with("keys") {
                let sequence = if self.view == "keys-text" {
                    &[
                        (Key::F, false),
                        (Key::ArrowDown, false),
                        (Key::Space, false),
                        (Key::ArrowRight, false),
                        (Key::Escape, false),
                        (Key::ArrowDown, false),
                    ][..]
                } else if self.view == "keys-media" {
                    &[(Key::Space, false)][..]
                } else {
                    &[
                        (Key::ArrowDown, false),
                        (Key::ArrowRight, true),
                        (Key::ArrowUp, false),
                        (Key::End, false),
                        (Key::Space, false),
                        (Key::Escape, false),
                        (Key::Home, false),
                    ][..]
                };
                if let Some((key, shift)) = sequence.get(self.phase - 3) {
                    let modifiers = Modifiers {
                        command: *key == Key::F,
                        ctrl: *key == Key::F,
                        shift: *shift,
                        ..Default::default()
                    };
                    raw.modifiers = modifiers;
                    for pressed in [true, false] {
                        raw.events.push(Event::Key {
                            key: *key,
                            physical_key: Some(*key),
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
            }
            self.phase += 1;
        }
    }
    pub fn inspect(&mut self, ctx: &Context, b: &Browser) {
        let Some(start) = self.start else {
            return;
        };
        let elapsed = start.elapsed().as_millis();
        if self
            .samples
            .last()
            .is_some_and(|v| v["phase"] == self.phase)
            && elapsed < self.checkpoint + 130
        {
            return;
        }
        self.checkpoint = elapsed;
        let r = ctx.available_rect();
        self.samples.push(serde_json::json!({"t":elapsed,"phase":self.phase,"cols":b.columns,"selection":b.selection,"sample":b.grid.sample,
            "dirty":b.dirty(),"modal":b.modal_open(),"offset":b.grid.offset,"typing":b.text_was_active,"preview":b.preview,"central":[r.left(),r.top(),r.width(),r.height()],"scale":ctx.pixels_per_point(),
            "items":b.grid.cells.iter().map(|(id,_)|*id).collect::<Vec<_>>()
        }));
    }
    pub fn write(&self, path: &Path) {
        fs::write(path, serde_json::to_vec_pretty(&self.samples).unwrap()).unwrap();
    }
}
