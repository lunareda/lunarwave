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
