//! 確かめること: 前の寸法・輪郭・抑制を変えた後も、後の機能とボディの名前・材料が同じ所に残る。
//! 分割で残す側、押し出しと切り取りで選ぶ領域、前の丸めの半径、パターンの写しの面にあけた穴、
//! 隣の面が分かれた丸め、幾つにも割った切れ端、同じ所に重なる写しのボディ、抑制したパターンの写しを試す。

use kmb_core::kernel::P3;
use kmb_core::{FacePick, FeatureId, FeatureStatus, Op, ShapeHandle, Transaction, Value};
use kmb_session::{Headless, Picks};
use serde_json::{Value as Json, json};

const SKETCH: &str = "cad.sketch@1";
const EXTRUDE: &str = "solid.extrude@1";
const FILLET: &str = "solid.fillet@1";
const SPLIT: &str = "solid.split@1";
const MOVE: &str = "solid.move@1";
const LINEAR: &str = "solid.linear_pattern@1";
const CIRCULAR: &str = "solid.circular_pattern@1";
const MIRROR: &str = "solid.mirror@1";

/// 分割・面が分かれた形・写しの組み立ては、truck では作れない。
macro_rules! needs_smlib {
    () => {
        if kmb_bundle::KernelKind::from_env() == kmb_bundle::KernelKind::Truck {
            kmb_contract::skip!("truck は平面での分割と、同じ平面で接する形のブーリアンを作れない");
        }
    };
}

/// 四角 `[x0, y0, x1, y1]` を並べたスケッチ。番号は四角の順に決まるので、動かしても辺の名前は変わらない。
fn rects(plane: Json, list: &[[f64; 4]]) -> Json {
    let mut entities = Vec::new();
    for (k, [x0, y0, x1, y1]) in list.iter().enumerate() {
        let id = |i: usize| k * 8 + i + 1;
        for (i, (x, y)) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().enumerate() {
            entities.push(json!({"type": "point", "id": id(i), "x": x, "y": y}));
        }
        for i in 0..4 {
            entities
                .push(json!({"type": "line", "id": id(4 + i), "a": id(i), "b": id((i + 1) % 4)}));
        }
    }
    json!({"plane": plane, "entities": entities, "constraints": []})
}
fn xy() -> Json {
    json!({"kind": "xy"})
}

struct Work(Headless);
impl Work {
    fn new() -> Self {
        Work(Headless::new(kmb_bundle::modules()))
    }
    fn add(&mut self, kind: &str, data: Json) -> FeatureId {
        self.0.add_feature(kind, None, data).unwrap()
    }
    fn op(&mut self, op: Op) {
        self.0.apply(Transaction::new("直す", vec![op])).unwrap();
    }
    fn set(&mut self, id: FeatureId, data: Json) {
        self.op(Op::SetFeatureData { id, data });
    }
    /// 機能のデータの欄を 1 つだけ替える
    fn field(&mut self, id: FeatureId, key: &str, v: Json) {
        let mut data = self.0.doc().data().feature(id).unwrap().data.clone();
        data[key] = v;
        self.set(id, data);
    }
    fn suppress(&mut self, id: FeatureId, suppressed: bool) {
        self.op(Op::SetSuppressed { id, suppressed });
    }
    fn plate(&mut self, r: &[[f64; 4]], h: f64) -> (FeatureId, FeatureId) {
        let s = self.add(SKETCH, rects(xy(), r));
        let e = self.add(
            EXTRUDE,
            json!({"profile": s.0, "distance": format!("{h} mm")}),
        );
        (s, e)
    }
    fn body(&self, id: FeatureId) -> Result<ShapeHandle, String> {
        match self.0.report().feature(id) {
            Some(FeatureStatus::Ok { outputs, .. }) => match outputs.get("body") {
                Some(Value::Shape(h)) => Ok(*h),
                v => Err(format!("ボディでない {v:?}")),
            },
            Some(FeatureStatus::Error { message }) => Err(message.clone()),
            other => Err(format!("{other:?}")),
        }
    }
    fn bounds(&self, id: FeatureId) -> Result<[P3; 2], String> {
        let (a, b) = self.0.kernel().bounds(self.body(id)?).unwrap();
        Ok([a, b].map(|p| p.map(|v| (v * 100.0).round() / 100.0)))
    }
    fn volume(&self, id: FeatureId) -> Result<f64, String> {
        Ok(self.0.kernel().volume(self.body(id)?).unwrap())
    }
    /// 名前に `part` を含む面の外形
    fn faces(&self, id: FeatureId, part: &str) -> Vec<(String, [P3; 2])> {
        let Ok(h) = self.body(id) else { return vec![] };
        let mesh = self.0.kernel().mesh(h, 0.01).unwrap();
        let mut out: std::collections::BTreeMap<String, [P3; 2]> = Default::default();
        for (t, f) in mesh.triangles.iter().zip(&mesh.triangle_faces) {
            let n = &mesh.face_names[*f as usize];
            if !n.contains(part) {
                continue;
            }
            let r = out
                .entry(n.clone())
                .or_insert([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]]);
            for p in t.map(|i| mesh.positions[i as usize].map(f64::from)) {
                for i in 0..3 {
                    r[0][i] = r[0][i].min(p[i]);
                    r[1][i] = r[1][i].max(p[i]);
                }
            }
        }
        out.into_iter()
            .map(|(n, r)| (n, r.map(|p| p.map(|v| (v * 100.0).round() / 100.0))))
            .collect()
    }
    fn edge(&self, id: FeatureId, on: P3) -> Json {
        let mut edges = self.0.kernel().edges(self.body(id).unwrap()).unwrap();
        let len = |a: P3, b: P3| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
        edges.retain(|e| (len(e.a, on) + len(on, e.b) - len(e.a, e.b)).abs() < 1e-6);
        assert_eq!(edges.len(), 1, "{on:?} を通る縁");
        json!({"kind": "edge", "feature": id.0, "faces": edges[0].faces})
    }
    fn fillet(&mut self, id: FeatureId, on: P3, r: &str) -> FeatureId {
        let e = self.edge(id, on);
        self.add(
            FILLET,
            json!({"target": id.0, "rows": [{"edges": [e], "radius": r}]}),
        )
    }
    /// スケッチの中で点 `at` を含む領域の名前
    fn region(&self, id: FeatureId, at: [f64; 2]) -> String {
        let Some(FeatureStatus::Ok { outputs, .. }) = self.0.report().feature(id) else {
            panic!()
        };
        let faces = kmb_core::kernel::ProfileFaces::from_value(&outputs["faces"]).unwrap();
        let f = faces
            .faces
            .iter()
            .find(|f| kmb_core::kernel::point_in_polygon(at, &f.region.outer.polyline()));
        f.expect("点を含む領域").key.clone()
    }
}

/// 見えているボディの名前・材料・x の範囲(名前の順)。
type Shown = (String, String, [f64; 2]);

fn shown(list: &[(&str, &str, [f64; 2])]) -> Vec<Shown> {
    let own = |(n, m, x): &(&str, &str, [f64; 2])| (n.to_string(), m.to_string(), *x);
    by_name(list.iter().map(own).collect())
}

fn by_name(mut list: Vec<Shown>) -> Vec<Shown> {
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

impl Work {
    /// ボディ `id` に名前と材料を付ける。
    fn label(&mut self, id: FeatureId, name: &str, material: &str) {
        let data = self.0.doc().data();
        let root = kmb_core::body_root(data, &self.0.modules().registry, id);
        let mut materials = kmb_look::material::of(data);
        materials.set(root, Some(material));
        let material = data.section_op(&materials).unwrap();
        let name = Some(name.to_string());
        self.op(Op::RenameBody { root, name });
        self.op(material);
    }

    /// ボディ `id` の名前と材料。
    fn look(&self, id: FeatureId) -> (String, String) {
        let (data, reg) = (self.0.doc().data(), &self.0.modules().registry);
        let root = kmb_core::body_root(data, reg, id);
        let name = kmb_core::body_labels(data, reg, &[id]).remove(0);
        (name, kmb_look::material::material_of(data, reg, root))
    }

    /// 見えているボディ。
    fn shown(&self) -> Vec<Shown> {
        let (data, reg) = (self.0.doc().data(), &self.0.modules().registry);
        let bodies = kmb_core::visible_bodies(data, reg, self.0.report());
        let out = bodies.iter().map(|(id, _)| {
            let (name, material) = self.look(*id);
            let [a, b] = self.bounds(*id).unwrap();
            (name, material, [a[0], b[0]])
        });
        by_name(out.collect())
    }

    /// 機能 `id` が自分で作った面全部の外形。
    fn made(&self, id: FeatureId) -> Result<[P3; 2], String> {
        self.body(id)?;
        let all = self.faces(id, &format!("f{}:", id.0));
        let all = all
            .iter()
            .filter(|(n, _)| n.starts_with(&format!("f{}:", id.0)));
        Ok(
            all.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |r, (_, b)| {
                [
                    [0, 1, 2].map(|i| r[0][i].min(b[0][i])),
                    [0, 1, 2].map(|i| r[1][i].max(b[1][i])),
                ]
            }),
        )
    }

    /// 機能 `id` のすぐ後に付いた分割の残り。
    fn rest(&self, id: FeatureId) -> FeatureId {
        let f = self.0.doc().data().features.iter();
        f.filter(|f| f.type_id == "solid.split_part@1")
            .find(|f| f.data["of"] == json!(id.0))
            .unwrap()
            .id
    }
}

#[test]
fn the_chosen_side_of_a_split_stays_when_the_sizes_change() {
    needs_smlib!();
    let mut w = Work::new();
    let (_, low) = w.plate(&[[0., 0., 30., 30.]], 10.0);
    let (_, tall) = w.plate(&[[40., 0., 70., 30.]], 30.0);
    let top = json!({"kind": "face", "feature": low.0, "face": format!("f{}:end", low.0)});
    let up = w.add(SPLIT, json!({"body": tall.0, "plane_ref": top}));
    let down = w.rest(up);
    w.label(up, "上", "アルミ");
    w.label(down, "下", "真鍮");
    for h in [10., 20., 5., 10.] {
        w.field(low, "distance", json!(format!("{h} mm")));
        let z = |id| w.bounds(id).map(|[a, b]| [a[2], b[2]]);
        assert_eq!((z(up), z(down)), (Ok([h, 30.]), Ok([0., h])));
        let own = |n: &str, m: &str| (n.to_string(), m.to_string());
        assert_eq!(w.look(up), own("上", "アルミ"));
        assert_eq!(w.look(down), own("下", "真鍮"));
    }
}

#[test]
fn a_body_keeps_its_name_and_material_when_profiles_are_dropped_or_reordered() {
    needs_smlib!();
    let mut w = Work::new();
    let squares = [[0., 0., 10., 10.], [20., 0., 30., 10.], [40., 0., 50., 10.]];
    let s = w.add(SKETCH, rects(xy(), &squares));
    let k = [5., 25., 45.].map(|x| w.region(s, [x, 5.]));
    let e = w.add(
        EXTRUDE,
        json!({"profile": s.0, "regions": k, "distance": "10 mm"}),
    );
    let middle = w.faces(e, ":end").into_iter().find(|f| f.1[0][0] == 20.);
    let middle = json!({"kind": "face", "feature": e.0, "face": middle.unwrap().0});
    let cap = json!({
        "source": "faces", "faces": [middle], "distance": "4 mm", "operation": "join", "target": e.0,
    });
    let cap = w.add(EXTRUDE, cap);
    w.label(cap, "脚", "アルミ");
    let rows: [(&[usize], [f64; 2]); 5] = [
        (&[1, 2], [20., 50.]),
        (&[2, 1, 0], [0., 50.]),
        (&[0, 1], [0., 30.]),
        (&[1], [20., 30.]),
        (&[0, 1, 2], [0., 50.]),
    ];
    for (pick, x) in rows {
        let keys: Vec<&String> = pick.iter().map(|i| &k[*i]).collect();
        w.field(e, "regions", json!(keys));
        assert_eq!(w.shown(), shown(&[("脚", "アルミ", x)]), "{pick:?}");
        let at = w.made(cap).map(|[a, b]| [a[0], b[0]]);
        assert_eq!(at, Ok([20., 30.]), "{pick:?}");
    }
    // 乗せた相手の領域を外すと、別の脚へ移らずに止まる
    w.field(e, "regions", json!([k[0], k[2]]));
    let why = w.body(cap).unwrap_err();
    assert!(why.contains("どれか決まらない"), "{why}");
    assert_eq!(w.shown(), shown(&[("脚", "アルミ", [0., 50.])]));
}

#[test]
fn a_later_fillet_stays_on_its_edges_when_an_earlier_radius_changes() {
    needs_smlib!();
    let mut w = Work::new();
    let (_, p) = w.plate(&[[0., 0., 40., 30.]], 10.0);
    let corner = w.fillet(p, [0., 0., 5.], "3 mm");
    let front = w.fillet(corner, [20., 0., 10.], "1 mm");
    let right = w.fillet(front, [40., 15., 10.], "1 mm");
    for r in [3., 8., 15., 3.] {
        let rows = w.0.doc().data().feature(corner).unwrap().data["rows"].clone();
        let mut rows = rows;
        rows[0]["radius"] = json!(format!("{r} mm"));
        w.field(corner, "rows", rows);
        // 前の丸めに続く手前の上の縁(続く縁も一緒)と、右の上の縁
        assert_eq!(w.made(front), Ok([[0., 0., 9.], [40., 30., 10.]]), "{r}");
        let edge = format!("f{}:f{}:end|f{}:side:e5", front.0, p.0, p.0);
        assert_eq!(w.faces(front, &edge)[0].1, [[r, 0., 9.], [40., 1., 10.]]);
        let side = format!("f{}:f{}:end|f{}:side:e6", right.0, p.0, p.0);
        assert_eq!(w.faces(right, &side)[0].1, [[39., 1., 9.], [40., 30., 10.]]);
    }
}

/// 板の上のボス(20 × 20、高さ 15 mm)を x に 3 つ並べ、上の面を奥行きに貫く幅 2 mm の溝を x = `slot` に
/// 切った形。返すのはパターン・溝のスケッチ・溝の切り取り。
fn bosses(w: &mut Work, bodies: bool) -> [FeatureId; 3] {
    let (_, plate) = w.plate(&[[0., 0., 160., 30.]], 5.0);
    let s = w.add(SKETCH, rects(xy(), &[[5., 5., 25., 25.]]));
    let mut boss = json!({"profile": s.0, "distance": "15 mm"});
    if !bodies {
        boss["operation"] = json!("join");
        boss["target"] = json!(plate.0);
    }
    let boss = w.add(EXTRUDE, boss);
    let mut pattern = json!({
        "direction": [1, 0, 0], "spacing": "30 mm", "count": "3", "copies_by_step": true,
    });
    if bodies {
        pattern["kind"] = json!("bodies");
        pattern["bodies"] = json!([boss.0]);
    } else {
        pattern["feature"] = json!([boss.0]);
    }
    let pattern = w.add(LINEAR, pattern);
    let slot = w.add(SKETCH, slot_at(-50.));
    let cut = json!({
        "profile": slot.0, "distance": "100 mm", "operation": "cut", "target": pattern.0,
        "start": "offset", "start_offset": "10 mm",
    });
    let cut = w.add(EXTRUDE, cut);
    [pattern, slot, cut]
}

fn slot_at(x: f64) -> Json {
    rects(xy(), &[[x, -10., x + 2., 60.]])
}

impl Work {
    /// 写し 1(x = 35〜55)の上の面。
    fn top_of_copy(&self, id: FeatureId) -> String {
        let tops = self.faces(id, ":end").into_iter();
        let top = tops.filter(|(_, r)| r[0][2] == 15. && r[0][0] == 35.);
        top.map(|(n, _)| n).next().unwrap()
    }
}

#[test]
fn a_hole_on_a_pattern_copy_stays_on_that_copy_when_its_face_is_divided() {
    needs_smlib!();
    for bodies in [false, true] {
        let mut w = Work::new();
        let [pattern, slot, cut] = bosses(&mut w, bodies);
        let face = w.top_of_copy(cut);
        let pick = FacePick { feature: cut, face };
        let picks = Picks {
            selected: Some(cut),
            picked: Some(&pick),
            ..Picks::default()
        };
        let at = json!({"point": [42., 12., 15.]});
        assert!(w.0.run_with("cad.hole_on_face", &picks, None, &at).is_ok());
        let hole = w.0.doc().data().features.last().unwrap().id;
        // 直径 5 mm の穴の x の範囲
        let x = |w: &Work| w.made(hole).map(|[a, b]| [a[0], b[0]]);
        // 溝を写し 1 の穴の右・左・端、ほかの写しに掛ける
        for s in [48., 36., 34., 10., 66., -50.] {
            w.set(slot, slot_at(s));
            assert_eq!(x(&w), Ok([39.5, 44.5]), "ボディの並び {bodies}・溝 {s}");
        }
        // 面が分かれたまま間隔を変えても、穴は写し 1 に付いて行く
        w.set(slot, slot_at(50.));
        for (spacing, left) in [(33., 42.5), (48., 57.5), (30., 39.5)] {
            w.field(pattern, "spacing", json!(format!("{spacing} mm")));
            assert_eq!(
                x(&w),
                Ok([left, left + 5.]),
                "ボディの並び {bodies}・間隔 {spacing}"
            );
        }
    }
}

#[test]
fn a_sketch_from_a_face_corner_stays_when_its_face_is_divided() {
    needs_smlib!();
    let mut w = Work::new();
    let [_, slot, cut] = bosses(&mut w, false);
    let face = w.top_of_copy(cut);
    let body = w.body(cut).unwrap();
    let origin = kmb_sketch::default_origin(w.0.kernel().as_ref(), body, &face);
    let plane = json!({"kind": "face", "feature": cut.0, "face": face, "origin": origin});
    let s = w.add(SKETCH, rects(plane, &[[4., 4., 8., 8.]]));
    let join = json!({"profile": s.0, "distance": "3 mm", "operation": "join", "target": cut.0});
    let pin = w.add(EXTRUDE, join);
    let was = w.made(pin);
    assert!(
        was.as_ref().is_ok_and(|[a, b]| a[0] > 35. && b[0] < 55.),
        "{was:?}"
    );
    w.set(slot, slot_at(44.));
    assert_eq!(w.made(pin), was);
    // 原点の角ごと削られると、どこから測るか決まらないので止まる
    w.set(
        slot,
        rects(xy(), &[[44., -10., 46., 60.], [30., -10., 36., 60.]]),
    );
    let why = w.body(s).map(|_| ()).unwrap_err();
    assert!(why.contains("切れ端で、スケッチの原点"), "{why}");
    w.set(slot, slot_at(-50.));
    assert_eq!(w.made(pin), was);
}

#[test]
fn a_fillet_stays_on_its_edge_when_a_neighbouring_face_is_divided() {
    needs_smlib!();
    let mut w = Work::new();
    let (_, p) = w.plate(&[[0., 0., 40., 30.]], 20.0);
    // 手前の壁を上下に分ける横の溝。z = -30 では板に掛からない
    let groove = |z: f64| rects(json!({"kind": "yz"}), &[[-5., z, 3., z + 2.]]);
    let s = w.add(SKETCH, groove(-30.));
    let cut = json!({
        "profile": s.0, "distance": "200 mm", "direction": "symmetric", "operation": "cut",
        "target": p.0,
    });
    let cut = w.add(EXTRUDE, cut);
    let top = w.fillet(cut, [20., 0., 20.], "1 mm");
    w.set(s, groove(10.));
    let bottom = w.fillet(top, [20., 0., 0.], "1 mm");
    for z in [10., 5., 15., -30., 10.] {
        w.set(s, groove(z));
        assert_eq!(w.made(top), Ok([[0., 0., 19.], [40., 1., 20.]]), "溝 {z}");
        assert_eq!(w.made(bottom), Ok([[0., 0., 0.], [40., 1., 1.]]), "溝 {z}");
    }
    // 上の縁ごと削り取られたら、溝の縁へ移らずに止まる
    w.set(s, groove(18.5));
    assert!(w.body(top).is_err());
}

#[test]
fn pieces_of_a_body_split_many_times_keep_their_names_when_the_length_changes() {
    needs_smlib!();
    let mut w = Work::new();
    let (s, p) = w.plate(&[[0., 0., 80., 20.]], 10.0);
    let names = ["一", "二", "三"];
    let metals = ["アルミ", "真鍮", "銅"];
    let mut body = p;
    for (k, x) in [20., 40., 60.].into_iter().enumerate() {
        body = w.add(
            SPLIT,
            json!({"body": body.0, "origin": [x, 0, 0], "normal": [1, 0, 0]}),
        );
        let rest = w.rest(body);
        w.label(rest, names[k], metals[k]);
    }
    w.label(body, "端", "樹脂");
    for l in [80., 100., 65., 80.] {
        w.set(s, rects(xy(), &[[0., 0., l, 20.]]));
        let want = [
            ("一", "アルミ", [0., 20.]),
            ("二", "真鍮", [20., 40.]),
            ("三", "銅", [40., 60.]),
            ("端", "樹脂", [60., l]),
        ];
        assert_eq!(w.shown(), shown(&want), "長さ {l}");
    }
    // 最後の平面に届かない長さでは、残った切れ端は自分の名前のまま
    w.set(s, rects(xy(), &[[0., 0., 50., 20.]]));
    let want = [
        ("一", "アルミ", [0., 20.]),
        ("二", "真鍮", [20., 40.]),
        ("端", "樹脂", [40., 50.]),
    ];
    assert_eq!(w.shown(), shown(&want));
}

#[test]
fn a_piece_keeps_its_material_when_the_cut_profile_is_chosen_again() {
    needs_smlib!();
    let mut w = Work::new();
    let (_, p) = w.plate(&[[0., 0., 80., 20.]], 10.0);
    let s = w.add(
        SKETCH,
        rects(xy(), &[[20., -5., 25., 25.], [50., -5., 55., 25.]]),
    );
    let k = [22., 52.].map(|x| w.region(s, [x, 5.]));
    let cut = json!({
        "profile": s.0, "regions": k, "distance": "100 mm", "direction": "symmetric",
        "operation": "cut", "target": p.0,
    });
    let cut = w.add(EXTRUDE, cut);
    let right = w.add(
        SPLIT,
        json!({"body": cut.0, "origin": [40, 0, 0], "normal": [1, 0, 0]}),
    );
    let left = w.rest(right);
    w.label(right, "右", "アルミ");
    w.label(left, "左", "真鍮");
    let want = shown(&[("左", "真鍮", [0., 40.]), ("右", "アルミ", [40., 80.])]);
    for (pick, volumes) in [
        (vec![&k[1]], [8000., 7000.]),
        (vec![&k[0]], [7000., 8000.]),
        (vec![&k[1], &k[0]], [7000., 7000.]),
    ] {
        w.field(cut, "regions", json!(pick));
        assert_eq!(w.shown(), want);
        let got = [left, right].map(|id| w.volume(id).unwrap().round());
        assert_eq!(got, volumes);
    }
}

/// 板 A と、同じ所に重ねた写し C(面の名前も同じ)。後の機能の付いた C の面を選ぶと、先にある機能の
/// 相手は C の面になり、A の同じ名前の面にはならない。
#[test]
fn a_face_of_an_overlapping_copy_is_not_taken_from_the_source_body() {
    needs_smlib!();
    // 割る平面・押し出しの先・穴を止める面。選んだ面の高さが、できた形の z に出る
    let cases = [
        ("cad.split_plane", json!({"plane": "face"})),
        ("cad.extrude_to_face", json!({})),
        ("cad.hole_to_face", json!({})),
    ];
    for (action, args) in cases {
        let mut w = Work::new();
        let (_, a) = w.plate(&[[0., 0., 40., 30.]], 10.0);
        let c = w.add(MOVE, json!({"body": a.0, "x": "0 mm", "copy": true}));
        let (_, tall) = w.plate(&[[60., 0., 90., 30.]], 30.0);
        // A の最後の段は C より後ろ、C の最後の段は相手を選ぶ機能より後ろ
        let a2 = w.fillet(a, [0., 0., 5.], "1 mm");
        let user = match action {
            "cad.split_plane" => w.add(SPLIT, json!({"body": tall.0, "normal": [0, 0, 1]})),
            "cad.extrude_to_face" => {
                let s = w.add(SKETCH, rects(xy(), &[[100., 0., 110., 10.]]));
                w.add(EXTRUDE, json!({"profile": s.0, "distance": "3 mm"}))
            }
            _ => {
                let s = json!({
                    "plane": {"kind": "xy"}, "offset": "30 mm", "constraints": [],
                    "entities": [{"type": "point", "id": 1, "x": 75, "y": 15}],
                });
                let s = w.add(SKETCH, s);
                let hole = json!({
                    "target": tall.0, "sketch": s.0, "diameter": "5 mm", "depth": "3 mm",
                    "tip": "flat",
                });
                w.add("solid.hole@1", hole)
            }
        };
        let c2 = w.fillet(c, [40., 0., 5.], "1 mm");
        // 角の丸めは、それぞれ自分のボディにだけ掛かる
        let corner = 40. * 30. * 10. - 10. * (1. - std::f64::consts::FRAC_PI_4);
        for id in [a2, c2] {
            assert!((w.volume(id).unwrap() - corner).abs() < 0.01);
        }
        let pick = FacePick {
            feature: c2,
            face: format!("f{}:end", a.0),
        };
        let picks = Picks {
            selected: Some(user),
            picked: Some(&pick),
            ..Picks::default()
        };
        let done = w.0.run_with(action, &picks, None, &args);
        assert!(done.is_ok(), "{action}: {:?}", done.err());
        for z in [0., 5., 12.] {
            w.field(c, "z", json!(format!("{z} mm")));
            let at = match action {
                "cad.split_plane" => w.bounds(user).unwrap()[0][2],
                "cad.extrude_to_face" => w.bounds(user).unwrap()[1][2],
                _ => w.made(user).unwrap()[0][2],
            };
            assert_eq!(at, 10. + z, "{action}");
        }
    }
}

/// 写しを別のボディにするパターン・ミラーを抑制すると写しは消え、写しに続けた機能は元のボディに
/// 掛からずに止まる。抑制を外すと元どおりになる。
#[test]
fn a_suppressed_copy_leaves_nothing_and_later_features_do_not_take_the_source() {
    needs_smlib!();
    let copies = [
        (
            LINEAR,
            json!({"direction": [1, 0, 0], "spacing": "-50 mm", "count": "2", "copies_by_step": true}),
        ),
        (
            CIRCULAR,
            json!({"origin": [0, 10, 0], "axis": [0, 0, 1], "count": "2", "angle": "360 deg"}),
        ),
        (MIRROR, json!({"plane_ref": {"kind": "origin_yz"}})),
    ];
    let later = [
        (SPLIT, json!({"normal": [0, 0, 1]})),
        (MOVE, json!({"z": "50 mm"})),
        ("solid.scale@1", json!({"factor": "2"})),
    ];
    for (kind, copy) in &copies {
        for (next, data) in &later {
            let mut w = Work::new();
            let (_, a) = w.plate(&[[10., 0., 40., 20.]], 10.0);
            let mut copy = copy.clone();
            copy["kind"] = json!("bodies");
            copy["bodies"] = json!([a.0]);
            copy["separate"] = json!(true);
            let copy = w.add(kind, copy);
            let mut data = data.clone();
            data["body"] = json!(copy.0);
            let next = w.add(next, data);
            w.label(a, "元", "アルミ");
            let (all, moved) = (w.shown(), w.bounds(next));
            assert!(moved.is_ok(), "{kind} {moved:?}");
            w.suppress(copy, true);
            assert_eq!(w.shown(), shown(&[("元", "アルミ", [10., 40.])]), "{kind}");
            assert!(w.body(next).is_err(), "{kind}");
            w.suppress(copy, false);
            assert_eq!((w.shown(), w.bounds(next)), (all, moved), "{kind}");
        }
    }
}
