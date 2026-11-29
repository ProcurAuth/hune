// SPDX-License-Identifier: MIT OR Apache-2.0
//! Items I61: the importer maps the options of the plugin `grafana-clock-panel` (15.6, 4.33i). The base is the panel that the
//! editor of the plugin writes for a new clock (`tests/clock_fixtures/default.json`). Each test changes some options of it.

mod common;

use common::*;
use hune_grafana::{Class, DashboardImport, Fallback, ReportItem};
use serde_json::{Value, json};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/clock_fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A new clock of the plugin with the options changed: `change` is a list of (path below `options`, value).
fn clock_with(change: &[(&str, Value)]) -> Value {
    let mut p = fixture("default");
    for (path, value) in change {
        let mut at = &mut p["options"];
        let parts: Vec<&str> = path.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            at = &mut at[*part];
        }
        at[parts[parts.len() - 1]] = value.clone();
    }
    p
}

fn import(p: Value) -> (DashboardImport, Value) {
    let r = run(&dash(vec![p], vec![]));
    let d = doc(&r);
    (r, d)
}

fn opts(change: &[(&str, Value)]) -> (DashboardImport, Value) {
    let (r, d) = import(clock_with(change));
    let o = first_panel(&d)["options"].clone();
    (r, o)
}

fn classes(r: &DashboardImport) -> Vec<(String, Class)> {
    let mut v: Vec<_> = r.items.iter().map(|i| (i.member.clone(), i.class)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn item<'a>(r: &'a DashboardImport, member: &str) -> &'a ReportItem {
    one_item(r, member)
}

fn fallback(i: &ReportItem) -> String {
    i.fallback.as_ref().map(|f| f.text().to_owned()).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------- the type and the defaults

#[test]
fn a_new_clock_of_the_plugin_imports_with_no_item() {
    let (r, d) = import(fixture("default"));
    no_items(&r);
    let p = first_panel(&d);
    assert_eq!(p["type"], "clock");
    for member in ["data", "transforms", "fields", "repeat"] {
        assert!(p.get(member).is_none(), "{member}");
    }
    assert_eq!(
        p["options"],
        json!({
            "mode": "time", "timezone": "browser", "tick": "second", "time_format": "HH:mm:ss", "time_size": 12, "time_bold": false,
            "date_format": null, "date_size": null, "date_bold": false, "zone_format": null, "caption": null, "target": null,
            "count_unit": "dtdurations", "edge_text": "00:00:00", "font_mono": false, "background": null
        })
    );
}

#[test]
fn a_clock_with_no_datasource_and_no_target_has_no_item_either() {
    let mut p = fixture("default");
    let m = p.as_object_mut().unwrap();
    m.remove("datasource");
    m.remove("targets");
    let (r, _) = import(p);
    no_items(&r);
}

#[test]
fn the_v2_forms_give_the_same_options_as_the_v1_form() {
    let change = [
        ("mode", json!("countdown")),
        ("countdownSettings/endCountdownTime", json!("2026-12-01T09:00:00")),
        ("timezone", json!("Asia/Tokyo")),
    ];
    let (r1, o1) = opts(&change);
    for form in ["alpha1", "beta1"] {
        let p = clock_with(&change);
        let viz = if form == "alpha1" {
            json!({"kind": "grafana-clock-panel", "spec": {"pluginVersion": "3.2.5", "options": p["options"], "fieldConfig": p["fieldConfig"]}})
        } else {
            json!({"kind": "VizConfig", "group": "grafana-clock-panel", "version": "3.2.5", "spec": {"options": p["options"], "fieldConfig": p["fieldConfig"]}})
        };
        let element = json!({"kind": "Panel", "spec": {"id": 1, "title": "New panel", "description": "", "links": [],
            "data": {"kind": "QueryGroup", "spec": {"queries": [], "transformations": [], "queryOptions": {}}}, "vizConfig": viz}});
        let v2 = json!({
            "apiVersion": format!("dashboard.grafana.app/v2{form}"), "kind": "Dashboard",
            "metadata": {"name": "t2", "namespace": "default", "resourceVersion": "1", "annotations": {"grafana.app/folder": "fe1"}},
            "spec": {"title": "V2 test", "description": "", "tags": [], "cursorSync": "Off",
                "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
                "variables": [], "elements": {"panel-1": element},
                "layout": {"kind": "RowsLayout", "spec": {"rows": [{"kind": "RowsLayoutRow", "spec": {
                    "title": "", "collapse": false, "hideHeader": true,
                    "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {
                        "x": 0, "y": 0, "width": 12, "height": 4, "element": {"kind": "ElementReference", "name": "panel-1"}}}]}}}}]}}}
        });
        let r = run(&v2);
        let d = doc(&r);
        assert_eq!(first_panel(&d)["type"], "clock", "{form}");
        assert_eq!(first_panel(&d)["options"], o1, "{form}");
        assert_eq!(r.items.len(), r1.items.len(), "{form}: {:#?}", r.items);
    }
}

// ------------------------------------------------------------------------------------------- mode, style, refresh, look

#[test]
fn the_mode_the_refresh_and_the_mono_font_map() {
    for (plugin, mode) in [("time", "time"), ("countdown", "countdown"), ("countup", "countup")] {
        let (_, o) = opts(&[("mode", json!(plugin))]);
        assert_eq!(o["mode"], mode);
    }
    let (r, o) = opts(&[("mode", json!("stopwatch"))]);
    assert_eq!(o["mode"], "time");
    let i = item(&r, "options.mode");
    assert_eq!((i.class, fallback(i)), (Class::Unsupported, "time".to_owned()));
    for (plugin, tick) in [("sec", "second"), ("dashboard", "dashboard")] {
        let (r, o) = opts(&[("refresh", json!(plugin))]);
        assert_eq!(o["tick"], tick);
        no_items(&r);
    }
    let (r, o) = opts(&[("refresh", json!("minute"))]);
    assert_eq!((o["tick"].clone(), item(&r, "options.refresh").class), (json!("second"), Class::Unsupported));
    let (r, o) = opts(&[("fontMono", json!(true))]);
    assert_eq!(o["font_mono"], true);
    no_items(&r);
}

#[test]
fn the_digital_style_is_changed_and_its_settings_are_dropped() {
    let (r, o) = opts(&[("style", json!("digital"))]);
    assert_eq!(o["mode"], "time");
    assert_eq!(item(&r, "options.style").class, Class::Changed);
    assert_eq!(r.items.len(), 1, "{:#?}", r.items);
    let (r, _) = opts(&[("digitalSettings/fillColor", json!("green")), ("digitalSettings/glowSize", json!(7))]);
    assert_eq!(
        classes(&r),
        [
            ("options.digitalSettings.fillColor".to_owned(), Class::Dropped),
            ("options.digitalSettings.glowSize".to_owned(), Class::Dropped)
        ]
    );
    let (r, _) = opts(&[("style", json!("neon"))]);
    assert_eq!(item(&r, "options.style").class, Class::Unsupported);
}

#[test]
fn the_background_maps_a_colour_of_4_19() {
    for (plugin, background) in [
        ("", Value::Null),
        ("blue", json!("blue")),
        ("semi-dark-red", json!("semi-dark-red")),
        ("#336699", json!("#336699")),
        ("rgba(1, 2, 3, 0.5)", json!("rgba(1, 2, 3, 0.5)")),
    ] {
        let (r, o) = opts(&[("bgColor", json!(plugin))]);
        assert_eq!(o["background"], background, "{plugin}");
        // The ink of the text follows the fill in Hune, and the plugin keeps one ink: a colour is `changed`.
        if plugin.is_empty() {
            no_items(&r);
        } else {
            let i = item(&r, "options.bgColor");
            assert_eq!(i.class, Class::Changed, "{plugin}");
            assert!(i.reason.contains("ink"), "{}", i.reason);
            assert_eq!(r.items.len(), 1, "{plugin}: {:#?}", r.items);
        }
    }
    let (r, o) = opts(&[("bgColor", json!("rgba(1,2,3,.5)"))]);
    assert_eq!((o["background"].clone(), item(&r, "options.bgColor").class), (Value::Null, Class::Unsupported));
    assert_eq!(fallback(item(&r, "options.bgColor")), Fallback::MemberRemoved.text());
}

// ------------------------------------------------------------------------------------------- the patterns

#[test]
fn the_clock_type_gives_the_time_pattern() {
    for (change, pattern) in [
        (vec![("clockType", json!("24 hour"))], "HH:mm:ss"),
        (vec![("clockType", json!("12 hour"))], "h:mm:ss A"),
        (
            vec![("clockType", json!("custom")), ("timeSettings/customFormat", json!("dddd, MMMM Do YYYY, h:mm:ss a"))],
            "dddd, MMMM Do YYYY, h:mm:ss a",
        ),
        (vec![("clockType", json!("custom")), ("timeSettings/customFormat", json!("HH:mm"))], "HH:mm"),
        (vec![("clockType", json!("custom")), ("timeSettings/customFormat", json!(""))], "HH:mm:ss"),
        (vec![("clockType", json!("custom"))], "HH:mm:ss"),
        (
            vec![("clockType", json!("custom")), ("timeSettings/customFormat", json!("[Today is] dddd"))],
            "[Today is] dddd",
        ),
    ] {
        let (r, o) = opts(&change);
        assert_eq!(o["time_format"], pattern, "{change:?}");
        no_items(&r);
    }
    let (r, o) = opts(&[("clockType", json!("sundial"))]);
    assert_eq!(o["time_format"], "HH:mm:ss");
    assert_eq!(item(&r, "options.clockType").class, Class::Changed);
    // The plugin ignores a custom pattern when the clock type is not custom.
    let (r, _) = opts(&[("timeSettings/customFormat", json!("HH:mm"))]);
    assert_eq!(item(&r, "options.timeSettings.customFormat").class, Class::Dropped);
}

#[test]
fn a_pattern_with_a_token_that_4_33i_does_not_have_is_unsupported() {
    for bad in [
        "HH:mm:ss.SSS",
        "HH:mm z",
        "Z",
        "X",
        "LLLL",
        "HH:mm\\Z",
        "HH 'x'",
        "w",
        "dd",
        "YYYY-MM-DD [",
        "[]",
        &"x".repeat(65),
    ] {
        let (r, o) = opts(&[("clockType", json!("custom")), ("timeSettings/customFormat", json!(bad))]);
        assert_eq!(o["time_format"], "HH:mm:ss", "{bad}");
        let i = item(&r, "options.timeSettings.customFormat");
        assert_eq!((i.class, fallback(i)), (Class::Unsupported, "HH:mm:ss".to_owned()), "{bad}");
    }
    let (r, o) = opts(&[("dateSettings/showDate", json!(true)), ("dateSettings/dateFormat", json!("YYYY-MM-DD z"))]);
    assert_eq!(o["date_format"], "YYYY-MM-DD");
    let i = item(&r, "options.dateSettings.dateFormat");
    assert_eq!((i.class, fallback(i)), (Class::Unsupported, "YYYY-MM-DD".to_owned()));
    assert!(i.reason.contains("position"), "{}", i.reason);
}

#[test]
fn the_date_line_maps_with_its_locale_size_and_weight() {
    let (r, o) = opts(&[("dateSettings/showDate", json!(true))]);
    assert_eq!(
        (o["date_format"].clone(), o["date_size"].clone(), o["date_bold"].clone()),
        (json!("YYYY-MM-DD"), json!(20), json!(false))
    );
    no_items(&r);
    let (r, o) = opts(&[
        ("dateSettings/showDate", json!(true)),
        ("dateSettings/dateFormat", json!("dddd D MMMM")),
        ("dateSettings/locale", json!("en-GB")),
        ("dateSettings/fontSize", json!("30px")),
        ("dateSettings/fontWeight", json!("bold")),
    ]);
    assert_eq!(
        (o["date_format"].clone(), o["date_size"].clone(), o["date_bold"].clone()),
        (json!("dddd D MMMM"), json!(30), json!(true))
    );
    assert_eq!(classes(&r), [("options.dateSettings.fontWeight".to_owned(), Class::Changed)]);
    for english in ["", "en", "EN", "en-us"] {
        let (r, _) = opts(&[("dateSettings/showDate", json!(true)), ("dateSettings/locale", json!(english))]);
        no_items(&r);
    }
    let (r, _) = opts(&[("dateSettings/showDate", json!(true)), ("dateSettings/locale", json!("fr"))]);
    assert_eq!(item(&r, "options.dateSettings.locale").class, Class::Changed);
    // With the date line off, the plugin shows no date: the other members have no effect.
    let (r, o) = opts(&[
        ("dateSettings/locale", json!("fr")),
        ("dateSettings/fontSize", json!("40px")),
        ("dateSettings/dateFormat", json!("z")),
    ]);
    assert_eq!((o["date_format"].clone(), o["date_size"].clone()), (Value::Null, Value::Null));
    no_items(&r);
}

// ------------------------------------------------------------------------------------------- sizes and weights

#[test]
fn the_sizes_of_the_main_line_map_from_the_css_text() {
    for (text, size) in [("12px", json!(12)), ("1px", json!(1)), ("200px", json!(200)), ("060px", json!(60))] {
        let (r, o) = opts(&[("timeSettings/fontSize", json!(text))]);
        assert_eq!(o["time_size"], size, "{text}");
        no_items(&r);
    }
    for bad in [
        "3em",
        "50%",
        "60",
        "calc(10px + 2vw)",
        "12px; color: red",
        "0px",
        "201px",
        "-5px",
        "12.5px",
        "px",
        "",
        "xx-large",
    ] {
        let (r, o) = opts(&[("timeSettings/fontSize", json!(bad))]);
        assert_eq!(o["time_size"], Value::Null, "{bad}");
        let i = item(&r, "options.timeSettings.fontSize");
        assert_eq!((i.class, fallback(i)), (Class::Unsupported, Fallback::MemberRemoved.text().to_owned()), "{bad}");
    }
    let (r, o) = opts(&[("timeSettings/fontWeight", json!("bold"))]);
    assert_eq!(o["time_bold"], true);
    assert_eq!(item(&r, "options.timeSettings.fontWeight").class, Class::Changed);
    let (r, o) = opts(&[("timeSettings/fontWeight", json!("lighter"))]);
    assert_eq!(o["time_bold"], false);
    assert_eq!(item(&r, "options.timeSettings.fontWeight").class, Class::Unsupported);
}

// ------------------------------------------------------------------------------------------- the zone

#[test]
fn the_zone_maps_as_the_row_of_the_dashboard_zone_says() {
    for (plugin, zone) in [
        ("", "browser"),
        ("dashboard", "dashboard"),
        ("UTC", "utc"),
        ("utc", "utc"),
        ("Europe/Paris", "Europe/Paris"),
        ("US/Pacific", "US/Pacific"),
        ("America/Argentina/Buenos_Aires", "America/Argentina/Buenos_Aires"),
        ("$tz", "$tz"),
        ("${tz}", "${tz}"),
    ] {
        let (r, o) = opts(&[("timezone", json!(plugin))]);
        assert_eq!(o["timezone"], zone, "{plugin:?}");
        no_items(&r);
    }
    for bad in ["EST", "GMT", "Europe/New York", "Europe/${city}", "x$tz", "Europe/"] {
        let (r, o) = opts(&[("timezone", json!(bad))]);
        assert_eq!(o["timezone"], "browser", "{bad}");
        let i = item(&r, "options.timezone");
        assert_eq!((i.class, fallback(i)), (Class::Unsupported, "browser".to_owned()), "{bad}");
    }
}

#[test]
fn the_zone_line_maps_its_five_formats() {
    for (format, hune, class) in [
        ("name", "name", None),
        ("nameOffset", "name_offset", Some(Class::Changed)),
        ("offsetAbbv", "offset", Some(Class::Changed)),
        ("offset", "offset", Some(Class::Changed)),
        ("abbv", "offset", Some(Class::Changed)),
    ] {
        let (r, o) =
            opts(&[("timezoneSettings/showTimezone", json!(true)), ("timezoneSettings/zoneFormat", json!(format))]);
        assert_eq!(o["zone_format"], hune, "{format}");
        match class {
            None => no_items(&r),
            Some(c) => assert_eq!(item(&r, "options.timezoneSettings.zoneFormat").class, c, "{format}"),
        }
    }
    // The plugin shows the offset and the abbreviation when the format is absent.
    let mut p = fixture("default");
    p["options"]["timezoneSettings"] = json!({"showTimezone": true});
    let (r, d) = import(p);
    assert_eq!(first_panel(&d)["options"]["zone_format"], "offset");
    assert_eq!(r.items.len(), 1, "{:#?}", r.items);
    // With the zone line off, the format is metadata.
    let (r, o) =
        opts(&[("timezoneSettings/showTimezone", json!(false)), ("timezoneSettings/zoneFormat", json!("nameOffset"))]);
    assert_eq!(o["zone_format"], Value::Null);
    no_items(&r);
    let (r, o) =
        opts(&[("timezoneSettings/showTimezone", json!(true)), ("timezoneSettings/zoneFormat", json!("long"))]);
    assert_eq!(
        (o["zone_format"].clone(), item(&r, "options.timezoneSettings.zoneFormat").class),
        (json!("name"), Class::Unsupported)
    );
}

#[test]
fn the_zone_line_and_the_caption_have_a_fixed_look() {
    let on = [("timezoneSettings/showTimezone", json!(true)), ("timezoneSettings/zoneFormat", json!("name"))];
    let mut change = on.to_vec();
    change.push(("timezoneSettings/fontSize", json!("12px")));
    let (r, _) = opts(&change);
    no_items(&r);
    let mut change = on.to_vec();
    change.push(("timezoneSettings/fontSize", json!("20px")));
    change.push(("timezoneSettings/fontWeight", json!("bold")));
    let (r, o) = opts(&change);
    assert!(o.get("zone_size").is_none() && o.get("zone_bold").is_none());
    assert_eq!(
        classes(&r),
        [
            ("options.timezoneSettings.fontSize".to_owned(), Class::Changed),
            ("options.timezoneSettings.fontWeight".to_owned(), Class::Changed)
        ]
    );
}

// ------------------------------------------------------------------------------------------- the caption

#[test]
fn the_caption_maps_the_input_description() {
    let input =
        |text: Value| [("descriptionSettings/source", json!("input")), ("descriptionSettings/descriptionText", text)];
    let (r, o) = opts(&input(json!("Office Paris")));
    assert_eq!(o["caption"], "Office Paris");
    no_items(&r);
    let (r, o) = opts(&input(json!("")));
    assert_eq!(o["caption"], Value::Null);
    no_items(&r);
    let (r, o) = opts(&input(json!("x".repeat(257))));
    assert_eq!(o["caption"], Value::Null);
    assert_eq!(item(&r, "options.descriptionSettings.descriptionText").class, Class::Unsupported);
    let (r, o) = opts(&input(json!("a\nb")));
    assert_eq!(o["caption"], Value::Null);
    assert_eq!(item(&r, "options.descriptionSettings.descriptionText").class, Class::Unsupported);
    // The text is not read with the source `none`.
    let (r, o) = opts(&[("descriptionSettings/descriptionText", json!("kept in the file"))]);
    assert_eq!(o["caption"], Value::Null);
    no_items(&r);
}

#[test]
fn a_description_from_a_query_is_unsupported() {
    let (r, o) = opts(&[
        ("descriptionSettings/source", json!("query")),
        ("descriptionSettings/queryField", json!("label")),
        ("descriptionSettings/noValueText", json!("none yet")),
    ]);
    assert_eq!(o["caption"], Value::Null);
    let i = item(&r, "options.descriptionSettings.source");
    assert_eq!((i.class, fallback(i)), (Class::Unsupported, "null".to_owned()));
    assert_eq!(item(&r, "options.descriptionSettings.queryField").class, Class::Dropped);
    assert_eq!(item(&r, "options.descriptionSettings.noValueText").class, Class::Dropped);
}

// ------------------------------------------------------------------------------------------- the counts

#[test]
fn the_target_of_a_countdown_maps_its_forms() {
    let down = |text: &str| opts(&[("mode", json!("countdown")), ("countdownSettings/endCountdownTime", json!(text))]);
    for (plugin, target, class) in [
        ("2026-12-01T09:00:00", "2026-12-01T09:00:00", None),
        ("2026-12-01 09:00:00", "2026-12-01 09:00:00", None),
        ("2026-12-01T09:00", "2026-12-01T09:00:00", None),
        ("2026-12-01 09:00", "2026-12-01 09:00:00", None),
        ("2026-12-25", "2026-12-25T00:00:00", None),
        ("2026-12-01T09:04:22+01:00", "2026-12-01T09:04:22", Some(Class::Changed)),
        ("2026-12-01T09:04:22Z", "2026-12-01T09:04:22", Some(Class::Changed)),
        ("2026-12-01T09:04:22-0700", "2026-12-01T09:04:22", Some(Class::Changed)),
        ("2026-12-01T09:04:22+09", "2026-12-01T09:04:22", Some(Class::Changed)),
        ("$release", "$release", None),
        ("${release}", "${release}", None),
        ("$d $t", "$d $t", None),
    ] {
        let (r, o) = down(plugin);
        assert_eq!(o["target"], target, "{plugin}");
        match class {
            None => assert!(
                r.items.iter().all(|i| i.member != "options.countdownSettings.endCountdownTime"),
                "{plugin}: {:#?}",
                r.items
            ),
            Some(c) => assert_eq!(item(&r, "options.countdownSettings.endCountdownTime").class, c, "{plugin}"),
        }
    }
    for bad in [
        "Fri, 25 Dec 2026 10:00:00 +0100",
        "12/25/2026",
        "1798000000000",
        "abc",
        "2026-02-30T10:00:00",
        "2026-12-01T24:00:00",
        "2026-12-01T09:00:00.5",
        &format!("${}", "a".repeat(128)),
    ] {
        let (r, o) = down(bad);
        assert_eq!(o["target"], Value::Null, "{bad}");
        let i = item(&r, "options.countdownSettings.endCountdownTime");
        assert_eq!((i.class, fallback(i)), (Class::Unsupported, "null".to_owned()), "{bad}");
    }
    for empty in [json!(""), Value::Null] {
        let (r, o) = opts(&[("mode", json!("countdown")), ("countdownSettings/endCountdownTime", empty)]);
        assert_eq!(o["target"], Value::Null);
        assert!(r.items.iter().all(|i| !i.member.contains("endCountdownTime")), "{:#?}", r.items);
    }
}

#[test]
fn the_count_up_reads_its_own_members_and_the_other_mode_is_metadata() {
    let change = [
        ("mode", json!("countup")),
        ("countupSettings/beginCountupTime", json!("2026-01-01 00:00:00")),
        ("countupSettings/beginText", json!("SOON")),
        ("countdownSettings/endCountdownTime", json!("2030-01-01T00:00:00")),
        ("countdownSettings/endText", json!("BOOM")),
    ];
    let (r, o) = opts(&change);
    assert_eq!((o["target"].clone(), o["edge_text"].clone()), (json!("2026-01-01 00:00:00"), json!("SOON")));
    assert_eq!(classes(&r), [("options.countupSettings.customFormat".to_owned(), Class::Changed)]);
    // In the mode `time` no count member counts.
    let (r, o) = opts(&[
        ("countdownSettings/endCountdownTime", json!("2030-01-01T00:00:00")),
        ("countdownSettings/endText", json!("BOOM")),
        ("countupSettings/customFormat", json!("auto")),
    ]);
    assert_eq!((o["target"].clone(), o["edge_text"].clone()), (Value::Null, json!("00:00:00")));
    no_items(&r);
}

#[test]
fn the_edge_text_and_the_fixed_texts_map() {
    let down = |change: &[(&str, Value)]| {
        let mut all = vec![("mode", json!("countdown"))];
        all.extend_from_slice(change);
        opts(&all)
    };
    let (_, o) = down(&[("countdownSettings/endText", json!("LIFTOFF"))]);
    assert_eq!(o["edge_text"], "LIFTOFF");
    let (_, o) = down(&[("countdownSettings/endText", json!(""))]);
    assert_eq!(o["edge_text"], "");
    let (r, o) = down(&[("countdownSettings/endText", json!("x".repeat(257)))]);
    assert_eq!(o["edge_text"], "00:00:00");
    assert_eq!(item(&r, "options.countdownSettings.endText").class, Class::Unsupported);
    let (r, _) = down(&[
        ("countdownSettings/noValueText", json!("no value found")),
        ("countdownSettings/invalidValueText", json!("invalid value")),
    ]);
    assert!(r.items.iter().all(|i| !i.member.ends_with("ValueText")), "{:#?}", r.items);
    let (r, _) =
        down(&[("countdownSettings/noValueText", json!("NOV")), ("countdownSettings/invalidValueText", json!("INV"))]);
    assert_eq!(item(&r, "options.countdownSettings.noValueText").class, Class::Changed);
    assert_eq!(item(&r, "options.countdownSettings.invalidValueText").class, Class::Changed);
}

#[test]
fn the_duration_format_gives_the_unit_of_the_count() {
    for (format, unit, class) in [
        (json!("hh:mm:ss"), "dthms", Class::Changed),
        (json!("h:mm:ss"), "dthms", Class::Changed),
        (json!("HH:mm:ss"), "dthms", Class::Changed),
        (json!("[T-]hh:mm:ss"), "dthms", Class::Changed),
        (json!("d [days] hh:mm:ss"), "dtdhms", Class::Changed),
        (json!("d:hh:mm:ss"), "dtdhms", Class::Changed),
        (json!("D [d] h:mm:ss"), "dtdhms", Class::Changed),
        (json!(""), "dtdurations", Class::Changed),
        (Value::Null, "dtdurations", Class::Changed),
        (json!("auto"), "dtdurations", Class::Unsupported),
        (json!("y [y] M [mo] d [d]"), "dtdurations", Class::Unsupported),
        (json!("m [min]"), "dtdurations", Class::Unsupported),
        (json!("ss.S"), "dtdurations", Class::Unsupported),
        (json!(7), "dtdurations", Class::Unsupported),
    ] {
        let (r, o) = opts(&[("mode", json!("countdown")), ("countdownSettings/customFormat", format.clone())]);
        assert_eq!(o["count_unit"], unit, "{format}");
        assert_eq!(item(&r, "options.countdownSettings.customFormat").class, class, "{format}");
    }
    // An absent format is also a `changed` item, with the pointer of the member.
    let mut p = clock_with(&[("mode", json!("countup"))]);
    p["options"]["countupSettings"].as_object_mut().unwrap().remove("customFormat");
    let (r, d) = import(p);
    assert_eq!(first_panel(&d)["options"]["count_unit"], "dtdurations");
    assert!(item(&r, "options.countupSettings.customFormat").pointer.ends_with("/countupSettings/customFormat"));
}

#[test]
fn a_query_source_is_unsupported_and_names_the_variable() {
    for (mode, object) in [("countdown", "countdownSettings"), ("countup", "countupSettings")] {
        let target = if mode == "countdown" { "endCountdownTime" } else { "beginCountupTime" };
        let (r, o) = opts(&[
            ("mode", json!(mode)),
            (&format!("{object}/source"), json!("query")),
            (&format!("{object}/queryField"), json!("t")),
            (&format!("{object}/queryCalculation"), json!("minFuture")),
            (&format!("{object}/{target}"), json!("2030-01-01T00:00:00")),
        ]);
        assert_eq!(o["target"], Value::Null, "{mode}");
        let i = item(&r, &format!("options.{object}.source"));
        assert_eq!((i.class, fallback(i)), (Class::Unsupported, "options.target = null".to_owned()), "{mode}");
        assert!(i.reason.contains("variable of the kind query"), "{}", i.reason);
        assert_eq!(item(&r, &format!("options.{object}.queryField")).class, Class::Dropped);
        assert_eq!(item(&r, &format!("options.{object}.queryCalculation")).class, Class::Dropped);
        assert!(r.items.iter().all(|i| !i.member.ends_with(target)), "the input time is ignored with a query source");
    }
    let (r, _) = opts(&[("mode", json!("countdown")), ("countdownSettings/source", json!("file"))]);
    assert_eq!(item(&r, "options.countdownSettings.source").class, Class::Unsupported);
}

#[test]
fn the_default_calculation_of_a_query_source_is_metadata() {
    // 15.6: `queryCalculation` is metadata when its text is the default `last`. The item of `source` stays.
    let (r, _) = opts(&[
        ("mode", json!("countdown")),
        ("countdownSettings/source", json!("query")),
        ("countdownSettings/queryCalculation", json!("last")),
    ]);
    assert_eq!(item(&r, "options.countdownSettings.source").class, Class::Unsupported);
    assert!(r.items.iter().all(|i| !i.member.ends_with("queryCalculation")), "{:#?}", classes(&r));
}

// ------------------------------------------------------------------------------------------- the other members

#[test]
fn the_query_members_of_a_clock_are_metadata_in_the_form_of_a_new_panel_and_listed_otherwise() {
    let mut p = fixture("default");
    p["targets"] = json!([{"refId": "A", "datasource": {"type": "grafana-testdata-datasource", "uid": "testdata"}}]);
    let (r, _) = import(p);
    no_items(&r);
    let mut p = fixture("default");
    p["targets"] = json!([{"refId": "A", "scenarioId": "random_walk"}]);
    let (r, _) = import(p);
    assert_eq!(classes(&r), [("datasource".to_owned(), Class::Dropped), ("targets".to_owned(), Class::Dropped)]);
    let mut p = fixture("default");
    p["transformations"] = json!([{"id": "organize", "options": {}}]);
    p["interval"] = json!("1m");
    p["fieldConfig"] = json!({"defaults": {"unit": "s"}, "overrides": []});
    let (r, _) = import(p);
    assert_eq!(
        classes(&r),
        [
            ("fieldConfig".to_owned(), Class::Dropped),
            ("interval".to_owned(), Class::Dropped),
            ("transformations".to_owned(), Class::Dropped)
        ]
    );
}

#[test]
fn a_repeat_of_a_clock_is_unsupported_and_an_unknown_option_is_an_item() {
    let mut p = fixture("default");
    p["repeat"] = json!("tz");
    p["repeatDirection"] = json!("h");
    let r = run(&dash(
        vec![p],
        vec![
            json!({"name": "tz", "type": "custom", "query": "a,b", "multi": true, "includeAll": false, "current": {"text": "a", "value": "a"}, "options": [{"text": "a", "value": "a", "selected": true}, {"text": "b", "value": "b", "selected": false}]}),
        ],
    ));
    let d = doc(&r);
    assert!(first_panel(&d).get("repeat").is_none());
    let i = items_with(&r, "repeat").into_iter().find(|i| i.class == Class::Unsupported).expect("an item");
    assert!(i.reason.contains("clock panel does not repeat"), "{}", i.reason);
    let (r, _) = import(clock_with(&[("tickle", json!(true))]));
    assert_eq!(item(&r, "options.tickle").class, Class::Unsupported);
}

#[test]
fn every_option_of_the_plugin_maps_and_the_document_is_valid() {
    let (r, d) = import(fixture("all-options"));
    let p = first_panel(&d);
    assert_eq!(
        p["options"],
        json!({
            "mode": "countdown", "timezone": "Europe/Paris", "tick": "dashboard", "time_format": "dddd HH:mm", "time_size": 48, "time_bold": true,
            "date_format": "dddd, D MMMM YYYY", "date_size": 24, "date_bold": true, "zone_format": "name_offset", "caption": null,
            "target": null, "count_unit": "dtdhms", "edge_text": "LIFTOFF", "font_mono": true, "background": "semi-dark-blue"
        })
    );
    let unsupported: Vec<_> =
        r.items.iter().filter(|i| i.class == Class::Unsupported).map(|i| i.member.clone()).collect();
    assert_eq!(unsupported, ["options.countdownSettings.source", "options.descriptionSettings.source"]);
    assert!(r.items.len() >= 20, "{:#?}", r.items);
}

#[test]
fn hostile_texts_stay_text() {
    let hostile = "<img src=x onerror=alert(1)>";
    let (r, o) = opts(&[
        ("descriptionSettings/source", json!("input")),
        ("descriptionSettings/descriptionText", json!(hostile)),
        ("mode", json!("countdown")),
        ("countdownSettings/endText", json!(hostile)),
    ]);
    assert_eq!((o["caption"].clone(), o["edge_text"].clone()), (json!(hostile), json!(hostile)));
    assert!(r.items.iter().all(|i| i.class != Class::Unsupported), "{:#?}", r.items);
    let (r, o) = opts(&[("bgColor", json!("#ff0000; position: fixed")), ("timezone", json!("Europe/Paris; x"))]);
    assert_eq!((o["background"].clone(), o["timezone"].clone()), (Value::Null, json!("browser")));
    assert_eq!(r.items.iter().filter(|i| i.class == Class::Unsupported).count(), 2);
}
