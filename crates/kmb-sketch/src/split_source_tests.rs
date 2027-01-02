//! 写しの元の辺が、面が分かれて切れ端になった時の合わせ方。

use crate::origin::split_from;
use crate::reference::{RefShape, one_line};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn pieces_of_an_edge_join_only_when_they_lie_on_one_line() {
    let near = RefShape::Line([30., 0.], [10., 0.]);
    let far = RefShape::Line([40., 0.], [50., 0.]);
    let Some(RefShape::Line(a, b)) = one_line([&near, &far].into_iter()) else {
        panic!("1 本にならない");
    };
    let mut ends = [a[0], b[0]];
    ends.sort_by(f64::total_cmp);
    assert_eq!(ends, [10., 50.]);
    let bent = RefShape::Line([40., 0.], [50., 1.]);
    assert!(one_line([&near, &bent].into_iter()).is_none());
    assert!(one_line(std::iter::empty()).is_none());
}

#[test]
fn a_piece_belongs_to_the_faces_it_was_divided_from() {
    let was = names(&["f2:end", "f2:side:e5"]);
    assert!(split_from(&names(&["f2:side:e5", "f2:end#2"]), &was));
    assert!(!split_from(&names(&["f2:side:e6", "f2:end#2"]), &was));
    assert!(!split_from(&names(&["f2:end@f5.1", "f2:side:e5"]), &was));
}
