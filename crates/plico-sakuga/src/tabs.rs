//! Streak navigation with a spring-driven selection indicator.

use std::{f64::consts::FRAC_PI_2, time::Duration};

use plico::{
    Animated, SpringOptions,
    drawing::{Drawing, Point, Rect, RoundedRect},
};
use plico_tree::prelude::*;

use super::{
    ACCENT, BLUSH, INK, PAPER,
    effects::{line, puff, ticks},
};

const STEP: f32 = 86.;
const HEIGHT: f32 = 36.;

#[derive(Clone, Copy, PartialEq)]
struct Streak {
    selected: usize,
    slide: Animated,
    launch: Option<(Duration, f64)>,
}

impl Streak {
    fn x(self, frame: CanvasFrame) -> f64 {
        let tab = if frame.reduce_motion {
            self.slide.target()
        } else {
            self.slide.value(frame.now)
        };
        tab * f64::from(STEP)
    }
}

/// Controlled navigation. The caller owns selection, including back navigation.
pub fn streak_tabs(
    ui: &mut Ui<'_>,
    items: &[(&str, &plico::SvgAsset)],
    selected: usize,
) -> Option<usize> {
    if selected >= items.len() {
        return None;
    }
    let width = STEP * items.len() as f32;
    ui.local(
        || Streak {
            selected,
            slide: Animated::new(selected as f64),
            launch: None,
        },
        |streak, ui| {
            let reduced = ui.display_preferences().reduce_motion;
            streak.slide.set_reduced(reduced);
            if reduced {
                streak.launch = None;
            }
            if selected != streak.selected {
                let now = ui.now();
                let options = SpringOptions {
                    stiffness: 320.,
                    damping: 23.,
                    ..Default::default()
                };
                streak
                    .slide
                    .retarget_spring(now, selected as f64, options.physics());
                streak.launch =
                    (!reduced).then(|| (now, (selected as f64 - streak.selected as f64).signum()));
                streak.selected = selected;
            }
            let mut clicked = None;
            row()
                .size(width, HEIGHT)
                .radius(10.)
                .background(BLUSH)
                .show(ui, |ui| {
                    canvas(*streak, paint_track)
                        .size(width, HEIGHT)
                        .absolute(0., 0.)
                        .show(ui);
                    for (index, &(label, glyph)) in items.iter().enumerate() {
                        if button_base(label)
                            .key(index)
                            .size(STEP, HEIGHT)
                            .radius(10.)
                            .selected(index == selected)
                            .focus_ring_color(ACCENT)
                            .center()
                            .show_children(ui, |ui| {
                                row().gap(5.).align(Align::Center).show(ui, |ui| {
                                    icon(glyph).size(16., 16.).color(INK).show(ui);
                                    text(label)
                                        .font_size(14.)
                                        .weight(700)
                                        .color(INK)
                                        .semantic_hidden()
                                        .show(ui);
                                });
                            })
                            .clicked()
                        {
                            clicked = Some(index);
                        }
                    }
                    canvas(*streak, paint_streak)
                        .size(width, HEIGHT)
                        .absolute(0., 0.)
                        .show(ui);
                });
            clicked
        },
    )
}

fn paint_track(streak: &Streak, frame: CanvasFrame, drawing: &mut Drawing) -> bool {
    let active = !frame.reduce_motion && streak.slide.active(frame.now);
    let stretch = if active {
        (streak.slide.velocity_at(frame.now).abs() * 2.8).min(18.)
    } else {
        0.
    };
    let x = streak.x(frame) - stretch * 0.5;
    panel(
        drawing,
        Rect::new(x, 0., x + f64::from(STEP) + stretch, f64::from(HEIGHT)),
        11.,
        2.,
        PAPER,
    );
    active
}

fn panel(drawing: &mut Drawing, rect: Rect, radius: f64, border: f64, background: Color) {
    drawing.fill_rounded_rect(RoundedRect::from_rect(rect, radius), background);
    drawing.stroke_rounded_rect_with_opacity(
        RoundedRect::from_rect(
            rect.inflate(-border * 0.5, -border * 0.5),
            radius - border * 0.5,
        ),
        INK,
        1.,
        border,
    );
}

fn paint_streak(streak: &Streak, frame: CanvasFrame, drawing: &mut Drawing) -> bool {
    let Some((start, tail)) = streak.launch.filter(|_| !frame.reduce_motion) else {
        return false;
    };
    let time = frame.now.saturating_sub(start).as_secs_f64();
    if time >= 0.88 {
        return false;
    }
    let center = Point::new(f64::from(STEP) * (0.5 + streak.selected as f64), 6.);
    ticks(drawing, center, time - 0.23, -FRAC_PI_2);
    let life = (time - 0.16) / 0.72;
    if (0. ..1.).contains(&life) {
        puff(
            drawing,
            Point::new(center.x - 40. * tail, 25.),
            10.,
            life,
            1,
        );
    }
    let x = streak.x(frame) + if tail > 0. { 0. } else { f64::from(STEP) };
    for i in 0..3 {
        let y = 9. + f64::from(i) * 9.;
        line(
            drawing,
            Point::new(x, y),
            Point::new(x - 22. * tail, y),
            ACCENT,
            (0.34 - time).max(0.) * 4.,
        );
    }
    true
}
