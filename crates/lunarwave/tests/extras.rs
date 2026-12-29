// SPDX-License-Identifier: GPL-3.0-or-later
//! Logic lanes, an X-Y pane and rows added while results arrive, all from one transient plot.

use std::error::Error;

use lunarwave::{
    LaneLevel, PaneMode, PaneSpec, Plot, PlotSpec, PlotTheme, Radix, ScaleMode, Signal, SignalKind,
    TraceSpec, append_samples, build_plot_layout, render_plot_svg,
};

fn plot() -> Plot {
    let time = vec![0.0, 1.0, 2.0, 3.0, 4.0];
    Plot {
        title: "Counter".to_owned(),
        plot_name: "Transient Analysis".to_owned(),
        date: String::new(),
        x_index: 0,
        default_x_scale: ScaleMode::Linear,
        signals: vec![
            Signal::new_real("time", SignalKind::Time, time),
            Signal::new_real("v(q1)", SignalKind::Voltage, vec![0.0, 0.0, 1.8, 1.8, 0.0]),
            Signal::new_real("v(q0)", SignalKind::Voltage, vec![0.0, 1.8, 0.0, 1.8, 0.0]),
            Signal::new_real("v(in)", SignalKind::Voltage, vec![0.0, 0.5, 1.0, 1.5, 2.0]),
            Signal::new_real("v(out)", SignalKind::Voltage, vec![1.8, 1.7, 1.2, 0.3, 0.1]),
        ],
        corner: None,
        source_points: None,
        downsampled: false,
        digital: Vec::new(),
    }
}

#[test]
fn lanes_an_xy_pane_and_live_rows_come_from_one_plot() -> Result<(), Box<dyn Error>> {
    let mut plot = plot();
    let mut bus = TraceSpec::real("count".to_owned());
    bus.bus = vec!["v(q1)".to_owned(), "v(q0)".to_owned()];
    let mut low = TraceSpec::real("v(q0)".to_owned());
    low.label = Some("tb_counter.dut.stage_0.low_bit".to_owned());
    let mut lanes = PaneSpec::new(vec![bus, low]);
    lanes.mode = PaneMode::Lanes {
        radix: Radix::Decimal,
    };
    let mut xy = PaneSpec::new(vec![TraceSpec::real("v(out)".to_owned())]);
    xy.mode = PaneMode::Xy {
        x_signal: "v(in)".to_owned(),
    };
    let mut spec = PlotSpec::from_signals(&plot, &[], 800, 400)?;
    spec.panes = vec![lanes, xy];
    spec.theme = PlotTheme::Dark;

    let layout = build_plot_layout(&plot, &spec)?;
    let lanes = &layout.panes[0].lanes;
    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].width, 2);
    let counts: Vec<&str> = lanes[0]
        .segments
        .iter()
        .filter(|s| s.level == LaneLevel::Value)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(counts, ["0", "1", "2", "3"]);
    let own = layout.panes[1]
        .own_x
        .as_ref()
        .ok_or("no X axis on the X-Y pane")?;
    assert_eq!(own.label, "v(in)");
    // The whole name fits beside its lane.
    let svg = render_plot_svg(&plot, &spec)?;
    assert!(svg.contains("X: v(in)") && svg.contains(">tb_counter.dut.stage_0.low_bit<"));

    let points = append_samples(&mut plot, &[vec![5.0, 1.8, 1.8, 2.5, 0.0]])?;
    assert_eq!(points, 6);
    assert!(append_samples(&mut plot, &[vec![4.5, 0.0, 0.0, 0.0, 0.0]]).is_err());
    Ok(())
}

#[test]
fn logic_lanes_honor_vertical_y_zoom() -> Result<(), Box<dyn Error>> {
    let plot = plot();
    let mut t1 = TraceSpec::real("v(q1)".to_owned());
    t1.label = Some("tb_counter.dut.count".to_owned());
    let mut t2 = TraceSpec::real("v(q0)".to_owned());
    t2.label = Some("tb_counter.dut.rst_n".to_owned());
    let mut pane = PaneSpec::new(vec![t1, t2]);
    pane.mode = PaneMode::Lanes { radix: Radix::Hex };

    let mut spec = PlotSpec::from_signals(&plot, &[], 900, 400)?;
    spec.panes = vec![pane];
    let base = build_plot_layout(&plot, &spec)?;
    let base_h = base.panes[0].lanes[0].height;
    assert!((base_h - 30.0).abs() < 0.01, "default lane height is 30px");

    // Zooming in vertically (`y_range` narrower than default span) stretches lanes taller.
    spec.panes[0].y_range = Some((0.0, 2.0));
    let stretched = build_plot_layout(&plot, &spec)?;
    assert!(
        stretched.panes[0].lanes[0].height > base_h * 2.0,
        "expected vertical zoom to stretch lane height (base={base_h}, stretched={})",
        stretched.panes[0].lanes[0].height
    );
    let top_before = stretched.panes[0].lanes[0].top;

    // Shifting `y_range` pans the lanes vertically.
    spec.panes[0].y_range = Some((-0.5, 1.5));
    let panned = build_plot_layout(&plot, &spec)?;
    assert!(
        panned.panes[0].lanes[0].top < top_before,
        "expected vertical pan to shift lanes upward"
    );
    Ok(())
}

#[test]
fn a_long_xy_curve_keeps_its_shape_and_its_ends() -> Result<(), Box<dyn Error>> {
    // An inverter that switches 2000 times: a few samples at each edge, nothing in between.
    let edge = [
        (0.0, 1.8),
        (0.6, 1.8),
        (1.0, 1.2),
        (1.4, 0.1),
        (1.8, 0.0),
        (1.2, 0.0),
        (0.6, 0.05),
        (0.0, 1.2),
    ];
    let samples: Vec<(f64, f64)> = std::iter::repeat_n(edge, 2000).flatten().collect();
    let mut plot = plot();
    plot.signals = vec![
        Signal::new_real(
            "time",
            SignalKind::Time,
            (0..samples.len()).map(|i| i as f64).collect(),
        ),
        Signal::new_real(
            "v(in)",
            SignalKind::Voltage,
            samples.iter().map(|s| s.0).collect(),
        ),
        Signal::new_real(
            "v(out)",
            SignalKind::Voltage,
            samples.iter().map(|s| s.1).collect(),
        ),
    ];
    let mut spec = PlotSpec::from_signals(&plot, &["v(out)"], 800, 400)?;
    spec.panes[0].mode = PaneMode::Xy {
        x_signal: "v(in)".to_owned(),
    };
    let corners = |spec: &PlotSpec| -> Result<Vec<(f64, f64)>, Box<dyn Error>> {
        let layout = build_plot_layout(&plot, spec)?;
        let pane = &layout.panes[0];
        let own = pane.own_x.as_ref().ok_or("no X axis")?;
        let lines = pane.polylines[0].lines().flatten();
        Ok(lines
            .map(|p| {
                let (h, v) = (
                    (p.x - pane.rect.x) / pane.rect.w,
                    (pane.rect.bottom() - p.y) / pane.rect.h,
                );
                (
                    own.min + f64::from(h) * (own.max - own.min),
                    pane.y_min + f64::from(v) * (pane.y_max - pane.y_min),
                )
            })
            .collect())
    };
    let near = |a: &(f64, f64), b: &(f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) < 0.01;

    // Every corner of the loop is there, and nothing else, once.
    let whole = corners(&spec)?;
    assert!(edge.iter().all(|e| whole.iter().any(|w| near(e, w))));
    assert!(whole.len() < 20, "{} points", whole.len());

    // Half a step before the third sample to half a step after it.
    spec.x_range = Some((801.5, 802.5));
    let part = corners(&spec)?;
    let ends = [(0.8, 1.5), (1.0, 1.2), (1.2, 0.65)];
    assert!(
        part.len() == 3 && part.iter().zip(&ends).all(|(p, e)| near(p, e)),
        "{part:?}"
    );
    Ok(())
}
