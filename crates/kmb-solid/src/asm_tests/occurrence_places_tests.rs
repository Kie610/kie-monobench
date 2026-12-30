//! 同じ部品をいくつも置いた時に、ジョイント・網の読み込み・ブラウザのボディ・面の名前・規格部品・
//! 切り取り・すきまの確認が、置いた場所ごとに効くか(出現の読み方は kmb-core、置き方は kmb-asm)。

use super::*;
use kmb_asm::occurrence::{self, source_of};
use kmb_asm::{NEW_FASTENER, PLACE_OCCURRENCE, interferences_with};

/// 操作 `id` を引数 `args`・選んだ面 `picked` で流し、変更なら適用して計算し直す。
pub(super) fn run(
    t: &mut Bench,
    id: &str,
    args: serde_json::Value,
    picked: Option<&FacePick>,
) -> Vec<FeatureId> {
    let cx = Context {
        args: &args,
        picked,
        ..t.cx()
    };
    let Some(Ok(Outcome::Change { label, edits })) = AsmCommands.run(id, &cx) else {
        panic!("{id} が変更を返さない");
    };
    let made = t.doc.apply_edits(&label, edits).unwrap();
    t.recompute();
    made
}

/// 部品 `name` にボディ `bodies` を入れる(親は `parent`)。部品の番号を返す。
pub(super) fn part(t: &mut Bench, name: &str, bodies: Vec<FeatureId>, parent: Option<u64>) -> u64 {
    let id = t.doc.alloc_group_id();
    let mut components = t.doc.data().components.clone();
    components.push(Component {
        id,
        name: name.into(),
        parent,
        bodies,
    });
    t.doc
        .apply(Transaction::new(
            "部品",
            vec![Op::SetComponents { components }],
        ))
        .unwrap();
    t.recompute();
    id
}

/// 機能を 1 つ足して計算し直す。
pub(super) fn insert(
    t: &mut Bench,
    type_id: &str,
    name: &str,
    data: serde_json::Value,
) -> FeatureId {
    let id = t.doc.alloc_feature_id();
    t.doc
        .apply(Transaction::new(
            name,
            vec![Op::InsertFeature {
                index: None,
                entry: kmb_core::FeatureEntry {
                    id,
                    type_id: type_id.into(),
                    name: name.into(),
                    data,
                    suppressed: false,
                    pin_bodies: false,
                },
            }],
        ))
        .unwrap();
    t.recompute();
    id
}

/// 出現の部品の最初のボディ(置いた順)。
fn placed_bodies(t: &Bench, src: u64) -> Vec<FeatureId> {
    let data = t.doc.data();
    occurrence::occurrences_of(data, src)
        .into_iter()
        .map(|c| data.component(c).unwrap().bodies[0])
        .collect()
}

/// 入れ子の部品(引き出しと、その中の取っ手)を 3 つ置き、3 つ目の取っ手の上にピンを合わせる
/// ジョイントで載せると、ピンは 3 つ目の取っ手に載り、元や 2 つ目へは移らない。元の取っ手を高く
/// しても 3 つ目の上に付いて行き、保存して開き直しても同じ所にある。
#[test]
fn a_joint_on_the_third_drawer_stays_on_the_third() {
    let mut b = DocBuilder::new();
    let a = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    let knob = block(&mut b, "つまみ", [10.0, 5.0, 5.0, 5.0], 4.0, 10.0);
    let pin = block(&mut b, "ピン", [200.0, 0.0, 2.0, 2.0], 6.0, 0.0);
    let mut t = Bench::new(b.finish("机"));
    let knob_root = body_root(t.doc.data(), &t.reg, knob);
    let top = part(&mut t, "引き出し", vec![a], None);
    let inner = part(&mut t, "取っ手", vec![knob_root], Some(top));
    part(&mut t, "ピン", vec![pin], None);
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": top, "count": 2}),
        None,
    );
    let data = t.doc.data();
    let third = occurrence::occurrences_of(data, top)[1];
    let kid = data.child_components(Some(third))[0].id;
    assert_eq!(source_of(data, kid), Some(inner));
    let knob3 = data.component(kid).unwrap().bodies[0];
    // 3 つ目の引き出しは x = 80 から。取っ手の上の面は x = 90〜95、z = 14
    let face = FacePick {
        feature: knob3,
        face: t.face_facing(knob3, [0.0, 0.0, 1.0]),
    };
    let center = |p: &SnapPick, c: [f64; 3]| near(p.frame.origin, c);
    let to = t
        .snap_choices("to", &face)
        .into_iter()
        .find(|p| center(p, [92.5, 7.5, 14.0]))
        .expect("3 つ目の取っ手の上の面の真ん中");
    let under = FacePick {
        feature: pin,
        face: t.face_facing(pin, [0.0, 0.0, -1.0]),
    };
    let from = t
        .snap_choices("from", &under)
        .into_iter()
        .find(|p| center(p, [201.0, 1.0, 0.0]))
        .expect("ピンの底の真ん中");
    t.snap_joint(&from, &to).unwrap();
    let on = |t: &Bench, z: f64| {
        let (lo, hi) = t.bounds(pin);
        near(lo, [91.5, 6.5, z]) && near(hi, [93.5, 8.5, z + 6.0])
    };
    assert!(on(&t, 14.0), "{:?}", t.bounds(pin));
    // 元の取っ手を高くすると、3 つ目の取っ手の上に付いて行く
    let mut d = t.doc.data().feature(knob_root).unwrap().data.clone();
    d["distance"] = json!("7 mm");
    t.doc
        .apply(Transaction::new(
            "高さ",
            vec![Op::SetFeatureData {
                id: knob_root,
                data: d,
            }],
        ))
        .unwrap();
    t.recompute();
    assert!(on(&t, 17.0), "{:?}", t.bounds(pin));
    // 保存して開き直しても同じ所
    let mut again = Bench::new(Document::from_json(&t.doc.to_json()).unwrap());
    again.recompute();
    assert!(on(&again, 17.0), "{:?}", again.bounds(pin));
}

/// 網で読み込んだボディの部品を 2 つ置くと、置いた場所ごとに網のボディが出て、ブラウザの部品ごとの
/// ボディも 1 つずつ数える。元のボディに穴を開けると、穴の面(穴の機能の名前の面)が置いた場所
/// ごとに出る(3D のビューで機能の面を色で示す時に、全部の場所で示せる)。
#[test]
fn meshes_body_counts_and_new_faces_follow_every_occurrence() {
    // 網の立方体を読み込む
    let dir = std::env::temp_dir().join(format!("occ-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cube.stl");
    let mut bytes = Vec::new();
    kmb_io_stl::write_binary(&[kmb_contract::kernel::mesh_cube()], &mut bytes).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let mut b = DocBuilder::new();
    let e = block(&mut b, "脚", [0.0, 0.0, 30.0, 20.0], 10.0, 0.0);
    // 後で元の脚に開ける穴の形(5 mm 角)
    let s = rect_sketch(&mut b, SketchPlane::Xy, 10.0, 5.0, 5.0, 5.0);
    let mut t = Bench::new(b.finish("机"));
    // 網のボディを持てるカーネル(SMLib と網の組)
    t.k = kmb_bundle::kernel();
    t.recompute();
    let args = json!({"path": path});
    let cx = Context {
        args: &args,
        ..t.cx()
    };
    let ex = kmb_core::Extensions(vec![std::sync::Arc::new(
        kmb_cad_import_step::mesh::ImportMeshCommands,
    )]);
    let Ok(Outcome::Change { label, edits }) =
        ex.run(kmb_cad_import_step::mesh::IMPORT_MESH_FILE, &cx)
    else {
        panic!("網を読めない");
    };
    let mesh = t.doc.apply_edits(&label, edits).unwrap()[0];
    t.recompute();
    let _ = std::fs::remove_dir_all(&dir);
    let legs = part(&mut t, "脚", vec![e], None);
    let cube = part(&mut t, "立方体", vec![mesh], None);
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": cube, "count": 2}),
        None,
    );
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": legs, "count": 2}),
        None,
    );
    let (lo0, hi0) = t.bounds(mesh);
    for (i, o) in placed_bodies(&t, cube).into_iter().enumerate() {
        let h = t.shape(o);
        assert_eq!(
            t.k.body_kind(h).unwrap(),
            kmb_core::kernel::BodyKind::Mesh,
            "{i}"
        );
        let (lo, _) = t.k.bounds(h).unwrap();
        // 元の幅と隙間ずつ横に並ぶ
        let dx = (hi0[0] - lo0[0] + occurrence::GAP) * (i + 1) as f64;
        assert!(near(lo, [lo0[0] + dx, lo0[1], lo0[2]]), "{i}: {lo:?}");
        let m = t.k.mesh(h, 0.05).unwrap();
        let x = m
            .positions
            .iter()
            .map(|p| p[0] as f64)
            .fold(f64::MAX, f64::min);
        assert!((x - lo[0]).abs() < 1e-4, "網も置いた場所: {x} {lo:?}");
    }
    // ブラウザ: 部品ごとにボディ 1 つ、見えているボディは脚 3 と立方体 3
    let data = t.doc.data();
    for c in [legs, cube]
        .into_iter()
        .chain(occurrence::occurrences_of(data, legs))
        .chain(occurrence::occurrences_of(data, cube))
    {
        assert_eq!(data.component_bodies(c).len(), 1, "{c}");
    }
    assert_eq!(t.cx().visible_bodies().len(), 6);
    // 元の脚に穴(上から 5 mm 角の切り取り)を開けると、置いた場所ごとに穴の面が出る
    let hole = insert(
        &mut t,
        EXTRUDE,
        "穴",
        serde_json::to_value(Extrude {
            profile: Some(s),
            distance: "10 mm".into(),
            operation: Operation::Cut,
            target: Some(e),
            ..Default::default()
        })
        .unwrap(),
    );
    for (i, o) in std::iter::once(e)
        .chain(placed_bodies(&t, legs))
        .enumerate()
    {
        let h = t.shape(o);
        let walls: Vec<_> =
            t.k.faces(h)
                .unwrap()
                .into_iter()
                .filter(|f| kmb_core::face_feature(&f.name) == Some(hole))
                .collect();
        assert_eq!(walls.len(), 4, "{i}: {walls:?}");
        let x = 40.0 * i as f64;
        assert!(
            walls.iter().all(|f| {
                // 面の平面の上の 1 点(truck は切った道具の面の点を出すので、穴の縁から少し外れる)。
                // 置いた場所の間は 40 mm なので、1 mm の幅で場所を見分けられる
                let p = f.planar.as_ref().unwrap().point;
                (x + 9.0..=x + 16.0).contains(&p[0])
            }),
            "{i}: 穴の面は置いた場所の穴: {walls:?}"
        );
    }
}

/// 30×20×8 の板に M3 の通し穴 2 つ(中心 (8, 10) と (22, 10))。板は部品「板」。
fn holed_plate() -> (Bench, FeatureId, u64) {
    let mut b = DocBuilder::new();
    let s = rect_sketch(&mut b, SketchPlane::Xy, 0.0, 0.0, 30.0, 20.0);
    let plate = b.feature(
        EXTRUDE,
        "板",
        Extrude {
            profile: Some(s),
            distance: "8 mm".into(),
            ..Default::default()
        },
    );
    let mut hs = kmb_samples::sample::SketchBuilder::new(SketchPlane::face(
        plate,
        format!("f{}:end", plate.0),
    ));
    let o = hs.fixed_point(0.0, 0.0);
    let p1 = hs.point_from(o, "8 mm", "10 mm", [8.0, 10.0]);
    let p2 = hs.point_from(o, "22 mm", "10 mm", [22.0, 10.0]);
    let sk = b.feature(kmb_sketch::SKETCH, "穴の位置", hs.build());
    let hole = b.feature(
        HOLE,
        "穴",
        Hole {
            points: vec![kmb_core::PointId(p1.0), kmb_core::PointId(p2.0)],
            diameter: "3.4 mm".into(),
            ..Hole::new(plate, sk)
        },
    );
    let mut t = Bench::new(b.finish("板とボルト"));
    t.recompute();
    let root = body_root(t.doc.data(), &t.reg, hole);
    let c = part(&mut t, "板", vec![root], None);
    (t, hole, c)
}

/// 板の上の面(ボディ `body`)の穴の口に、M3 のボルトを挿す。挿したボルトのボディを返す。
fn bolt(t: &mut Bench, body: FeatureId) -> Vec<FeatureId> {
    let top = FacePick {
        feature: body,
        face: t.face_facing(body, [0.0, 0.0, 1.0]),
    };
    let args = json!({"face": top.face});
    let cx = Context {
        args: &args,
        picked: Some(&top),
        ..t.cx()
    };
    let handles = AsmCommands.handles(NEW_FASTENER, &cx).expect("手順がある");
    let holes: Vec<serde_json::Value> =
        handles[1].choices.iter().map(|c| c.value.clone()).collect();
    assert_eq!(holes.len(), 2);
    let made = run(
        t,
        NEW_FASTENER,
        json!({"face": top.face, "holes": holes}),
        Some(&top),
    );
    made[1..].to_vec()
}

/// 板を 2 つ置き(元と、x = 40 の 2 つ目)、2 つ目の穴にボルトを挿すと、ボルトは 2 つ目の穴に
/// だけ入り、元の板の部品にも、ほかの置いた板にも足されない。元の穴に挿したボルトも元にだけ入る。
#[test]
fn bolts_go_only_into_the_occurrence_they_were_put_in() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let placed = placed_bodies(&t, c);
    let xs = |t: &Bench, bolts: &[FeatureId]| -> Vec<f64> {
        let mut xs: Vec<f64> = bolts
            .iter()
            .map(|b| {
                let (lo, hi) = t.bounds(*b);
                (lo[0] + hi[0]) / 2.0
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let second = bolt(&mut t, placed[0]);
    let got = xs(&t, &second);
    assert!(
        got.len() == 2 && (got[0] - 48.0).abs() < 1e-3 && (got[1] - 62.0).abs() < 1e-3,
        "2 つ目の穴だけ: {got:?}"
    );
    let first = bolt(&mut t, hole);
    let got = xs(&t, &first);
    assert!(
        (got[0] - 8.0).abs() < 1e-3 && (got[1] - 22.0).abs() < 1e-3,
        "元の穴だけ: {got:?}"
    );
    // ボルトは 4 本だけ。元の板の部品と、置いた板の部品のボディは板 1 つのまま
    let data = t.doc.data();
    let fasteners = visible_bodies(data, &t.reg, &t.report)
        .into_iter()
        .filter(|(id, _)| {
            data.feature(body_root(data, &t.reg, *id))
                .is_some_and(|f| f.type_id == kmb_asm::FASTENER_BODY)
        })
        .count();
    assert_eq!(fasteners, 4);
    for p in std::iter::once(c).chain(occurrence::occurrences_of(data, c)) {
        assert_eq!(data.component(p).unwrap().bodies.len(), 1, "{p}");
    }
    // 3 つ目の板(x = 80)には穴の口にボルトが無い
    let third = t.bounds(placed[1]);
    assert!(
        visible_bodies(data, &t.reg, &t.report)
            .iter()
            .filter(|(id, _)| !placed.contains(id) && *id != body_root(data, &t.reg, hole))
            .all(|(_, h)| t.k.bounds(*h).unwrap().1[0] < third.0[0]),
        "3 つ目の板に何も挿さっていない"
    );
}

/// 台を、同じ柱の部品を 3 か所(元 x = 5、出現 x = 15・25)に置いて切り取ると、道具に選んだ柱の
/// 置き場所ごとに削れる(柱を残しても使い切っても)。
#[test]
fn cutting_with_every_occurrence_removes_at_every_place() {
    for keep in [true, false] {
        let mut b = DocBuilder::new();
        let plate = block(&mut b, "台", [0.0, 0.0, 40.0, 30.0], 5.0, 0.0);
        let post = block(&mut b, "柱", [5.0, 5.0, 4.0, 4.0], 10.0, 0.0);
        let mut t = Bench::new(b.finish("組立"));
        t.recompute();
        let post_root = body_root(t.doc.data(), &t.reg, post);
        let c = part(&mut t, "柱", vec![post_root], None);
        run(
            &mut t,
            PLACE_OCCURRENCE,
            json!({"part": c, "count": 2, "x": 10, "y": 0}),
            None,
        );
        let mut tools = vec![post];
        tools.extend(placed_bodies(&t, c));
        insert(
            &mut t,
            BOOLEAN,
            "柱で切る",
            serde_json::to_value(BooleanFeature {
                target: plate,
                tool: tools,
                operation: Operation::Cut,
                keep_tools: keep,
            })
            .unwrap(),
        );
        let root = body_root(t.doc.data(), &t.reg, plate);
        let v = t.k.volume(t.shape(root)).unwrap();
        assert!(
            (v - (40.0 * 30.0 * 5.0 - 3.0 * 4.0 * 4.0 * 5.0)).abs() < 1e-6,
            "残す {keep}: {v}"
        );
    }
}

/// 2 枚の壁を足した入り隅の両方の壁から 0.3 mm 離して置いた箱は、「一致した面を含める」すきまの
/// 確認でも、触れている・重なっているとは出ない。片方の壁に付けると、その壁と面で接すると出る。
#[test]
fn a_box_kept_off_both_walls_of_a_corner_is_not_touching() {
    for (gap, touching) in [(0.3, false), (0.0, true)] {
        let mut b = DocBuilder::new();
        let wall_x = block(&mut b, "壁", [0.0, 0.0, 50.0, 5.0], 20.0, 0.0);
        let wall_y = block(&mut b, "壁2", [0.0, 0.0, 5.0, 50.0], 20.0, 0.0);
        let x = 5.0 + gap;
        let item = block(&mut b, "箱", [x, 5.3, 10.0, 10.0], 10.0, 0.0);
        let mut t = Bench::new(b.finish("入り隅"));
        t.recompute();
        insert(
            &mut t,
            BOOLEAN,
            "壁を足す",
            serde_json::to_value(BooleanFeature {
                target: wall_x,
                tool: vec![wall_y],
                operation: Operation::Join,
                keep_tools: false,
            })
            .unwrap(),
        );
        let item_root = body_root(t.doc.data(), &t.reg, item);
        let wall = body_root(t.doc.data(), &t.reg, wall_x);
        part(&mut t, "箱", vec![item_root], None);
        part(&mut t, "壁", vec![wall], None);
        let (c, failed) = interferences_with(&t.cx(), true);
        assert!(failed.is_empty(), "{failed:?}");
        if touching {
            assert!(
                c.len() == 1 && c[0].touch && (c[0].area - 100.0).abs() < 1e-6,
                "{c:?}"
            );
        } else {
            assert!(c.is_empty(), "すきま {gap}: {c:?}");
        }
    }
}

/// 板の穴の円筒の面(機能 `body` の形の、穴の機能 `hole` が作った円筒の面)の名前。
fn hole_wall(t: &Bench, body: FeatureId, hole: FeatureId) -> String {
    let root = body_root(t.doc.data(), &t.reg, body);
    t.k.faces(t.shape(root))
        .unwrap()
        .into_iter()
        .find(|f| kmb_core::face_feature(&f.name) == Some(hole) && f.planar.is_none())
        .expect("穴の円筒の面")
        .name
}

/// 見えているボディごとのねじの印(3D のビューがねじ山の陰影を付ける所)の、始まりの点の x。
fn thread_xs(t: &Bench) -> std::collections::BTreeMap<FeatureId, Vec<f64>> {
    let data = t.doc.data();
    let shown: Vec<kmb_interchange::ShownBody> = visible_bodies(data, &t.reg, &t.report)
        .into_iter()
        .map(|(last, h)| (last, h, body_root(data, &t.reg, last)))
        .collect();
    let marks: Vec<_> = data
        .features
        .iter()
        .filter_map(|f| {
            let Some(kmb_core::FeatureStatus::Ok { outputs, .. }) = t.report.feature(f.id) else {
                return None;
            };
            let m = <kmb_interchange::ThreadMarks as kmb_core::Payload>::from_value(
                outputs.get(kmb_interchange::THREAD_MARKS_OUTPUT)?,
            )?;
            let made = match outputs.get("body") {
                Some(kmb_core::Value::Shape(h)) => Some(*h),
                _ => None,
            };
            Some((body_root(data, &t.reg, f.id), made, m))
        })
        .collect();
    let sources: Vec<kmb_interchange::MarkSource<'_>> =
        marks.iter().map(|(r, h, m)| (*r, *h, m)).collect();
    let cx = kmb_core::Context::new(data, &t.report, &t.reg, &t.k);
    kmb_interchange::marks_by_body(&cx, &shown, &sources)
        .into_iter()
        .map(|(last, m)| {
            let mut xs: Vec<f64> = m.iter().map(|k| k.start[0]).collect();
            xs.sort_by(f64::total_cmp);
            (body_root(data, &t.reg, last), xs)
        })
        .collect()
}

/// 板を 2 つ置き、元の板の穴にねじ(属性のみ)を付けると、ねじ山の陰影は置いた全部の板の、同じ穴に
/// 出る。2 つ目の板の穴の面に付けても同じ(ねじは部品の形の一部なので、置いた場所ごとに変えない)。
#[test]
fn a_thread_on_one_placed_plate_shows_on_every_placed_plate() {
    for on_second in [false, true] {
        let (mut t, hole, c) = holed_plate();
        run(
            &mut t,
            PLACE_OCCURRENCE,
            json!({"part": c, "count": 2}),
            None,
        );
        let placed = placed_bodies(&t, c);
        let at = if on_second { placed[0] } else { hole };
        let face = hole_wall(&t, at, hole);
        let thread = insert(
            &mut t,
            kmb_cad_hole::THREAD,
            "ねじ",
            json!({"target": at.0, "face": face, "size": "M4"}),
        );
        assert!(
            matches!(
                t.report.feature(thread),
                Some(kmb_core::FeatureStatus::Ok { .. })
            ),
            "{:?}",
            t.report.feature(thread)
        );
        let marks = thread_xs(&t);
        let root = body_root(t.doc.data(), &t.reg, hole);
        for (body, x) in [(root, 0.0), (placed[0], 40.0), (placed[1], 80.0)] {
            let xs = marks.get(&body).cloned().unwrap_or_default();
            assert!(
                xs.len() == 1
                    && ((xs[0] - x - 8.0).abs() < 1e-6 || (xs[0] - x - 22.0).abs() < 1e-6),
                "2 つ目に付けた {on_second}、x = {x} の板: {marks:?}"
            );
        }
    }
}

/// 板を 2 つ置いて穴にねじ(属性のみ)を付け、1 つ目の置き場所を独立した部品にしても、ねじ山の陰影は
/// 同じ穴に 1 つずつ残る。後から元のねじを消すと、独立させた板の陰影だけが残る。
#[test]
fn an_independent_plate_keeps_the_thread_marks_it_showed() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let placed = placed_bodies(&t, c);
    let face = hole_wall(&t, hole, hole);
    let thread = insert(
        &mut t,
        kmb_cad_hole::THREAD,
        "ねじ",
        json!({"target": hole.0, "face": face, "size": "M4"}),
    );
    let before = thread_xs(&t);
    assert_eq!(before.len(), 3, "{before:?}");
    let own = t.doc.data().component_of(placed[0]).unwrap().id;
    run(
        &mut t,
        kmb_asm::DETACH_OCCURRENCE,
        json!({"part": own}),
        None,
    );
    let after = thread_xs(&t);
    assert_eq!(after.len(), 3, "{before:?} → {after:?}");
    for (body, xs) in &before {
        let now = &after[body];
        assert!(
            now.len() == 1 && (now[0] - xs[0]).abs() < 1e-6,
            "{before:?} → {after:?}"
        );
    }
    t.doc
        .apply(Transaction::new(
            "ねじを消す",
            vec![Op::RemoveFeature { id: thread }],
        ))
        .unwrap();
    t.recompute();
    let left: Vec<FeatureId> = thread_xs(&t).into_keys().collect();
    assert_eq!(left, vec![placed[0]]);
}

/// 部品 `body` を独立させ、置いた全部の板のねじ山の陰影が、独立させる前と同じ穴に残ることを確かめる。
/// 確かめた後は元に戻さない。
fn detach_keeps_every_thread(t: &mut Bench, body: FeatureId) {
    let before = thread_xs(t);
    let own = t.doc.data().component_of(body).unwrap().id;
    run(t, kmb_asm::DETACH_OCCURRENCE, json!({"part": own}), None);
    assert!(
        t.report
            .features
            .iter()
            .all(|r| matches!(r.status, kmb_core::FeatureStatus::Ok { .. })),
        "{:?}",
        t.report.features
    );
    let after = thread_xs(t);
    let same = before.len() == after.len()
        && before.iter().all(|(b, xs)| {
            let now = after.get(b).map(Vec::as_slice).unwrap_or_default();
            now.len() == xs.len() && now.iter().zip(xs).all(|(a, x)| (a - x).abs() < 1e-6)
        });
    assert!(same, "{before:?} → {after:?}");
}

/// 2 つ目の板の穴の面に直に付けたねじは、2 つ目を独立させても、元と 3 つ目の板に残る。続けて 3 つ目を
/// 独立させても残る。独立させた板のねじを消しても、元とほかの板の陰影は消えない。独立は 1 回の
/// 取り消しで戻る。
#[test]
fn a_thread_put_on_the_independent_plate_stays_on_the_other_plates() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let placed = placed_bodies(&t, c);
    let face = hole_wall(&t, placed[0], hole);
    let thread = insert(
        &mut t,
        kmb_cad_hole::THREAD,
        "ねじ",
        json!({"target": placed[0].0, "face": face, "size": "M4", "length": "5 mm"}),
    );
    assert_eq!(thread_xs(&t).len(), 3);
    let count = t.doc.data().features.len();
    detach_keeps_every_thread(&mut t, placed[0]);
    assert!(t.doc.undo());
    t.recompute();
    assert_eq!(t.doc.data().features.len(), count);
    assert_eq!(thread_xs(&t).len(), 3);
    detach_keeps_every_thread(&mut t, placed[0]);
    // 元に残したねじは、呼びも長さも付けた物と同じ
    let kept = t.doc.data().features.last().unwrap();
    assert_eq!(kept.type_id, kmb_cad_hole::THREAD);
    assert_eq!(kept.data["size"], json!("M4"));
    assert_eq!(kept.data["length"], json!("5 mm"));
    detach_keeps_every_thread(&mut t, placed[1]);
    t.doc
        .apply(Transaction::new(
            "ねじを消す",
            vec![Op::RemoveFeature { id: thread }],
        ))
        .unwrap();
    t.recompute();
    let left: Vec<FeatureId> = thread_xs(&t).into_keys().collect();
    let root = body_root(t.doc.data(), &t.reg, hole);
    assert_eq!(left, vec![root, placed[1]]);
}

/// 2 つ目の板のねじを隣の穴へ並べて写した時も、2 つ目を独立させた後に、どの板にもねじが 2 つずつ残る。
#[test]
fn a_patterned_thread_on_the_independent_plate_stays_on_the_other_plates() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let placed = placed_bodies(&t, c);
    let face = hole_wall(&t, placed[0], hole);
    let thread = insert(
        &mut t,
        kmb_cad_hole::THREAD,
        "ねじ",
        json!({"target": placed[0].0, "face": face, "size": "M4"}),
    );
    // もう 1 つの穴のある側へ 14 mm
    let first = thread_xs(&t)[&placed[0]][0];
    let toward = if first < 55.0 { 1.0 } else { -1.0 };
    insert(
        &mut t,
        kmb_cad_pattern::LINEAR_PATTERN,
        "ねじを並べる",
        json!({"feature": [thread.0], "direction": [toward, 0.0, 0.0], "count": "2", "spacing": "14 mm"}),
    );
    let marks = thread_xs(&t);
    assert!(
        marks.len() == 3 && marks.values().all(|xs| xs.len() == 2),
        "{marks:?}"
    );
    detach_keeps_every_thread(&mut t, placed[0]);
}

/// 元の板をほかのボディに結合した後でも、2 つ目を独立させると、残る 3 つ目の板のねじは消えない。
/// 結合したボディには、独立させる前と同じくねじを付けない。
#[test]
fn a_thread_stays_on_the_last_placed_plate_when_the_first_was_joined_away() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let placed = placed_bodies(&t, c);
    let face = hole_wall(&t, placed[0], hole);
    insert(
        &mut t,
        kmb_cad_hole::THREAD,
        "ねじ",
        json!({"target": placed[0].0, "face": face, "size": "M4"}),
    );
    let mut rect = kmb_samples::sample::SketchBuilder::new(SketchPlane::Xy);
    let o = rect.fixed_point(-10.0, 0.0);
    rect.rectangle(o, "12 mm", "20 mm", [-10.0, 0.0, 2.0, 20.0]);
    let rect = rect.build();
    // 元の板の左の縁に重ねた台へ、元の板を足す
    let sketch = insert(
        &mut t,
        kmb_sketch::SKETCH,
        "台のスケッチ",
        serde_json::to_value(rect).unwrap(),
    );
    let base = insert(
        &mut t,
        EXTRUDE,
        "台",
        json!({"profile": sketch.0, "distance": "8 mm"}),
    );
    insert(
        &mut t,
        BOOLEAN,
        "台に足す",
        serde_json::to_value(BooleanFeature {
            target: base,
            tool: vec![hole],
            operation: Operation::Join,
            keep_tools: false,
        })
        .unwrap(),
    );
    let shown: Vec<FeatureId> = thread_xs(&t).into_keys().collect();
    assert_eq!(shown, placed, "結合した元には出ていない");
    detach_keeps_every_thread(&mut t, placed[0]);
}

/// 元の板の上の面を赤に、ボディをアルミにすると、置いた 2 つの板も 3MF に赤い面で書き、質量も
/// アルミで数える(出現は元の部品の材料と色に従う)。
#[test]
fn placed_plates_take_the_face_color_and_the_material_of_the_part() {
    let (mut t, hole, c) = holed_plate();
    run(
        &mut t,
        PLACE_OCCURRENCE,
        json!({"part": c, "count": 2}),
        None,
    );
    let root = body_root(t.doc.data(), &t.reg, hole);
    let top = t.face_facing(root, [0.0, 0.0, 1.0]);
    let mut looks = kmb_look::appearance::of(t.doc.data());
    looks.set_face(root, &top, Some("赤"), None);
    let mut materials = kmb_look::material::of(t.doc.data());
    materials.set(root, Some("アルミ"));
    let ops = vec![
        t.doc.data().section_op(&looks).unwrap(),
        t.doc.data().section_op(&materials).unwrap(),
    ];
    t.doc.apply(Transaction::new("色と材料", ops)).unwrap();
    t.recompute();
    let out = kmb_io_stl::ExportCommands.run(kmb_io_stl::EXPORT_3MF, &t.cx());
    let Some(Ok(Outcome::File { contents, .. })) = out else {
        panic!("3MF を書けない");
    };
    let model = kmb_io_stl::threemf::unzip_part(&contents, "3D/3dmodel.model").unwrap();
    let model = String::from_utf8(model).unwrap();
    let red: Vec<usize> = model
        .split("<object ")
        .skip(1)
        .map(|o| o.matches(" p1=").count())
        .collect();
    assert!(
        red.len() == 3 && red[0] > 0 && red.iter().all(|n| *n == red[0]),
        "赤い三角形の数: {red:?}"
    );
    let masses: Vec<f64> = kmb_asm::mass_rows(&t.cx())
        .iter()
        .filter(|r| r.kind == "部品")
        .map(|r| r.value.mass)
        .collect();
    assert!(
        masses.len() == 3 && masses.iter().all(|m| (m - masses[0]).abs() < 1e-6),
        "{masses:?}"
    );
}
