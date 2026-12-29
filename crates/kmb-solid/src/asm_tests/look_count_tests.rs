//! 個数をパラメータの式で決めたパターンで、個数を増やす・減らす・戻すの後も、写しの外観が元と合う。
//! 試験の組立と道具は親(`asm_tests`)のものを使う。

use super::*;
use kmb_cad_pattern::{CIRCULAR_PATTERN, LINEAR_PATTERN, PATTERN_COPY, SPLIT_COPIES};
use std::collections::BTreeMap;

/// 個数がパラメータ `n` の、1 方向の矩形状と、一周の円形状のパターン(`source` は並べる物の欄)。
fn patterns(source: serde_json::Value) -> [(&'static str, serde_json::Value); 2] {
    let with = |rest: serde_json::Value| {
        let mut d = source.clone();
        d["count"] = json!("n");
        for (key, v) in rest.as_object().unwrap() {
            d[key] = v.clone();
        }
        d
    };
    [
        (LINEAR_PATTERN, with(json!({"spacing": "8 mm"}))),
        (CIRCULAR_PATTERN, with(json!({"origin": [0.0, 0.0, 0.0]}))),
    ]
}

fn paint(b: &mut Bench, f: impl FnOnce(&mut kmb_look::appearance::Appearances)) {
    let mut looks = kmb_look::appearance::of(b.doc.data());
    f(&mut looks);
    let op = b.doc.data().section_op(&looks).unwrap();
    b.doc.apply(Transaction::new("外観", vec![op])).unwrap();
}

/// 個数のパラメータを `n` にして計算し直す(止まる写しのボディの機能があってよい)。
fn set_count(b: &mut Bench, n: usize) {
    let id = b.doc.data().params[0].id;
    let expr = n.to_string();
    let op = Op::SetParamExpr { id, expr };
    b.doc.apply(Transaction::new("個数", vec![op])).unwrap();
    b.report = b.doc.recompute(&b.reg, &*b.k);
}

/// 見えているボディごと(最初に作った機能)の、面の名前と塗る外観。面の外観が先、無ければボディの外観。
fn shown(b: &Bench) -> BTreeMap<FeatureId, BTreeMap<String, String>> {
    let data = b.doc.data();
    let looks = kmb_look::appearance::resolved(data, &b.reg);
    visible_bodies(data, &b.reg, &b.report)
        .into_iter()
        .map(|(id, h)| {
            let root = body_root(data, &b.reg, id);
            let body = looks.appearance_of(data, root).unwrap_or("なし");
            let on: BTreeMap<_, _> = looks.live_faces(data, root).collect();
            let faces = b.k.face_names(h).unwrap().into_iter().map(|f| {
                let name = on.get(&f).map_or(body, |n| n.as_str()).to_string();
                (f, name)
            });
            (root, faces.collect())
        })
        .collect()
}

/// `faces` のうち外観が `name` でない面(面の名前の順)。
fn except<'a>(faces: &'a BTreeMap<String, String>, name: &str) -> Vec<(&'a str, &'a str)> {
    faces
        .iter()
        .filter(|(_, n)| *n != name)
        .map(|(f, n)| (f.as_str(), n.as_str()))
        .collect()
}

/// 確かめること(機能のパターンと、写しを元と足し合わせるボディのパターン。矩形状と円形状):
/// - 増えた写しの面は、前からの写しと同じくボディの外観になる
/// - 元の面に付けた外観は、個数を変えても元の面にだけ出る(前からの写しにも増えた写しにも付かない)
/// - 写しの面に付けた外観は、個数を変えてもその写しに出て、個数を減らしてから戻しても出る
#[test]
fn added_copies_in_one_body_look_like_the_copies_before() {
    for bodies in [false, true] {
        for i in 0..2 {
            let mut d = DocBuilder::new();
            d.param("n", "3");
            // 円形状でも写し同士が重ならない位置(原点から 20 mm)に置く
            let boss = [20.0, 0.0, 4.0, 4.0];
            let plate = block(&mut d, "板", [-30.0, -30.0, 90.0, 60.0], 5.0, 0.0);
            let source = if bodies {
                block(&mut d, "ピン", boss, 9.0, 0.0)
            } else {
                let s = rect_sketch(&mut d, SketchPlane::Xy, boss[0], boss[1], boss[2], boss[3]);
                d.feature(
                    EXTRUDE,
                    "ボス",
                    Extrude {
                        profile: Some(s),
                        distance: "9 mm".into(),
                        operation: Operation::Join,
                        target: Some(plate),
                        ..Default::default()
                    },
                )
            };
            let (kind, data) = patterns(if bodies {
                json!({"kind": "bodies", "bodies": [source.0]})
            } else {
                json!({"feature": source.0})
            })[i]
                .clone();
            let p = d.feature(kind, "パターン", data);
            let root = if bodies { source } else { plate };
            let mut b = Bench::new(d.finish("個数と外観"));
            let of_source = format!("f{}:end", source.0);
            let of_copy = |i: usize| match bodies {
                true => format!("f{}:end@f{}.{i}", source.0, p.0),
                false => format!("f{}@{i}:end", source.0),
            };
            paint(&mut b, |looks| {
                looks.set_body(root, Some("赤"));
                looks.set_face(root, &of_source, Some("青"), None);
                looks.set_face(root, &of_copy(2), Some("緑"), None);
            });
            for n in [3, 6, 2, 3] {
                set_count(&mut b, n);
                assert_ok(&b.report);
                let all = shown(&b);
                let faces = &all[&root];
                let case = format!("{kind} ボディ {bodies} 個数 {n}: {faces:?}");
                for i in 1..n {
                    assert!(faces.contains_key(&of_copy(i)), "写し {i} がある {case}");
                }
                assert!(!faces.contains_key(&of_copy(n)), "{case}");
                let copy = of_copy(2);
                let mut want = vec![(of_source.as_str(), "青")];
                if n > 2 {
                    want.push((copy.as_str(), "緑"));
                }
                want.sort();
                assert_eq!(except(faces, "赤"), want, "{case}");
            }
        }
    }
}

/// まだボディになっていない写しを、1 つずつ別のボディに分ける。足した写しのボディの機能を返す。
fn split(b: &mut Bench, pattern: FeatureId) -> Vec<FeatureId> {
    let cx = Context {
        selected: Some(pattern),
        ..Context::new(b.doc.data(), &b.report, &b.reg, &b.k)
    };
    let Some(Ok(Outcome::Change { label, edits })) = MirrorCommands.run(SPLIT_COPIES, &cx) else {
        panic!("写しを分けられない");
    };
    let added = b.doc.apply_edits(&label, edits).unwrap();
    b.recompute();
    added
}

/// 確かめること(写しを別のボディにするボディのパターン。矩形状と円形状):
/// - 個数を増やして分けた写しのボディは、前からの写しと同じく元のボディの外観になる
/// - 元の面に付けた外観は、前からの写しにも増えた写しにも付かない
/// - 写しにだけ付けたボディと面の外観は、個数を増やす・減らす・戻すの後もその写しだけに出る
#[test]
fn added_copies_in_their_own_bodies_look_like_the_copies_before() {
    for i in 0..2 {
        let mut d = DocBuilder::new();
        d.param("n", "3");
        let source = block(&mut d, "ピン", [20.0, 0.0, 4.0, 4.0], 9.0, 0.0);
        let (kind, data) =
            patterns(json!({"kind": "bodies", "bodies": [source.0], "separate": true}))[i].clone();
        let p = d.feature(kind, "パターン", data);
        let mut b = Bench::new(d.finish("個数と外観"));
        b.recompute();
        let painted = split(&mut b, p)[0];
        let of_source = format!("f{}:end", source.0);
        let of_copy = format!("f{}:start@f{}.2", source.0, p.0);
        paint(&mut b, |looks| {
            looks.set_body(source, Some("赤"));
            looks.set_face(source, &of_source, Some("青"), None);
            looks.set_body(painted, Some("緑"));
            looks.set_face(painted, &of_copy, Some("黄"), None);
        });
        for n in [3, 5, 2, 5] {
            set_count(&mut b, n);
            let have = b.doc.data().features.iter();
            // 写し 1 はパターンのボディ、写し 2 からは写しのボディの機能
            if have.filter(|f| f.type_id == PATTERN_COPY).count() + 2 < n {
                assert_eq!(split(&mut b, p).len(), 2, "増えた写しは 2 つ");
            }
            let all = shown(&b);
            let case = format!("{kind} 個数 {n}: {all:?}");
            assert_eq!(all.len(), n, "{case}");
            assert_eq!(all.contains_key(&painted), n > 2, "{case}");
            for (root, faces) in &all {
                let (body, face) = if *root == source {
                    ("赤", vec![(of_source.as_str(), "青")])
                } else if *root == painted {
                    ("緑", vec![(of_copy.as_str(), "黄")])
                } else {
                    ("赤", vec![])
                };
                assert_eq!(except(faces, body), face, "{root} {case}");
            }
        }
    }
}
