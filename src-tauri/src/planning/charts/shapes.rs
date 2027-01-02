//! The forms charts are made of. They know sizes and labels, but nothing about money in a plan.

use super::{
    canvas::*,
    words::*,
};
use crate::planning::types::*;

/// A row with its figures in words above and a bar below. This leaves room for long names on a narrow screen.
pub struct Bar {
    pub name: String,
    pub figure: String,
    /// Share of the whole, in its own column
    pub share: String,
    /// Start and end between 0 and 1
    pub from: f64,
    pub to: f64,
    pub color: &'static str,
}

/// Rows of bars on one scale. With a track, the full length has a meaning: all of it is the goal.
pub fn bars(canvas: &mut Canvas, rows: &[Bar], track: bool) {
    const PITCH: f64 = 62.0;
    const THICKNESS: f64 = 14.0;
    let room = RIGHT - MARGIN;
    let shares = rows.iter().map(|row| width(&row.share, NOTE)).fold(0.0, f64::max);
    let figure_end = if shares > 0.0 { RIGHT - shares - 16.0 } else { RIGHT };
    for row in rows {
        let baseline = canvas.y + 20.0;
        let name_room = figure_end - width(&row.figure, VALUE) - 14.0 - MARGIN;
        canvas.text(MARGIN, baseline, &fit(&row.name, LABEL, name_room), LABEL, Anchor::Start);
        canvas.text(figure_end, baseline, &row.figure, VALUE, Anchor::End);
        canvas.text(RIGHT, baseline, &row.share, NOTE, Anchor::End);

        let top = baseline + 11.0;
        if track {
            canvas.bar(MARGIN, top, room, THICKNESS, false, LIGHT_BLUE);
        }
        let (from, to) = (row.from.clamp(0.0, 1.0), row.to.clamp(0.0, 1.0));
        if to > from {
            canvas.bar(MARGIN + from * room, top, ((to - from) * room).max(2.0), THICKNESS, false, row.color);
        }
        canvas.y += PITCH;
    }
    canvas.y -= PITCH - 20.0 - 11.0 - THICKNESS;
}

/// Upright bars with their amount on top, in whole euros.
pub fn columns(canvas: &mut Canvas, values: &[(String, Money)]) {
    const HEIGHT: f64 = 300.0;
    const THICKNESS: f64 = 34.0;
    let slot = (RIGHT - MARGIN) / values.len() as f64;
    let highest = values.iter().map(|(_, value)| value.cents()).fold(1.0, f64::max);
    let bottom = canvas.y + 28.0 + HEIGHT;
    let full = values.iter().all(|(_, value)| width(&whole_number(*value), NOTE) < slot - 6.0);
    for (index, (label, value)) in values.iter().enumerate() {
        let middle = MARGIN + (index as f64 + 0.5) * slot;
        canvas.text(middle, bottom + 28.0, label, NOTE, Anchor::Middle);
        if value.0 > 0 {
            let height = (value.cents() / highest * HEIGHT).max(2.0);
            canvas.bar(middle - THICKNESS / 2.0, bottom - height, THICKNESS, height, true, BLUE);
            let amount = if full { whole_number(*value) } else { short_number(*value, highest) };
            canvas.text(middle, bottom - height - 9.0, &amount, NOTE, Anchor::Middle);
        }
    }
    canvas.line((MARGIN, bottom), (RIGHT, bottom), 1.5, AXIS);
    canvas.y = bottom + 34.0;
}

pub struct Curve {
    pub name: String,
    pub color: &'static str,
    pub points: Vec<(Month, Money)>,
}

/// An amount to reach, drawn as a thin line across.
pub struct Target {
    pub name: String,
    pub amount: Money,
}

/// Curves over time, named at their ends, on an axis that always includes zero.
pub fn curves(canvas: &mut Canvas, curves: &[Curve], time_labels: &[(Month, String)], targets: &[Target]) {
    const HEIGHT: f64 = 380.0;
    let points = || curves.iter().flat_map(|curve| &curve.points);
    let amounts = || points().map(|(_, amount)| amount.cents());
    let (Some(first), Some(last)) = (points().map(|(month, _)| *month).min(), points().map(|(month, _)| *month).max())
    else {
        return;
    };
    let steps = axis_steps(amounts().fold(0.0, f64::min), amounts().fold(0.0, f64::max));
    let (low, high) = (steps[0], steps[steps.len() - 1]);
    let furthest = high.max(-low);

    let names: Vec<_> = steps.iter().map(|step| short_number(Money::from_cents(*step), furthest) + " €").collect();
    let left = MARGIN + names.iter().map(|name| width(name, NOTE)).fold(0.0, f64::max) + 14.0;
    let ends: Vec<_> = curves
        .iter()
        .filter_map(|curve| {
            let (_, amount) = curve.points.last()?;
            Some((curve, money(*amount), *amount))
        })
        .collect();
    let end_width = |(curve, amount, _): &(&Curve, String, Money)| width(&curve.name, NOTE).max(width(amount, VALUE));
    let right = RIGHT - ends.iter().map(end_width).fold(0.0, f64::max) - 26.0;

    let (top, bottom) = (canvas.y + 8.0, canvas.y + 8.0 + HEIGHT);
    let y = |cents: f64| bottom - (cents - low) / (high - low) * HEIGHT;
    let span = months_between(first, last);
    // a single month is the latest one, so it goes to the right
    let x = |month: Month| match span {
        0 => right,
        _ => left + f64::from(months_between(first, month)) / f64::from(span) * (right - left),
    };

    for (step, name) in steps.iter().zip(&names) {
        let (color, thickness) = if *step == 0.0 { (AXIS, 1.5) } else { (GRID, 1.0) };
        canvas.line((left, y(*step)), (right, y(*step)), thickness, color);
        canvas.text(left - 14.0, y(*step) + 7.0, name, NOTE, Anchor::End);
    }
    for (month, label) in time_labels {
        canvas.text(x(*month), bottom + 32.0, label, NOTE, Anchor::Middle);
    }

    let lines: Vec<Vec<_>> = curves
        .iter()
        .map(|curve| curve.points.iter().map(|(month, amount)| (x(*month), y(amount.cents()))).collect())
        .collect();
    let mut heights: Vec<f64> = Vec::new();
    let mut names = Vec::new();
    for target in targets {
        let height = y(target.amount.cents());
        // the first one wins where two names would not fit above each other
        if heights.iter().any(|other| (other - height).abs() < 28.0) {
            continue;
        }
        heights.push(height);
        canvas.reference_line((left, height), (right, height));
        let name = fit(&target.name, NOTE, (right - left) / 2.0);
        let length = width(&name, NOTE);
        let places = [left + 8.0, right - 16.0 - length, (left + right - length) / 2.0];
        let free = |from: &f64| !lines.iter().any(|line| crosses(line, (*from, from + length), (height - 32.0, height)));
        names.push((places.into_iter().find(free).unwrap_or(places[0]), height - 9.0, name));
    }
    for (line, curve) in lines.iter().zip(curves) {
        canvas.curve(line, curve.color);
    }
    for (at, height, name) in names {
        canvas.text_over_lines(at, height, &name, NOTE, Anchor::Start);
    }

    let heights = spread(
        &ends.iter().map(|(.., amount)| y(amount.cents())).collect::<Vec<_>>(),
        60.0,
        (top, bottom - 20.0),
    );
    for ((curve, amount, value), label) in ends.iter().zip(heights) {
        let end = (x(curve.points[curve.points.len() - 1].0), y(value.cents()));
        if (label - end.1).abs() > 4.0 {
            canvas.line(end, (right + 20.0, label), 1.0, GREY);
        }
        canvas.dot(end, curve.color);
        canvas.text(right + 26.0, label - 5.0, &curve.name, NOTE, Anchor::Start);
        canvas.text(right + 26.0, label + 19.0, amount, VALUE, Anchor::Start);
    }
    canvas.y = bottom + 38.0;
}

/// Whether a line runs through a box.
fn crosses(line: &[(f64, f64)], (left, right): (f64, f64), (top, bottom): (f64, f64)) -> bool {
    line.windows(2).any(|ends| {
        let ((x0, y0), (x1, y1)) = (ends[0], ends[1]);
        let (from, to) = (x0.max(left), x1.min(right));
        let y = |x: f64| y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        from < to && y(from).min(y(to)) < bottom && y(from).max(y(to)) > top
    })
}

/// Move positions apart so that neighbours have at least `gap` between them, upwards first, within the limits.
fn spread(positions: &[f64], gap: f64, (top, bottom): (f64, f64)) -> Vec<f64> {
    let mut order: Vec<usize> = (0..positions.len()).collect();
    order.sort_by(|a, b| positions[*a].total_cmp(&positions[*b]));
    let mut spread = positions.to_vec();
    let mut limit = bottom;
    for index in order.iter().rev() {
        spread[*index] = spread[*index].min(limit);
        limit = spread[*index] - gap;
    }
    limit = top;
    for index in order {
        spread[index] = spread[index].max(limit);
        limit = spread[index] + gap;
    }
    spread
}

/// Round numbers from at or below `low` to at or above `high`, about five of them.
fn axis_steps(low: f64, high: f64) -> Vec<f64> {
    let rough = ((high - low) / 4.0).max(100.0);
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].map(|factor| factor * power).into_iter().find(|step| *step >= rough);
    let step = step.unwrap_or(rough);
    let (first, last) = ((low / step).floor() as i32, (high / step).ceil() as i32);
    (first..=last.max(first + 1)).map(|index| f64::from(index) * step).collect()
}

/// How far something is filled, against a target. Both are drawn on a scale from 0 to `end`, in whole units.
pub fn meter(canvas: &mut Canvas, value: f64, target: Option<f64>, end: i32) {
    const THICKNESS: f64 = 34.0;
    let room = RIGHT - MARGIN;
    let x = |units: f64| MARGIN + (units / f64::from(end)).clamp(0.0, 1.0) * room;
    let top = canvas.y;
    canvas.rect(MARGIN, top, room, THICKNESS, 8.0, LIGHT_BLUE);
    if value > 0.0 {
        canvas.rect(MARGIN, top, (x(value) - MARGIN).max(8.0), THICKNESS, 8.0, BLUE);
    }
    if let Some(target) = target.filter(|target| *target < f64::from(end)) {
        canvas.line((x(target), top - 8.0), (x(target), top + THICKNESS + 8.0), 3.0, "#191919");
    }
    let every = (end / 12 + 1) as usize;
    for units in (0..=end).step_by(every) {
        let anchor = match units {
            0 => Anchor::Start,
            units if units == end => Anchor::End,
            _ => Anchor::Middle,
        };
        canvas.text(x(f64::from(units)), top + THICKNESS + 32.0, &units.to_string(), NOTE, anchor);
    }
    canvas.y = top + THICKNESS + 38.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_axis_has_round_steps_around_all_values() {
        assert_eq!(axis_steps(0.0, 3_120_000.0), [0.0, 1e6, 2e6, 3e6, 4e6]);
        assert_eq!(axis_steps(-450.0, 900.0), [-500.0, 0.0, 500.0, 1000.0]);
        // nothing at all still has a height
        assert_eq!(axis_steps(0.0, 0.0), [0.0, 100.0]);
    }

    #[test]
    fn labels_move_apart_within_the_chart() {
        let limits = (0.0, 400.0);
        assert_eq!(spread(&[100.0, 300.0], 50.0, limits), [100.0, 300.0]);
        assert_eq!(spread(&[290.0, 300.0], 50.0, limits), [250.0, 300.0]);
        assert_eq!(spread(&[300.0, 290.0], 50.0, (0.0, 280.0)), [280.0, 230.0]);
        assert_eq!(spread(&[10.0, 5.0], 50.0, limits), [50.0, 0.0]);
    }

    #[test]
    fn a_name_avoids_the_curves() {
        let line = [(0.0, 100.0), (50.0, 80.0), (100.0, 0.0)];
        assert!(crosses(&line, (10.0, 40.0), (80.0, 110.0)));
        assert!(!crosses(&line, (10.0, 40.0), (0.0, 70.0)));
        // from top to bottom within the box
        assert!(crosses(&line, (60.0, 90.0), (30.0, 35.0)));
        assert!(!crosses(&line, (120.0, 150.0), (0.0, 100.0)));
    }
}
