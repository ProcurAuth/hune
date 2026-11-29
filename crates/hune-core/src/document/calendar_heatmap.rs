// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `calendar_heatmap` (4.33l): one cell for each day of a time range.
//!
//! Each member is necessary. The object `color` is the colour scale of 4.33c: this module calls the reader and the
//! writer of the heatmap, so the two types have one rule. The walk, the model and the canonical form of the options are
//! in this module. `walk.rs`, `model.rs` and `canonical.rs` call it.

use super::canonical::{Out, heat_color_out, tooltip_out};
use super::model::{HeatColor, TextEnum, Tooltip};
use super::read::{Ctx, Field};
use super::walk::{heat_color, nullable_number, reduced_tooltip_modes};

/// The member `calc` of a `calendar_heatmap`: the calculation that gives the value of a day (4.33l).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarCalc {
    /// The sum of the values.
    Total,
    /// The number of rows.
    Count,
    /// The mean of the values.
    Mean,
    /// The lowest value.
    Min,
    /// The highest value.
    Max,
    /// The value of the earliest row.
    FirstNotNull,
    /// The value of the latest row.
    LastNotNull,
}

impl TextEnum for CalendarCalc {
    const NAMES: &'static [&'static str] = &["total", "count", "mean", "min", "max", "first_not_null", "last_not_null"];
    fn parse(s: &str) -> Option<Self> {
        match s {
            "total" => Some(CalendarCalc::Total),
            "count" => Some(CalendarCalc::Count),
            "mean" => Some(CalendarCalc::Mean),
            "min" => Some(CalendarCalc::Min),
            "max" => Some(CalendarCalc::Max),
            "first_not_null" => Some(CalendarCalc::FirstNotNull),
            "last_not_null" => Some(CalendarCalc::LastNotNull),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            CalendarCalc::Total => "total",
            CalendarCalc::Count => "count",
            CalendarCalc::Mean => "mean",
            CalendarCalc::Min => "min",
            CalendarCalc::Max => "max",
            CalendarCalc::FirstNotNull => "first_not_null",
            CalendarCalc::LastNotNull => "last_not_null",
        }
    }
}

/// The member `range` of a `calendar_heatmap`: the days that the grid covers (4.33l).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarRange {
    /// The range of the panel (9.8b).
    Panel,
    /// The days from the first row to the last row of the data.
    Data,
}

impl TextEnum for CalendarRange {
    const NAMES: &'static [&'static str] = &["panel", "data"];
    fn parse(s: &str) -> Option<Self> {
        match s {
            "panel" => Some(CalendarRange::Panel),
            "data" => Some(CalendarRange::Data),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            CalendarRange::Panel => "panel",
            CalendarRange::Data => "data",
        }
    }
}

/// The member `week_start` of a `calendar_heatmap`: the weekday of the first row of the grid (4.33l).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeekStart {
    /// Sunday.
    Sunday,
    /// Monday.
    Monday,
    /// Saturday.
    Saturday,
}

impl TextEnum for WeekStart {
    const NAMES: &'static [&'static str] = &["sunday", "monday", "saturday"];
    fn parse(s: &str) -> Option<Self> {
        match s {
            "sunday" => Some(WeekStart::Sunday),
            "monday" => Some(WeekStart::Monday),
            "saturday" => Some(WeekStart::Saturday),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            WeekStart::Sunday => "sunday",
            WeekStart::Monday => "monday",
            WeekStart::Saturday => "saturday",
        }
    }
}

/// Options of `calendar_heatmap` (4.33l). The tooltip has `single` and `hidden`, and no sort and no hide-zeros.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarHeatmapOptions {
    /// The calculation that gives the value of a day.
    pub calc: CalendarCalc,
    /// The days that the grid covers.
    pub range: CalendarRange,
    /// The weekday of the first row of the grid.
    pub week_start: WeekStart,
    /// The colour scale: the object `color` of 4.33c.
    pub color: HeatColor,
    /// A day with a value at or below this number is an empty day. `None`: no such rule.
    pub hide_le: Option<f64>,
    /// 0 to 25 CSS pixels: the gap between two cells.
    pub cell_gap: u8,
    /// `true`: the month names show above the grid.
    pub show_month_labels: bool,
    /// `true`: the weekday names show at the left of the grid.
    pub show_weekday_labels: bool,
    /// `true`: the legend shows under the grid.
    pub show_legend: bool,
    /// The card of a day.
    pub tooltip: Tooltip,
}

/// The members of `options` in the order of the table of 4.33l.
const OPTION_MEMBERS: [&str; 10] = [
    "calc",
    "range",
    "week_start",
    "color",
    "hide_le",
    "cell_gap",
    "show_month_labels",
    "show_weekday_labels",
    "show_legend",
    "tooltip",
];

/// Reads the `options` of a `calendar_heatmap` (4.33l). Each member is necessary, and the object is closed.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<CalendarHeatmapOptions> {
    let mut obj = f.object(cx, "options")?;
    let calc = obj.en::<CalendarCalc>(cx, "calc");
    let range = obj.en::<CalendarRange>(cx, "range");
    let week_start = obj.en::<WeekStart>(cx, "week_start");
    let color = obj.get(cx, "color").and_then(|f| heat_color(cx, &f));
    let hide_le = obj.get(cx, "hide_le").and_then(|f| nullable_number(cx, &f));
    let cell_gap = obj.int(cx, "cell_gap", 0, 25).and_then(|v| u8::try_from(v).ok());
    let show_month_labels = obj.boolean(cx, "show_month_labels");
    let show_weekday_labels = obj.boolean(cx, "show_weekday_labels");
    let show_legend = obj.boolean(cx, "show_legend");
    let tooltip = obj.get(cx, "tooltip").and_then(|f| reduced_tooltip_modes(cx, &f, "4.33l", false));
    obj.finish(cx, &OPTION_MEMBERS);
    Some(CalendarHeatmapOptions {
        calc: calc?,
        range: range?,
        week_start: week_start?,
        color: color?,
        hide_le: hide_le?,
        cell_gap: cell_gap?,
        show_month_labels: show_month_labels?,
        show_weekday_labels: show_weekday_labels?,
        show_legend: show_legend?,
        tooltip: tooltip?,
    })
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33l.
pub(super) fn canonical(o: &CalendarHeatmapOptions) -> Out {
    Out::Obj(vec![
        ("calc", Out::Str(o.calc.as_str().to_owned())),
        ("range", Out::Str(o.range.as_str().to_owned())),
        ("week_start", Out::Str(o.week_start.as_str().to_owned())),
        ("color", heat_color_out(&o.color)),
        ("hide_le", o.hide_le.map_or(Out::Null, Out::Num)),
        ("cell_gap", Out::Int(i64::from(o.cell_gap))),
        ("show_month_labels", Out::Bool(o.show_month_labels)),
        ("show_weekday_labels", Out::Bool(o.show_weekday_labels)),
        ("show_legend", Out::Bool(o.show_legend)),
        ("tooltip", tooltip_out(&o.tooltip)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_enums_read_and_write_their_texts() {
        for v in [
            CalendarCalc::Total,
            CalendarCalc::Count,
            CalendarCalc::Mean,
            CalendarCalc::Min,
            CalendarCalc::Max,
            CalendarCalc::FirstNotNull,
            CalendarCalc::LastNotNull,
        ] {
            assert_eq!(CalendarCalc::parse(v.as_str()), Some(v));
        }
        for v in [CalendarRange::Panel, CalendarRange::Data] {
            assert_eq!(CalendarRange::parse(v.as_str()), Some(v));
        }
        for v in [WeekStart::Sunday, WeekStart::Monday, WeekStart::Saturday] {
            assert_eq!(WeekStart::parse(v.as_str()), Some(v));
        }
        for bad in ["", "Total", "sum", "last", "first", "median", "Data", "tuesday"] {
            assert_eq!(CalendarCalc::parse(bad), None);
        }
        assert_eq!(CalendarCalc::NAMES.len(), 7);
        assert_eq!(OPTION_MEMBERS.len(), 10);
    }
}
