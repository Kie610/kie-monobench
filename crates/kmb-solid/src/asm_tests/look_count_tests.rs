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

/// 新しく作る矩形状パターンのデータ(`source` は並べる物の欄、`rest` は並べ方。方向 1 の個数は
/// パラメータ `n`)。CLI・MCP から作る時と同じ既定を入れる。
fn new_grid(source: &serde_json::Value, rest: &serde_json::Value) -> serde_json::Value {
    let mut d = json!({"count": "n", "spacing": "8 mm", "spacing2": "8 mm"});
    for part in [source, rest] {
        for (key, v) in part.as_object().unwrap() {
            d[key] = v.clone();
        }
    }
    let desc = registry().descriptor(LINEAR_PATTERN).unwrap();
    desc.fill_create_defaults(&mut d);
    d
}

/// 面 `face` の縁の辺の端の、真ん中(XY。0.1 mm に丸める)。
fn middle(b: &Bench, h: kmb_core::ShapeHandle, face: &str) -> [i64; 2] {
    let mut edges = b.k.edges(h).unwrap();
    edges.extend(b.k.arc_edges(h).unwrap());
    let ends: Vec<_> = edges
        .iter()
        .filter(|e| e.faces.iter().any(|f| f == face))
        .flat_map(|e| [e.a, e.b])
        .collect();
    assert!(!ends.is_empty(), "{face} の縁");
    [0, 1].map(|i| {
        let sum: f64 = ends.iter().map(|p| p[i]).sum();
        (sum / ends.len() as f64 * 10.0).round() as i64
    })
}

/// 高さ 9 mm の平らな上の面のうち、`at`(0.1 mm)に真ん中がある物の名前。
fn top_at(b: &Bench, h: kmb_core::ShapeHandle, at: [i64; 2]) -> String {
    let tops = b.k.faces(h).unwrap().into_iter().filter(|f| {
        f.planar
            .is_some_and(|p| p.normal[2] > 0.99 && (p.point[2] - 9.0).abs() < 1e-6)
    });
    let names: Vec<_> = tops.map(|f| f.name).collect();
    let found = names.iter().find(|f| middle(b, h, f) == at);
    found
        .unwrap_or_else(|| panic!("{at:?} の上の面: {names:?}"))
        .clone()
}

/// 並べ方ごとの、欄と、試す写しの段(元から見た方向 1・方向 2 の何番目か)。
fn layouts() -> [(serde_json::Value, [i64; 2]); 3] {
    [
        (json!({"symmetric": true}), [1, 0]),
        (json!({"count2": "2"}), [1, 1]),
        (
            json!({"symmetric": true, "count2": "2", "symmetric2": true}),
            [-1, -1],
        ),
    ]
}

/// 確かめること(両側・格子・両側の格子。機能のパターンと、写しを元と足し合わせるボディのパターン):
/// 方向 1 の個数を増やす・減らす・戻すの後も、1 つの写しの上の面に付けた外観と、同じ写しの縦の辺に
/// 掛けたフィレットが、同じ位置の写しに残る
#[test]
fn looks_and_fillets_stay_on_the_copy_at_the_same_place() {
    for (rest, step) in layouts() {
        for bodies in [false, true] {
            let mut d = DocBuilder::new();
            d.param("n", "3");
            let boss = [0.0, 0.0, 4.0, 4.0];
            let plate = block(&mut d, "板", [-40.0, -20.0, 80.0, 40.0], 5.0, 0.0);
            let source = if bodies {
                block(&mut d, "ピン", boss, 9.0, 0.0)
            } else {
                let s = rect_sketch(&mut d, SketchPlane::Xy, boss[0], boss[1], boss[2], boss[3]);
                let e = Extrude {
                    profile: Some(s),
                    distance: "9 mm".into(),
                    operation: Operation::Join,
                    target: Some(plate),
                    ..Default::default()
                };
                d.feature(EXTRUDE, "ボス", e)
            };
            let source_data = if bodies {
                json!({"kind": "bodies", "bodies": [source.0]})
            } else {
                json!({"feature": source.0})
            };
            let data = new_grid(&source_data, &rest);
            d.feature(LINEAR_PATTERN, "パターン", data);
            let root = if bodies { source } else { plate };
            let mut b = Bench::new(d.finish("個数と位置"));
            b.recompute();
            let at = step.map(|s| s * 80 + 20);
            let h = b.shape(root);
            let top = top_at(&b, h, at);
            // 試す写しの、X と Y のいちばん小さい角の縦の辺
            let corner = [at[0] as f64 / 10.0 - 2.0, at[1] as f64 / 10.0 - 2.0];
            let edges = b.k.edges(h).unwrap();
            let on = |p: [f64; 3]| (0..2).all(|i| (p[i] - corner[i]).abs() < 1e-6);
            let edge = edges.iter().find(|e| on(e.a) && on(e.b)).unwrap();
            let tip = b.doc.data().features.last().unwrap().id;
            let fillet = kmb_core::Edit::Insert {
                type_id: crate::FILLET.into(),
                name: "角".into(),
                data: json!({"target": tip.0, "rows": [{"radius": "1 mm", "edges": [
                    {"kind": "edge", "feature": tip.0, "faces": edge.faces}]}]}),
            };
            let id = b.doc.apply_edits("フィレット", vec![fillet]).unwrap()[0];
            paint(&mut b, |looks| {
                looks.set_body(root, Some("赤"));
                looks.set_face(root, &top, Some("緑"), None);
            });
            for n in [3, 4, 2, 3] {
                set_count(&mut b, n);
                assert_ok(&b.report);
                let case = format!("{rest} ボディ {bodies} 個数 {n}");
                let all = shown(&b);
                assert_eq!(except(&all[&root], "赤"), [(top.as_str(), "緑")], "{case}");
                let h = b.shape(root);
                // 丸めた角の面は写しの端にあるので、真ん中が 1 辺 4 mm の写しの中かで見る
                let near = |p: [i64; 2]| (0..2).all(|i| (p[i] - at[i]).abs() < 25);
                assert!(
                    near(middle(&b, h, &top)),
                    "{case}: {:?}",
                    middle(&b, h, &top)
                );
                let names = b.k.face_names(h).unwrap();
                let round = names.iter().find(|f| f.starts_with(&format!("f{}:", id.0)));
                let round = middle(&b, h, round.unwrap_or_else(|| panic!("{case}: {names:?}")));
                assert!(near(round), "{case}: {round:?}");
            }
        }
    }
}

/// 確かめること(写しを別のボディにするボディのパターン。両側・格子・両側の格子): 方向 1 の個数を
/// 増やす・減らす・戻すの後も、写しを分けたボディと、パターンのボディ(写し 1)に付けた外観が、
/// 同じ位置のボディに残る。増えた写しは分けられて、元のボディの外観になる
#[test]
fn split_copies_stay_at_the_same_place() {
    for (rest, step) in layouts() {
        let mut d = DocBuilder::new();
        d.param("n", "3");
        let source = block(&mut d, "ピン", [0.0, 0.0, 4.0, 4.0], 9.0, 0.0);
        // ボディが 1 つなら、画面は番号だけで保存する
        let bodies = json!({"kind": "bodies", "bodies": source.0, "separate": true});
        let p = d.feature(LINEAR_PATTERN, "パターン", new_grid(&bodies, &rest));
        let mut b = Bench::new(d.finish("個数と位置"));
        b.recompute();
        split(&mut b, p);
        let place = |b: &Bench| -> BTreeMap<FeatureId, [i64; 2]> {
            let all = visible_bodies(b.doc.data(), &b.reg, &b.report).into_iter();
            all.map(|(id, h)| {
                let min = b.k.bounds(h).unwrap().0;
                (id, [min[0], min[1]].map(|v| (v / 8.0).round() as i64))
            })
            .collect()
        };
        let before = place(&b);
        let painted = *before.iter().find(|(_, at)| **at == step).unwrap().0;
        paint(&mut b, |looks| {
            looks.set_body(source, Some("赤"));
            looks.set_body(p, Some("青"));
            looks.set_body(painted, Some("緑"));
        });
        let own = before[&p];
        for n in [3, 4, 2, 4] {
            set_count(&mut b, n);
            if n == 4 {
                let cx = Context {
                    selected: Some(p),
                    ..Context::new(b.doc.data(), &b.report, &b.reg, &b.k)
                };
                if !MirrorCommands.notes(&cx, p).is_empty() {
                    split(&mut b, p);
                }
            }
            let at = place(&b);
            let case = format!("{rest} 個数 {n}: {at:?}");
            let mut places: Vec<_> = at.values().collect();
            places.sort();
            places.dedup();
            assert_eq!(places.len(), at.len(), "同じ位置に 2 つ無い {case}");
            assert_eq!(at[&p], own, "{case}");
            for (id, was) in &before {
                assert!(at.get(id).is_none_or(|now| now == was), "{id} {case}");
            }
            for (root, faces) in shown(&b) {
                let want = match at[&root] {
                    x if x == step => "緑",
                    x if x == own => "青",
                    _ => "赤",
                };
                assert_eq!(except(&faces, want), [], "{root} {case}");
            }
        }
    }
}

/// 確かめること: 写しを別のボディにした格子で、方向 1 を 1 個に減らすと、方向 2 の 1 段目の写しが
/// パターンのボディになる。その写しを分けたボディの機能は重ねて出さずに理由を言って止まり、個数を
/// 戻すと元の位置に戻る
#[test]
fn a_split_copy_that_became_the_body_of_the_pattern_is_not_shown_twice() {
    let mut d = DocBuilder::new();
    d.param("n", "2");
    let source = block(&mut d, "ピン", [0.0, 0.0, 4.0, 4.0], 9.0, 0.0);
    let bodies = json!({"kind": "bodies", "bodies": source.0, "separate": true});
    let data = new_grid(&bodies, &json!({"count2": "2"}));
    let p = d.feature(LINEAR_PATTERN, "パターン", data);
    let mut b = Bench::new(d.finish("個数と位置"));
    b.recompute();
    let copies = split(&mut b, p);
    let places = |b: &Bench| {
        let all = visible_bodies(b.doc.data(), &b.reg, &b.report).into_iter();
        let mut v: Vec<_> = all
            .map(|(_, h)| b.k.bounds(h).unwrap().0.map(|v| (v / 8.0).round() as i64)[..2].to_vec())
            .collect();
        v.sort();
        v
    };
    assert_eq!(places(&b), [[0, 0], [0, 1], [1, 0], [1, 1]]);
    set_count(&mut b, 1);
    assert_eq!(places(&b), [[0, 0], [0, 1]]);
    let Some(kmb_core::FeatureStatus::Error { message }) = b.report.feature(copies[0]) else {
        panic!("{:?}", b.report.feature(copies[0]));
    };
    assert!(message.contains("写し (0, 1) は"), "{message}");
    let cx = Context::new(b.doc.data(), &b.report, &b.reg, &b.k);
    let notes = MirrorCommands.notes(&cx, p).join("\n");
    assert!(
        notes.contains("写し (0, 1)・(1, 1) のボディの機能は止まって"),
        "{notes}"
    );
    set_count(&mut b, 2);
    assert_ok(&b.report);
    assert_eq!(places(&b), [[0, 0], [0, 1], [1, 0], [1, 1]]);
}

/// 確かめること: 呼び方の印(`copies_by_step`)の無い、前の版の形で保存した文書は、並べた順の番号の
/// 面の名前と同じ外観で開き、保存しても印が付かない。写しのボディの機能も同じ位置の写しを読む
#[test]
fn a_document_saved_without_the_mark_keeps_its_copy_names() {
    let mut d = DocBuilder::new();
    let source = block(&mut d, "ピン", [0.0, 0.0, 4.0, 4.0], 9.0, 0.0);
    let line = json!({"kind": "bodies", "bodies": [source.0], "spacing": "8 mm", "count": "2",
        "symmetric": true, "spacing2": "8 mm", "count2": "2"});
    let p = d.feature(LINEAR_PATTERN, "パターン", line.clone());
    let apart = block(&mut d, "別のピン", [0.0, 50.0, 4.0, 4.0], 9.0, 0.0);
    let mut split = line.clone();
    split["bodies"] = json!([apart.0]);
    split["separate"] = json!(true);
    let q = d.feature(LINEAR_PATTERN, "分けるパターン", split);
    let old = json!({"of": q.0, "index": 4, "source": apart.0, "at": 4});
    let copy = d.feature(PATTERN_COPY, "写しのボディ", old);
    let mut b = Bench::new(d.finish("前の版の文書"));
    // 並べた順: 方向 1 を負の側から先に進め、元は数えない
    let order = [[-1, 0], [1, 0], [-1, 1], [0, 1], [1, 1]];
    let face = |i: usize| format!("f{}:end@f{}.{i}", source.0, p.0);
    paint(&mut b, |looks| {
        looks.set_face(source, &face(3), Some("緑"), None)
    });
    let text = b.doc.to_json();
    assert!(!text.contains("copies_by_step"), "{text}");
    b.doc = Document::from_json(&text).unwrap();
    b.recompute();
    assert_eq!(
        b.doc.data().feature(p).unwrap().data,
        line,
        "開いても変わらない"
    );
    let h = b.shape(source);
    for (i, step) in order.iter().enumerate() {
        assert_eq!(
            middle(&b, h, &face(i + 1)),
            step.map(|s| s * 80 + 20),
            "{i}"
        );
    }
    assert_eq!(
        except(&shown(&b)[&source], "なし"),
        [(face(3).as_str(), "緑")]
    );
    // 写し 4 は (0, 1)
    let min = b.bounds(copy).0;
    assert!(
        min[0].abs() < 1e-3 && (min[1] - 58.0).abs() < 1e-3,
        "{min:?}"
    );
}
