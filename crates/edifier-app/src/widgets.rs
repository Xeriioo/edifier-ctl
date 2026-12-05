//! Layout building blocks shared by the window's sections.

use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const ENTER: Duration = Duration::from_millis(180);

/// Section label above a control.
pub fn label(text: &'static str, cx: &App) -> Div {
    div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child(text)
}

/// A titled list of rows separated by hairlines.
pub fn group(title: Option<&'static str>, rows: Vec<AnyElement>, cx: &App) -> Div {
    let theme = cx.theme();
    let list = v_flex().rounded(theme.radius_lg).border_1().border_color(theme.border).children(
        rows.into_iter()
            .enumerate()
            .map(|(i, row)| div().when(i > 0, |el| el.border_t_1().border_color(theme.border)).child(row)),
    );
    v_flex().gap_2().when_some(title, |el, t| el.child(label(t, cx))).child(list)
}

pub fn row(title: &'static str, description: Option<&'static str>, control: impl IntoElement, cx: &App) -> AnyElement {
    row_owned(title, description.map_or_else(String::new, str::to_owned), control, cx)
}

pub fn row_owned(title: &'static str, description: String, control: impl IntoElement, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .px_4()
        .py_3()
        .gap_4()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_sm().child(title))
                .when(!description.is_empty(), |el| el.child(div().text_xs().text_color(muted).child(description))),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// Fades and lifts content in when it first appears (a page, a notice).
pub fn enter(element: impl IntoElement + 'static, id: SharedString, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    div()
        .relative()
        .child(element)
        .with_animation(id, Animation::new(ENTER).with_easing(ease_out_quint()), |el, delta| {
            el.opacity(delta).top(px(6. * (1. - delta)))
        })
        .into_any_element()
}

pub fn round(value: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation)] // slider values are tiny
    let rounded = value.round() as i32;
    rounded
}

pub fn saturate_i8(value: i32) -> i8 {
    i8::try_from(value.clamp(i32::from(i8::MIN), i32::from(i8::MAX))).unwrap_or_default()
}
