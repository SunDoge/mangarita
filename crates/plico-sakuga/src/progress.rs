use super::{
    ACCENT, INK, PAPER,
    effects::{age, line, puff},
};
use plico::drawing::Point;
use plico_tree::prelude::*;

/// Progress by completed units. Animate only when the value changes.
pub fn storm_progress(ui: &mut Ui<'_>, label: &str, completed: usize, total: usize) {
    if total == 0 {
        return;
    }
    let value = completed.min(total) as f32 / total as f32;
    ui.local(
        || (completed, None),
        |state, ui| {
            if state.0 != completed {
                *state = (completed, Some(ui.now()));
            }
            let time = age(ui, state.1, 0.48);
            column().size(220., 20.).center().show(ui, |ui| {
                column()
                    .width_full()
                    .radius(7.)
                    .background(PAPER)
                    .border(2., INK)
                    .show(ui, |ui| {
                        progress_bar(
                            ui,
                            label,
                            value,
                            ProgressOptions {
                                fill: ACCENT,
                                track: PAPER,
                                ..Default::default()
                            },
                        );
                    });
                if let Some(time) = time {
                    canvas((value, time), |&(value, time), _, art| {
                        let tip = 2. + 216. * f64::from(value);
                        let life = time / 0.48;
                        puff(art, Point::new(tip, 9.), 8., life, 0);
                        puff(art, Point::new(tip - 9., 6.), 6., life, 2);
                        for i in 0..3 {
                            let y = 4. + f64::from(i) * 5.;
                            line(
                                art,
                                Point::new(tip - 14., y),
                                Point::new(tip - 38., y),
                                ACCENT,
                                1.5 * (1. - life),
                            );
                        }
                        false
                    })
                    .absolute(0., 0.)
                    .size(220., 20.)
                    .show(ui);
                }
            });
        },
    );
}
