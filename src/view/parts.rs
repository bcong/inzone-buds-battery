//! 색, 단추, 버즈 그림처럼 여러 화면이 함께 쓰는 것

use super::icons::icon;
use crate::app::Color;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Palette {
    pub back: u32,
    /// 카드와 패널
    pub card: u32,
    /// 카드 안에서 항목을 묶는 상자
    pub inset: u32,
    /// 고른 카드, 마우스를 올린 단추
    pub raised: u32,
    pub line: u32,
    /// 색 점의 테두리처럼 또렷해야 하는 선
    pub edge: u32,
    pub track: u32,
    pub text: u32,
    pub muted: u32,
    /// 버즈 색을 따르는 포인트 색과 그 위의 글자
    pub accent: u32,
    pub on_accent: u32,
    pub low: u32,
    pub empty: u32,
    pub charging: u32,
}

pub const LIGHT: Palette = Palette {
    back: 0xEFEDE5,
    card: 0xFFFFFF,
    inset: 0xF7F5EF,
    raised: 0xE9E6DC,
    line: 0xE0DDD3,
    edge: 0x8A8880,
    track: 0xDAD7CB,
    text: 0x1A1918,
    muted: 0x5F5E58,
    accent: 0x1A1918,
    on_accent: 0xFFFFFF,
    low: 0xB86E00,
    empty: 0xD03030,
    charging: 0x17864B,
};

pub const DARK: Palette = Palette {
    back: 0x161615,
    card: 0x232321,
    inset: 0x2F2F2C,
    raised: 0x3E3E3A,
    line: 0x393834,
    edge: 0x8F8D85,
    track: 0x55534E,
    text: 0xFAF9F5,
    muted: 0xC2C0B6,
    accent: 0xFAF9F5,
    on_accent: 0x1A1918,
    low: 0xF5B041,
    empty: 0xFF7A72,
    charging: 0x5DD394,
};

impl Palette {
    /// 포인트 색을 버즈 색으로 바꾼다. 배경에 묻히는 색(어두운 화면의 블랙 등)이면 글자색을 쓴다.
    pub fn tinted(&self, color: Option<Color>) -> Self {
        let [light, middle, shade] = match color {
            Some(color) if color.id != Color::UNKNOWN => color.shades,
            _ => [self.text; 3],
        };
        let seen = |c: &u32| contrast(*c, self.inset) >= 3.;
        let accent = [middle, light, shade].into_iter().find(seen);
        let accent = accent.unwrap_or(self.text);
        let (dark, white) = (0x0B0B0A, 0xFFFFFF);
        let on_accent = if contrast(dark, accent) >= contrast(white, accent) {
            dark
        } else {
            white
        };
        Self {
            accent,
            on_accent,
            ..*self
        }
    }
}

/// WCAG 명암비
fn contrast(a: u32, b: u32) -> f32 {
    let light = |color: u32| {
        let part = |shift: u32| {
            let c = ((color >> shift) & 0xFF) as f32 / 255.;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// 고른 상태이거나 주된 동작. 버즈 색으로 채운다.
    Primary,
    Outline,
    Ghost,
}

/// `occlude`: 이 자리는 창 끌기 대신 클릭을 받는다.
pub fn button(
    id: impl Into<ElementId>,
    label: impl IntoElement,
    look: Look,
    colors: &Palette,
) -> Stateful<Div> {
    let (back, text, edge) = match look {
        Look::Primary => (Some(colors.accent), colors.on_accent, Some(colors.accent)),
        Look::Outline => (None, colors.text, Some(colors.line)),
        Look::Ghost => (None, colors.muted, None),
    };
    let hover = if look == Look::Primary {
        colors.accent
    } else {
        colors.raised
    };
    let text_hover = if look == Look::Ghost {
        colors.text
    } else {
        text
    };
    let mut made = div()
        .id(id)
        .occlude()
        .flex_none()
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(12.))
        .whitespace_nowrap()
        .border_1()
        .border_color(rgba(0))
        .rounded(px(7.))
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |b| {
            let b = b.bg(rgb(hover)).text_color(rgb(text_hover));
            if look == Look::Primary {
                b.opacity(0.85)
            } else {
                b
            }
        })
        .child(label);
    if let Some(back) = back {
        made = made.bg(rgb(back));
    }
    if let Some(edge) = edge {
        made = made.border_color(rgb(edge));
    }
    made
}

/// 켜고 끄는 스위치. 모양만 그리고 클릭은 부르는 쪽이 붙인다.
pub fn switch(id: impl Into<ElementId>, on: bool, colors: &Palette) -> Stateful<Div> {
    let spring = || SpringAnimation::new(SNAP).to(on);
    let (accent, knob_on, knob_off) = (colors.accent, colors.on_accent, colors.muted);
    div()
        .id(id)
        .occlude()
        .flex_none()
        .relative()
        .w(px(40.))
        .h(px(24.))
        .rounded_full()
        .bg(rgb(colors.track))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(
            div()
                .absolute()
                .size_full()
                .rounded_full()
                .bg(rgb(accent))
                .with_spring("fill", spring(), |fill, on| {
                    fill.opacity(on.interpolate_clamped(0., 1.))
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(2.))
                .size(px(20.))
                .rounded_full()
                .with_spring("knob", spring(), move |knob, on| {
                    let color = if on.interpolate_clamped(0., 1.) > 0.5 {
                        knob_on
                    } else {
                        knob_off
                    };
                    knob.left(px(on.interpolate_clamped(2., 18.)))
                        .bg(rgb(color))
                }),
        )
}

/// 스위치와 탭처럼 눌러서 움직이는 것. 튀지 않고 0.2초쯤에 멈춘다.
pub const SNAP: SpringConfig = SpringConfig {
    stiffness: 700.,
    damping: 50.,
    mass: 1.,
};

/// 나타날 때 살짝 올라오며 진해진다.
pub fn enter<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
) -> AnimationElement<E> {
    let shape = Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint());
    element.with_animation(id, shape, |element, at| {
        element.opacity(at).top(px((1. - at) * 10.))
    })
}

/// 돌아가는 아이콘과 진행 중인 일의 이름
pub fn busy(text: impl IntoElement, side: f32, color: u32, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(spinner(side, color, cx))
        .child(text)
}

pub fn spinner(side: f32, color: u32, cx: &App) -> Svg {
    let drawn = icon("loader", side, color);
    if cx.reduce_motion() {
        return drawn;
    }
    let turn = TimedTransformation::rotation(Duration::from_secs(1), Transformation::default());
    drawn.with_timed_transformation(turn.with_max_fps(20.))
}

/// 아직 모르는 값의 자리. 은은하게 밝아졌다 어두워진다.
pub fn bone(
    id: impl Into<ElementId>,
    width: impl Into<Length>,
    height: f32,
    colors: &Palette,
) -> AnimationElement<Div> {
    let shape = Animation::new(Duration::from_millis(1200))
        .repeat_synced()
        .with_easing(pulsating_between(0.45, 1.))
        .with_max_fps(15.);
    div()
        .flex_none()
        .w(width.into())
        .h(px(height))
        .rounded(px((height / 2.).min(7.)))
        .bg(rgb(colors.track))
        .with_animation(id, shape, |bone, at| bone.opacity(at))
}

/// 나란한 칸 가운데 하나를 고른다. 고른 칸의 바탕이 미끄러지듯 옮겨 간다.
pub fn tabs(
    id: &'static str,
    chosen: usize,
    items: Vec<(&'static str, &'static str, Click)>,
    colors: &Palette,
) -> Stateful<Div> {
    let share = 1. / items.len().max(1) as f32;
    let pill = div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(share))
        .rounded(px(7.))
        .bg(rgb(colors.accent))
        .with_spring(
            "pill",
            SpringAnimation::new(SNAP).to(chosen as f32),
            move |pill, at| pill.left(relative(at * share)),
        );
    let mut inside = div().relative().flex().size_full().child(pill);
    for (i, (picture, name, click)) in items.into_iter().enumerate() {
        let color = if i == chosen {
            colors.on_accent
        } else {
            colors.muted
        };
        let raised = if i == chosen {
            colors.accent
        } else {
            colors.raised
        };
        inside = inside.child(
            div()
                .id(name)
                .relative()
                .occlude()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .text_color(rgb(color))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(move |tab| tab.bg(rgb(raised)))
                .on_click(click)
                .child(labeled(picture, name, color)),
        );
    }
    div()
        .id(id)
        .flex_none()
        .h(px(42.))
        .p(px(4.))
        .rounded(px(10.))
        .bg(rgb(colors.inset))
        .child(inside)
}

pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 여럿을 고르는 네모 칸. 클릭은 감싸는 쪽이 받는다.
pub fn checkbox(on: bool, colors: &Palette) -> Div {
    let drawn = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.))
        .rounded(px(5.))
        .border_1();
    if on {
        drawn
            .border_color(rgb(colors.accent))
            .bg(rgb(colors.accent))
            .child(icon("check", 14., colors.on_accent))
    } else {
        drawn.border_color(rgb(colors.edge))
    }
}

/// 카드와 패널. 배경 밝기로 구분하고, 테두리는 고른 카드에만 색을 준다.
pub fn panel(colors: &Palette) -> Div {
    div()
        .border_1()
        .border_color(rgba(0))
        .rounded(px(10.))
        .bg(rgb(colors.card))
}

/// 항목 앞에 붙는 작은 칸. 버즈 색을 옅게 깐다.
pub fn tile(content: impl IntoElement, colors: &Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(px(8.))
        .bg(rgba((colors.accent << 8) | 0x2E))
        .text_color(rgb(colors.accent))
        .font_weight(FontWeight::SEMIBOLD)
        .child(content)
}

/// 그림만 있는 단추. 이름은 마우스를 올리면 나온다.
pub fn icon_button(
    id: impl Into<ElementId>,
    picture: &'static str,
    name: impl Into<SharedString>,
    look: Look,
    colors: &Palette,
) -> Stateful<Div> {
    let color = if look == Look::Primary {
        colors.on_accent
    } else {
        colors.text
    };
    button(id, icon(picture, 18., color), look, colors)
        .w(px(38.))
        .px(px(0.))
        .justify_center()
        .tooltip(tip(name, colors))
}

/// 마우스를 올리면 나오는 설명
pub fn tip(
    text: impl Into<SharedString>,
    colors: &Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, colors) = (text.into(), *colors);
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| Tip { text, colors }).into()
    }
}

struct Tip {
    text: SharedString,
    colors: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(6.))
            .border_1()
            .border_color(rgb(self.colors.edge))
            .rounded(px(7.))
            .bg(rgb(self.colors.raised))
            .text_color(rgb(self.colors.text))
            .text_size(px(13.))
            .child(self.text.clone())
    }
}

/// 아이콘과 글자가 함께 있는 단추 이름
pub fn labeled(name: &'static str, text: impl IntoElement, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(icon(name, 16., color))
        .child(text)
}

/// 색에 맞춘 버즈 한 쌍. 색을 모르면 속이 빈 선 그림(`line` 색)이다. 사진이 아니라 직접 그린 그림이다.
pub fn buds(color: Color, line: u32) -> Arc<Image> {
    let hex = |c: u32| format!("#{c:06x}");
    let drawing = if color.id == Color::UNKNOWN {
        include_str!("../../assets/buds-outline.svg").replace("#LINE", &hex(line))
    } else {
        let [light, middle, shade] = color.shades.map(hex);
        include_str!("../../assets/buds.svg")
            .replace("#LIGHT", &light)
            .replace("#MIDDLE", &middle)
            .replace("#SHADE", &shade)
    };
    Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.into_bytes()))
}

/// 작업 표시줄 아이콘: 어두운 네모 위에 버즈 색의 한 쌍. RGBA 픽셀과 한 변의 길이를 준다.
pub fn app_icon(color: Color, side: u32, cx: &App) -> Option<(Vec<u8>, u32)> {
    let [light, middle, _] = color.shades.map(|c| format!("#{c:06x}"));
    let drawing = include_str!("../../assets/app.svg")
        .replace("SIDE", &side.to_string())
        .replace("#LIGHT", &light)
        .replace("#MIDDLE", &middle);
    let image = Image::from_bytes(ImageFormat::Svg, drawing.into_bytes());
    let image = image.to_image_data(cx.svg_renderer()).ok()?;
    let mut pixels = image.as_bytes(0)?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some((pixels, image.size(0).width.0.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::COLORS;
    use core::prelude::v1::test;

    #[test]
    fn every_accent_is_readable() {
        for base in [LIGHT, DARK] {
            for color in COLORS {
                let colors = base.tinted(Some(color));
                assert!(
                    contrast(colors.accent, colors.inset) >= 3.,
                    "{}",
                    color.name
                );
                assert!(
                    contrast(colors.on_accent, colors.accent) >= 4.5,
                    "{}",
                    color.name
                );
            }
            assert_eq!(base.tinted(None).accent, base.text);
        }
    }
}
