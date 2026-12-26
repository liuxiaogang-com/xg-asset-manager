use eframe::egui::*;
use egui_phosphor::regular as ic;

pub const ICON_WIDTH: f32 = 29.;
pub const CANVAS: Color32 = Color32::from_rgb(24, 25, 27);
pub const PANE: Color32 = Color32::from_rgb(32, 33, 36);
pub const BAR: Color32 = Color32::from_rgb(37, 38, 41);
pub const WELL: Color32 = Color32::from_rgb(23, 24, 26);
pub const FIELD: Color32 = Color32::from_rgb(50, 52, 56);
pub const FG: Color32 = Color32::from_rgb(230, 231, 236);
pub const SUB: Color32 = Color32::from_rgb(165, 170, 180);
pub const ACC: Color32 = Color32::from_rgb(130, 184, 255);
pub const ACTIVE: Color32 = Color32::from_rgb(47, 64, 85);
pub const BAD: Color32 = Color32::from_rgb(255, 126, 126);
pub const OK: Color32 = Color32::from_rgb(117, 215, 172);
pub const KINDS: [&str; 8] = [
    "", "image", "video", "audio", "font", "document", "archive", "other",
];

pub fn tr<'a>(en: bool, zh: &'a str, english: &'a str) -> &'a str {
    if en { english } else { zh }
}
pub fn kind(en: bool, k: &str) -> &'static str {
    let names = if en {
        [
            "All",
            "Images",
            "Video",
            "Audio",
            "Fonts",
            "Documents",
            "Archives",
            "Other",
        ]
    } else {
        [
            "全部",
            "图片",
            "视频",
            "音频",
            "字体",
            "文档",
            "压缩包",
            "其他",
        ]
    };
    names[KINDS.iter().position(|s| *s == k).unwrap_or(7)]
}
pub fn glyph(k: &str) -> &'static str {
    match k {
        "image" => ic::IMAGE,
        "video" => ic::FILM_STRIP,
        "audio" => ic::WAVEFORM,
        "font" => ic::TEXT_T,
        "document" => ic::FILE_TEXT,
        "archive" => ic::FILE_ZIP,
        _ => ic::FILE,
    }
}
pub fn size(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024. {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.;
    }
    format!("{v:.1} TB")
}
pub fn clock(n: f64) -> String {
    let n = n.round() as u64;
    format!("{:02}:{:02}", n / 60, n % 60)
}
pub fn fit(rect: Rect, size: Vec2) -> Rect {
    Rect::from_center_size(
        rect.center(),
        size * (rect.width() / size.x).min(rect.height() / size.y),
    )
}
pub fn draw_texture(ui: &Ui, t: &TextureHandle, rect: Rect, r: u8) {
    Image::new(t).corner_radius(r).paint_at(ui, rect);
}
pub fn icon(ui: &mut Ui, s: &str, title: &str, on: bool) -> Response {
    let old_padding = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = vec2(5., 3.);
    let response = ui
        .add(
            Button::new(RichText::new(s).size(18.).color(if on { ACC } else { FG }))
                .selected(on)
                .min_size(vec2(ICON_WIDTH, 27.))
                .frame_when_inactive(on),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(title);
    ui.spacing_mut().button_padding = old_padding;
    response
}
pub fn primary(title: impl Into<String>) -> Button<'static> {
    Button::new(
        RichText::new(title.into())
            .color(Color32::from_rgb(17, 34, 53))
            .strong(),
    )
    .fill(ACC)
    .min_size(vec2(0., 28.))
}
pub fn section(ui: &mut Ui, s: &str) {
    ui.add_space(11.);
    ui.label(RichText::new(s).color(SUB).size(12.).strong());
    ui.add_space(2.);
}
pub fn bg(color: Color32, x: i8, y: i8) -> Frame {
    Frame::NONE
        .fill(color)
        .inner_margin(Margin::symmetric(x, y))
}
pub fn line(ui: &mut Ui) {
    ui.add_space(5.);
    ui.separator();
    ui.add_space(5.);
}
pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    for path in [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("CJK".into(), FontData::from_owned(bytes).into());
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .get_mut(&family)
                    .unwrap()
                    .push("CJK".to_string());
            }
            break;
        }
    }
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
        fonts
            .font_data
            .insert("Segoe".into(), FontData::from_owned(bytes).into());
        let order = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
        order.insert(0, "Segoe".into());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    let mut v = Visuals::dark();
    v.panel_fill = PANE;
    v.window_fill = BAR;
    v.window_stroke = Stroke::NONE;
    v.extreme_bg_color = WELL;
    v.faint_bg_color = BAR;
    v.code_bg_color = FIELD;
    v.text_edit_bg_color = Some(Color32::from_rgb(24, 25, 28));
    v.override_text_color = Some(FG);
    v.selection.bg_fill = Color32::from_rgb(52, 73, 99);
    v.selection.stroke = Stroke::new(1_f32, ACC);
    v.hyperlink_color = ACC;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, Color32::from_white_alpha(16));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, FG);
    v.widgets.inactive.weak_bg_fill = FIELD;
    v.widgets.inactive.bg_fill = FIELD;
    v.widgets.hovered.bg_fill = Color32::from_rgb(62, 65, 71);
    v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
    v.widgets.open.weak_bg_fill = ACTIVE;
    v.widgets.open.bg_fill = ACTIVE;
    v.widgets.active.bg_fill = ACTIVE;
    v.widgets.active.weak_bg_fill = ACTIVE;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = 5.into();
        w.expansion = 0.;
    }
    v.interact_cursor = Some(CursorIcon::PointingHand);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.animation_time = 0.13;
        s.spacing.item_spacing = vec2(6., 5.);
        s.spacing.button_padding = vec2(8., 4.);
        s.spacing.interact_size.y = 26.;
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.window_margin = Margin::same(15);
        s.spacing.scroll = style::ScrollStyle::thin();
        for ty in [TextStyle::Body, TextStyle::Button] {
            s.text_styles.insert(ty, FontId::proportional(14.));
        }
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(12.));
        s.text_styles
            .insert(TextStyle::Heading, FontId::proportional(19.));
    });
}
