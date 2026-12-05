//! Volume, the primary task, and the source right under it.

use edifier_core::i18n::tr;
use edifier_core::proto::model::{Input, Volume};
use edifier_core::{Change, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::*;

use super::SpeakerWindow;
use crate::widgets::label;

impl SpeakerWindow {
    pub(super) fn render_volume(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let enabled = self.connected();
        let value: SharedString = self.snapshot.speaker.volume.map_or("–".into(), |v| v.get().to_string().into());
        let step = |id: &'static str, icon: IconName, tip: &'static str, delta: i8| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip(tip)
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _, window, cx| this.apply(Change::VolumeBy(delta), window, cx)))
        };
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_end()
                    .child(
                        h_flex().items_baseline().gap_1().child(div().text_3xl().font_semibold().child(value)).child(
                            div().text_sm().text_color(theme.muted_foreground).child(format!("/ {}", Volume::MAX)),
                        ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(step("volume-down", IconName::Minus, tr("Baisser le volume", "Volume down"), -1))
                            .child(step("volume-up", IconName::Plus, tr("Monter le volume", "Volume up"), 1)),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .text_color(theme.muted_foreground)
                    .child(Icon::new(IconName::Volume1).size_4())
                    .child(Slider::new(&self.volume).flex_1().disabled(!enabled))
                    .child(Icon::new(IconName::Volume2).size_4()),
            )
    }

    pub(super) fn render_source(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.snapshot.speaker.input;
        v_flex().gap_2().child(label("Source", cx)).child(
            ButtonGroup::new("input")
                .outline()
                .small()
                .w_full()
                .disabled(!self.connected())
                .children(Input::ALL.map(|i| {
                    Button::new(SharedString::from(format!("input-{}", i.to_byte())))
                        .flex_1()
                        .icon(input_icon(i))
                        .label(text::input(i))
                        .selected(current == Some(i))
                }))
                .on_click(cx.listener(|this, selected: &Vec<usize>, window, cx| {
                    if let Some(i) = selected.first().and_then(|i| Input::ALL.get(*i)) {
                        this.apply(Change::Input(*i), window, cx);
                    }
                })),
        )
    }
}

fn input_icon(input: Input) -> IconName {
    match input {
        Input::Bluetooth => IconName::Bluetooth,
        Input::Usb => IconName::UsbCPort,
        Input::Hdmi => IconName::Tv,
        Input::Optical => IconName::CircleDot,
        Input::Aux => IconName::Cable,
    }
}
