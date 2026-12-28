use super::{
    ACCENT, INK, PAPER, PINK,
    effects::{ease_out, line, puff},
};
use plico::drawing::Point;
use plico_tree::prelude::*;
use std::time::Duration;

/// A single replaceable success notice. Mount once under the window root.
#[derive(Default)]
pub struct StreakToast {
    message: String,
    born: Option<Duration>,
}

impl StreakToast {
    pub fn notify(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.born = None;
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if self.message.is_empty() {
            return;
        }
        let now = ui.now();
        let born = *self.born.get_or_insert_with(|| {
            ui.announce(&self.message);
            now
        });
        let age = now.saturating_sub(born).as_secs_f64();
        let calm = ui.display_preferences().reduce_motion;
        if age >= 2.89 || (calm && age >= 2.6) {
            self.message.clear();
            return;
        }
        let x = if calm {
            0.
        } else {
            -235. * (age * 24.).cos() * (-age * 16.).exp()
        };
        let shrink = (1. - ease_out((age - 2.6) / 0.29)) as f32;
        if !calm && (age < 0.75 || age >= 2.6) {
            ui.request_animation_frame();
        } else {
            ui.request_rebuild_at(born + Duration::from_millis(2600));
        }
        let [w, h] = ui.viewport_size();
        row()
            .absolute((w - 218.) / 2., h - 96.)
            .translate(x as f32, 0.)
            .size(218., 44.)
            .radius(12.)
            .background(PAPER)
            .border(2., INK)
            .padding_x(12.)
            .gap(8.)
            .align(Align::Center)
            .scale(shrink)
            .opacity(shrink)
            .show(ui, |ui| {
                if !calm && age < 0.75 {
                    canvas(age, |&t, _, art| {
                        if t < 0.31 {
                            for i in 0..5 {
                                let y = 7. + f64::from(i) * 7.;
                                line(
                                    art,
                                    Point::new(-34., y),
                                    Point::new(0., y),
                                    ACCENT,
                                    (0.31 - t) * 6.,
                                );
                            }
                        }
                        if (0.12..0.72).contains(&t) {
                            for (i, x) in [0., 218.].into_iter().enumerate() {
                                puff(art, Point::new(x, 42.), 10., (t - 0.12) / 0.6, i);
                            }
                        }
                        false
                    })
                    .absolute(0., 0.)
                    .size(218., 44.)
                    .show(ui);
                }
                text("✓").font_size(18.).weight(800).color(PINK).show(ui);
                text(&self.message)
                    .font_size(14.)
                    .weight(700)
                    .grow(1.)
                    .ellipsis(true)
                    .color(INK)
                    .show(ui);
            });
    }
}
