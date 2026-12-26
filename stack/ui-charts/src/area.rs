//! Area charts: a line with the space under it filled down to zero. A
//! missing value leaves a gap; the fill does not cross it. Negative values
//! are filled down to zero too, so they hang below the axis.

use crate::draw::{el, fill, hatches, mark, num, series, Plot, Swatch};
use crate::scale::Scale;
use crate::{Chart, Words};
use ui::element::{BuildError, Element};

impl Chart {
    /// The chart as filled areas, one for each series.
    pub fn area(&self, words: &Words) -> Result<Element, BuildError> {
        let plot = Plot::new(self, Scale::of(self.numbers(), true));
        let zero_y = plot.y(0.0);
        let mut drawing = vec![hatches(&self.id, self.series.len())?];
        drawing.extend(plot.axis(self, words)?);
        for (at, data) in self.series.iter().enumerate() {
            let filled = fill(&self.id, at);
            let mut path = String::new();
            let mut marks = Vec::new();
            let mut joined = false;
            let mut last_x: Option<f64> = None;
            for (place, value) in data.values.iter().enumerate() {
                if let Some(value) = value {
                    let (x, y) = (plot.x(place), plot.y(*value));
                    if !joined {
                        path += &format!("M{} {}L{} {}", num(x), num(zero_y), num(x), num(y));
                    } else {
                        path += &format!("L{} {}", num(x), num(y));
                    }
                    marks.push(mark(at, x, y)?);
                    last_x = Some(x);
                } else if joined {
                    if let Some(lx) = last_x {
                        path += &format!("L{} {}Z", num(lx), num(zero_y));
                    }
                    last_x = None;
                }
                joined = value.is_some();
            }
            if let Some(lx) = last_x {
                path += &format!("L{} {}Z", num(lx), num(zero_y));
            }
            let mut children = Vec::new();
            children.push(el(
                "path",
                &[("data-part", "area"), ("d", &path), ("fill", &filled)],
                Vec::new(),
            )?);
            children.extend(marks);
            drawing.push(series(at, children)?);
        }
        self.figure("area", drawing, self.legend(Swatch::Fill)?, self.table(words)?)
    }
}
