// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::model::sweep`.

use ferrosignal::model::sweep::*;

#[test]
fn run_labels_name_a_parameter_and_its_value() {
    let read = |s: &str| parse_sweep_label(s).map(|(v, _)| (v.parameter, v.value));
    assert_eq!(read("rload=10k"), Some(("rload".to_owned(), 10e3)));
    assert_eq!(read("vdd = 1.8"), Some(("vdd".to_owned(), 1.8)));
    assert_eq!(read("w=2.5u"), Some(("w".to_owned(), 2.5e-6)));
    assert_eq!(read("r=1meg"), Some(("r".to_owned(), 1e6)));
    assert_eq!(read("c=1e-12"), Some(("c".to_owned(), 1e-12)));
    assert_eq!(read("tt"), None);
}
