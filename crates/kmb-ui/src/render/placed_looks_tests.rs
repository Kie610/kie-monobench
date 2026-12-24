//! 同じ部品をいくつも置いた時、面の外観・デカール・ボディや部品の外観が、置いた場所の全部に出るか。
//! 1 か所に直に付けた物と、独立した部品にした物は、その場所だけに効くか。

use crate::Workspace;
use kmb_cad_extrude::{EXTRUDE, Extrude};
use kmb_core::{Edit, FeatureId, Op, Transaction};
use kmb_render::Look;
use kmb_samples::sample::{DocBuilder, SketchBuilder};
use kmb_sketch::SketchPlane;
use serde_json::json;

/// 元の部品「脚」(30×20×10 の板 1 つ)と、横に置いた 2 つ。
struct Placed {
    ws: Workspace,
    /// 元の部品の番号
    part: u64,
    /// ボディの最初の機能(元、2 つ目、3 つ目)
    roots: [FeatureId; 3],
}

impl Placed {
    fn new() -> Placed {
        let mut b = DocBuilder::new();
        let mut s = SketchBuilder::new(SketchPlane::Xy);
        let o = s.fixed_point(0.0, 0.0);
        s.rectangle(o, "30 mm", "20 mm", [0.0, 0.0, 30.0, 20.0]);
        let sk = b.feature(kmb_sketch::SKETCH, "板のスケッチ", s.build());
        let leg = b.feature(
            EXTRUDE,
            "板",
            Extrude {
                profile: Some(sk),
                distance: "10 mm".into(),
                ..Default::default()
            },
        );
        let mut doc = b.finish("机");
        let part = doc.alloc_group_id();
        let components = vec![kmb_core::Component {
            id: part,
            name: "脚".into(),
            parent: None,
            bodies: vec![leg],
        }];
        doc.apply(Transaction::new(
            "部品",
            vec![Op::SetComponents { components }],
        ))
        .unwrap();
        let mut ws = Workspace::new(doc, None, kmb_bundle::modules());
        ws.win.extensions.set_data_dir(None);
        ws.wait();
        let mut p = Placed {
            ws,
            part,
            roots: [leg; 3],
        };
        p.run("asm.place_occurrence", json!({"part": part, "count": 2}));
        let all: Vec<FeatureId> = p.ws.body_roots().iter().map(|r| r.1).collect();
        assert_eq!(all.len(), 3, "{:?}", p.ws.message());
        p.roots = [all[0], all[1], all[2]];
        assert_eq!(p.roots[0], leg);
        p
    }

    /// 操作 `id` を引数 `args` で流し、計算し終えるまで待つ。
    fn run(&mut self, id: &str, args: serde_json::Value) {
        self.ws.run_action_args(id, args);
        self.ws.wait();
    }

    /// `i` 番目の板の、名前が `end` で終わる面の材質(3D のビューの物)。
    fn look(&self, i: usize, end: &str) -> Option<Look> {
        let last = self.last(i);
        let b = self
            .ws
            .cur
            .scene
            .bodies
            .iter()
            .find(|b| b.feature == last)?;
        let k = b.mesh.face_names.iter().position(|n| n.ends_with(end))?;
        b.face_looks.get(k).cloned().flatten()
    }

    fn last(&self, i: usize) -> FeatureId {
        let roots = self.ws.body_roots();
        roots.iter().find(|r| r.1 == self.roots[i]).unwrap().0
    }

    /// 3 つの板の面の色(元、2 つ目、3 つ目)。
    fn colors(&self, end: &str) -> [Option<[u8; 3]>; 3] {
        [0, 1, 2].map(|i| self.look(i, end).map(|l| l.color))
    }

    /// 3 つの板の色(外観も材料も無ければ `None`)。
    fn body_colors(&self) -> [Option<[u8; 3]>; 3] {
        self.roots.map(|r| {
            self.ws
                .body_appearance_color(r)
                .map(|c| [c.r(), c.g(), c.b()])
        })
    }

    /// `i` 番目の板の、名前が `end` で終わる面。
    fn face(&self, i: usize, end: &str) -> serde_json::Value {
        let feature = self.last(i);
        let b = self.ws.cur.scene.bodies.iter();
        let b = b.clone().find(|b| b.feature == feature).unwrap();
        let face = b.mesh.face_names.iter().find(|n| n.ends_with(end)).unwrap();
        json!(kmb_core::Ref::Face {
            feature,
            face: face.clone()
        })
    }

    fn paint_face(&mut self, i: usize, end: &str, name: &str) {
        let face = self.face(i, end);
        self.run(
            "render.appearance",
            json!({"target": "face", "faces": [face], "apply": name}),
        );
    }

    /// `i` 番目の板の、名前が `end` で終わる面に絵を貼る。
    fn decal(&mut self, i: usize, end: &str) {
        let d = std::env::temp_dir().join(format!("kmb-placed-looks-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join(format!("{i}.bmp"));
        std::fs::write(&path, super::render_tests::bmp(4, 2, [230, 20, 20])).unwrap();
        let face = self.face(i, end);
        self.run(
            "render.decal_insert",
            json!({"path": path.to_string_lossy(), "face": face}),
        );
        self.ws.commit_creation();
        self.ws.wait();
    }

    /// glTF に書いた網の数(面の外観か絵のある面は、ボディと別の網になる)。
    fn gltf_meshes(&mut self) -> usize {
        let path = std::env::temp_dir().join(format!("kmb-placed-{}.glb", std::process::id()));
        self.ws
            .run_action_with("render.export_gltf", Some(path.clone()));
        let b = std::fs::read(&path).unwrap_or_else(|_| panic!("{:?}", self.ws.message()));
        std::fs::remove_file(&path).ok();
        let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let v: serde_json::Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
        v["meshes"].as_array().unwrap().len()
    }

    /// ライブラリの外観 `name` の色。
    fn color_of(name: &str) -> Option<[u8; 3]> {
        kmb_look::material::appearance(name).map(|a| a.color)
    }
}

/// 元の部品の面に付けた外観と絵は、置いた全部の場所の同じ面に出る(3D のビューと、写実の絵・glTF が
/// 読む材質の両方)。外観を外せば全部から消える。
#[test]
fn a_face_look_and_a_decal_on_the_part_show_on_every_placed_part() {
    let mut p = Placed::new();
    assert_eq!(p.gltf_meshes(), 3);
    p.paint_face(0, ":end", "赤");
    assert_eq!(p.colors(":end"), [Placed::color_of("赤"); 3]);
    p.decal(0, ":start");
    for i in 0..3 {
        let l = p.look(i, ":start").and_then(|l| l.decal);
        let f = l
            .and_then(|d| d.frame)
            .unwrap_or_else(|| panic!("{i} 番目に絵が無い"));
        // 絵の真ん中は、その板の底の真ん中
        let c = 40.0 * i as f32 + 15.0;
        let at = center_of(&f);
        assert!(
            (at[0] - c).abs() < 1e-3 && (at[1] - 10.0).abs() < 1e-3,
            "{i}: {at:?}"
        );
    }
    assert_eq!(p.gltf_meshes(), 9, "どの板も、板・赤い面・絵の面の 3 つ");
}

/// 絵の真ん中の点(枠の逆)。
fn center_of(f: &kmb_render::decal::DecalFrame) -> [f32; 3] {
    let half = |v: [f32; 3]| {
        let l2 = v.iter().map(|x| x * x).sum::<f32>();
        v.map(|x| 0.5 * x / l2)
    };
    let (a, b) = (half(f.u), half(f.v));
    [0, 1, 2].map(|k| f.origin[k] + a[k] + b[k])
}

/// 置いた 1 か所の面に直に付けた外観と絵は、その場所だけに出る。元の部品の面の外観より先に効く。
/// その場所を独立させても、3 つの板の絵は変わらない。
#[test]
fn a_face_look_and_a_decal_on_one_place_stay_there() {
    let mut p = Placed::new();
    let (red, blue) = (Placed::color_of("赤"), Placed::color_of("青"));
    p.paint_face(1, ":end", "青");
    assert_eq!(p.colors(":end"), [None, blue, None]);
    p.paint_face(0, ":end", "赤");
    assert_eq!(p.colors(":end"), [red, blue, red]);
    p.decal(1, ":start");
    let has = [0, 1, 2].map(|i| p.look(i, ":start").is_some_and(|l| l.decal.is_some()));
    assert_eq!(has, [false, true, false]);
    let data = p.ws.document().data();
    let second = data.component_of(p.roots[1]).unwrap().id;
    p.run("asm.occurrence_detach", json!({"part": second}));
    let own = p.ws.document().data().feature(p.roots[1]).unwrap();
    assert!(own.data["detached"].is_object(), "{:?}", p.ws.message());
    let has = [0, 1, 2].map(|i| p.look(i, ":start").is_some_and(|l| l.decal.is_some()));
    assert_eq!(has, [false, true, false]);
}

/// 元のボディ・元の部品に付けた外観と材料も、置いた全部の場所に出る。置いた 1 か所のボディに付けた
/// 外観はその場所だけ。
#[test]
fn the_look_of_the_body_or_the_part_shows_on_every_placed_part() {
    let mut p = Placed::new();
    let (red, blue) = (Placed::color_of("赤"), Placed::color_of("青"));
    let (leg, second, part) = (p.roots[0], p.roots[1], p.part);
    p.run(
        "render.appearance",
        json!({"bodies": [], "components": [part], "apply": "赤"}),
    );
    assert_eq!(p.body_colors(), [red; 3]);
    p.ws.undo();
    p.ws.wait();
    assert_eq!(p.body_colors(), [None; 3]);
    p.run(
        "render.appearance",
        json!({"bodies": [leg.0], "apply": "赤"}),
    );
    assert_eq!(p.body_colors(), [red; 3]);
    p.run(
        "render.appearance",
        json!({"bodies": [second.0], "apply": "青"}),
    );
    assert_eq!(p.body_colors(), [red, blue, red]);
}

/// 独立した部品にすると、その時の色のまま元から離れる。後から元に付けた外観は出ず、独立した部品に
/// 付けた外観も元やほかの場所には出ない。
#[test]
fn an_independent_part_keeps_its_look_and_no_longer_follows() {
    let mut p = Placed::new();
    let (red, blue) = (Placed::color_of("赤"), Placed::color_of("青"));
    let leg = p.roots[0];
    p.run(
        "render.appearance",
        json!({"bodies": [leg.0], "apply": "赤"}),
    );
    p.paint_face(0, ":end", "赤");
    let data = p.ws.document().data();
    let second = data.component_of(p.roots[1]).unwrap().id;
    p.run("asm.occurrence_detach", json!({"part": second}));
    assert_eq!(p.body_colors(), [red; 3], "{:?}", p.ws.message());
    assert_eq!(p.colors(":end"), [red; 3]);
    p.run(
        "render.appearance",
        json!({"bodies": [leg.0], "apply": "青"}),
    );
    p.paint_face(0, ":end", "青");
    assert_eq!(p.body_colors(), [blue, red, blue]);
    assert_eq!(p.colors(":end"), [blue, red, blue]);
    p.paint_face(1, ":start", "赤");
    assert_eq!(p.colors(":start"), [None, red, None]);
    p.decal(0, ":start");
    let has = [0, 1, 2].map(|i| p.look(i, ":start").is_some_and(|l| l.decal.is_some()));
    assert_eq!(has, [true, false, true]);
}

/// 置いた部品を回すと、絵も部品と一緒に回る(元の部品と同じ向きに見える)。
#[test]
fn a_decal_turns_with_the_placed_part() {
    let mut p = Placed::new();
    p.decal(0, ":end");
    let second = p.roots[1];
    let turn = Edit::Insert {
        type_id: kmb_cad_modify::MOVE.into(),
        name: "回す".into(),
        data: json!({"body": second.0, "mode": "rotate", "axis_ref": {"kind": "origin_z"}, "angle": "90 deg"}),
    };
    let made = p.ws.cur.work.apply_edits("回す", vec![turn]);
    assert!(p.ws.after_change(made.map(|_| ())));
    p.ws.wait();
    let right = |i: usize| {
        let d = p.look(i, ":end").and_then(|l| l.decal).expect("絵");
        let u = d.frame.expect("面の平面").u;
        let l = u.iter().map(|x| x * x).sum::<f32>().sqrt();
        u.map(|x| (x / l).round() as i32)
    };
    assert_eq!(
        [right(0), right(1), right(2)],
        [[1, 0, 0], [0, 1, 0], [1, 0, 0]]
    );
}

/// 絵の枠(絵の無い板は `None`)。
fn frames(p: &Placed, end: &str) -> [Option<kmb_render::decal::DecalFrame>; 3] {
    [0, 1, 2].map(|i| p.look(i, end)?.decal?.frame)
}

/// 2 つの枠が同じ所・同じ向き・同じ大きさか。
fn same_frame(a: &kmb_render::decal::DecalFrame, b: &kmb_render::decal::DecalFrame) -> bool {
    [(a.origin, b.origin), (a.u, b.u), (a.v, b.v), (a.n, b.n)]
        .iter()
        .all(|(x, y)| (0..3).all(|k| (x[k] - y[k]).abs() < 1e-3))
}

/// 独立した部品にしても、その場所に見えていた絵は同じ面に同じ向きで残る(部品を回した後でも)。
/// 後から元の絵を直しても独立させた部品の絵は変わらず、元に戻すと写した絵も一度に消える。
#[test]
fn an_independent_part_keeps_the_decal_it_showed() {
    let mut p = Placed::new();
    p.decal(0, ":end");
    let decal = p.ws.document().data().features.last().unwrap().id;
    let second = p.roots[1];
    let turn = Edit::Insert {
        type_id: kmb_cad_modify::MOVE.into(),
        name: "回す".into(),
        data: json!({"body": second.0, "mode": "rotate", "axis_ref": {"kind": "origin_z"}, "angle": "50 deg"}),
    };
    let made = p.ws.cur.work.apply_edits("回す", vec![turn]);
    assert!(p.ws.after_change(made.map(|_| ())));
    p.ws.wait();
    let before = frames(&p, ":end").map(|f| f.expect("置いた全部に絵がある"));
    let count = p.ws.document().data().features.len();
    let part = p.ws.document().data().component_of(second).unwrap().id;
    p.ws.clear_selection();
    p.run("asm.occurrence_detach", json!({"part": part}));
    assert!(
        p.ws.cur.creating.is_none(),
        "写した絵の編集パネルは開かない"
    );
    let after = frames(&p, ":end");
    for i in 0..3 {
        let f = after[i].unwrap_or_else(|| panic!("{i} 番目の絵が消えた"));
        assert!(same_frame(&before[i], &f), "{i}: {:?} → {f:?}", before[i]);
    }
    assert_eq!(p.ws.document().data().features.len(), count + 1);
    // 元の絵を小さくすると、まだ出現の 3 つ目だけが付いて来る
    let mut data = p.ws.document().data().feature(decal).unwrap().data.clone();
    data["width"] = json!("5 mm");
    let edit = Edit::SetData { id: decal, data };
    let made = p.ws.cur.work.apply_edits("絵の幅", vec![edit]);
    assert!(p.ws.after_change(made.map(|_| ())));
    p.ws.wait();
    let now = frames(&p, ":end").map(|f| f.expect("絵"));
    let same = [0, 1, 2].map(|i| same_frame(&before[i], &now[i]));
    assert_eq!(same, [false, true, false]);
    p.ws.undo();
    p.ws.undo();
    p.ws.wait();
    assert_eq!(p.ws.document().data().features.len(), count);
}
