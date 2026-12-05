//! The tr("Son", "Sound") tab: preset, equaliser, Sub Out.

use edifier_core::i18n::{Lang, lang, tr};
use edifier_core::proto::caps::Capabilities;
use edifier_core::proto::model::{EQ_BANDS_HZ, EqGain, Preset, SubOut};
use edifier_core::{Change, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::*;

use super::{SpeakerWindow, TOUCH_GRACE, segmented};
use crate::eq_curve::{self, BANDS, COLUMN_WIDTH};
use crate::widgets::{group, label, row};

impl SpeakerWindow {
    pub(super) fn render_sound(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.snapshot.speaker;
        let enabled = self.connected();
        let preset = s.preset;
        let sub_out = s.sub_out;
        let presets = v_flex().gap_2().child(label(tr("Préréglage", "Preset"), cx)).child(
            ButtonGroup::new("preset")
                .outline()
                .small()
                .w_full()
                .disabled(!enabled)
                .children(
                    Preset::ALL.map(|p| Button::new(p.label()).flex_1().label(p.label()).selected(preset == Some(p))),
                )
                .on_click(cx.listener(|this, selected: &Vec<usize>, window, cx| {
                    if let Some(p) = selected.first().and_then(|i| Preset::ALL.get(*i)) {
                        this.apply(Change::Preset(*p), window, cx);
                    }
                })),
        );

        let mut page = v_flex().gap_5().child(presets);
        if self.has(|c| c.eq_profile().is_some()) {
            page = page.child(self.render_eq(window, cx));
        }
        if self.has(Capabilities::sub_out) {
            let levels = SubOut::ALL.map(|l| (l, text::sub_out(l)));
            let control = segmented("sub", &levels, sub_out, enabled, cx, |l| Change::SubOut(*l));
            page = page.child(group(
                None,
                vec![row(
                    tr("Caisson de basses", "Subwoofer"),
                    Some(tr("Niveau envoyé sur la sortie SUB OUT", "Level sent to the SUB OUT jack")),
                    control,
                    cx,
                )],
                cx,
            ));
        }
        page
    }

    pub(super) fn render_eq(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.connected();
        let custom = self.snapshot.speaker.preset == Some(Preset::Custom);
        let values: [f32; BANDS] = std::array::from_fn(|i| self.eq[i].read(cx).value().start());
        let dragging = self.eq_touched.is_some_and(|t| t.elapsed() < TOUCH_GRACE);
        let (drawn, running) = self.curve.sample(values, Self::animate(cx) && !dragging);
        if running {
            window.request_animation_frame();
        }

        let theme = cx.theme();
        let (line, axis) = if custom { (theme.primary, theme.border) } else { (theme.muted_foreground, theme.border) };
        let fill = line.opacity(0.18);
        let flat = values.iter().all(|v| v.abs() < f32::EPSILON);
        let status = if custom {
            tr("Actif", "Active")
        } else {
            tr("Inactif : modifier une bande passe en Custom", "Inactive: changing a band switches to Custom")
        };

        let faders = h_flex().justify_between().children(EQ_BANDS_HZ.iter().zip(&self.eq).zip(values).map(
            |((hz, slider), value)| {
                v_flex()
                    .w(px(COLUMN_WIDTH))
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().font_medium().child(format_db(value)))
                    .child(Slider::new(slider).vertical().h(px(112.)).disabled(!enabled))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(band_label(*hz)))
            },
        ));

        v_flex()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        v_flex()
                            .child(div().text_sm().font_medium().child(tr("Égaliseur", "Equaliser")))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(status)),
                    )
                    .child(
                        Button::new("eq-flat")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCcw)
                            .label(tr("Remettre à zéro", "Reset"))
                            .disabled(!enabled || flat)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.eq_touched = None;
                                this.apply(Change::EqBands([EqGain::FLAT; BANDS]), window, cx);
                            })),
                    ),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| eq_curve::paint(bounds, drawn, line, fill, axis, window),
                )
                .h(px(72.))
                .w_full(),
            )
            .child(faders)
    }
}

fn format_db(db: f32) -> SharedString {
    if db.abs() < 0.25 {
        "0".into()
    } else {
        let text = format!("{db:+.1}");
        // French writes the decimal separator as a comma.
        if lang() == Lang::French { text.replace('.', ",").into() } else { text.into() }
    }
}

fn band_label(hz: u16) -> SharedString {
    if hz >= 1000 { format!("{}k", hz / 1000).into() } else { hz.to_string().into() }
}
