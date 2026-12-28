use super::{
    ACCENT, BLUSH, INK, PAPER,
    effects::{age, burst, shards},
};
use plico::drawing::Point;
use plico_tree::prelude::*;
use std::time::Duration;

/// Primary action with a spring press and an ink burst on activation.
pub fn impact_button(
    ui: &mut Ui<'_>,
    label: &str,
    glyph: &plico::SvgAsset,
    width: f32,
    disabled: bool,
) -> bool {
    ui.local(
        || None::<Duration>,
        |hit, ui| {
            let elapsed = age(ui, *hit, 0.65);
            let calm = ui.display_preferences().reduce_motion;
            let response = button_base(label)
                .size(width, 36.)
                .disabled(disabled)
                .radius(9.)
                .track_press()
                .center()
                .show_children(ui, |ui| {
                    let pressed = !calm && ui.current_pressed();
                    let scale = ui.animate_to(
                        if pressed { 0.82 } else { 1. },
                        Animation {
                            spring: SpringOptions {
                                stiffness: 520.,
                                damping: 15.,
                                ..Default::default()
                            },
                            ..Animation::SMOOTH
                        },
                    );
                    if let Some(t) = elapsed {
                        canvas((width, t), |&(width, t), _, art| {
                            let center = Point::new(f64::from(width) * 0.5, 18.);
                            burst(art, center, 42., t);
                            shards(art, center, t);
                            false
                        })
                        .absolute(0., 0.)
                        .size(width, 36.)
                        .show(ui);
                    }
                    let impact = elapsed.is_some_and(|t| t < 0.19);
                    box_()
                        .absolute(2., 3.)
                        .size(width - 2., 33.)
                        .background(if disabled { BLUSH } else { INK })
                        .radius(9.)
                        .show(ui);
                    row()
                        .size(width - 2., 33.)
                        .translate(0., if pressed { 1. } else { -1.5 })
                        .scale(scale)
                        .background(if disabled {
                            Color::Control
                        } else if impact {
                            INK
                        } else {
                            ACCENT
                        })
                        .border(1.6, if disabled { Color::Border } else { INK })
                        .radius(9.)
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .gap(5.)
                        .show(ui, |ui| {
                            let color = if disabled { Color::Muted } else { PAPER };
                            icon(glyph).size(16., 16.).color(color).show(ui);
                            text(label)
                                .font_size(14.)
                                .weight(700)
                                .color(color)
                                .semantic_hidden()
                                .show(ui);
                        });
                });
            if response.clicked() {
                *hit = Some(ui.now());
                ui.request_rebuild();
            }
            response.clicked()
        },
    )
}
