//! リンクで組み込む部品(kmb-asm の link): 挿入、元が変わった印、最新にする・取り消す、固定、
//! リンクを切る、元を消しても開ける、輪になる組み込みを断る。

use super::tests::{assert_ok, rect_sketch, registry};
use super::*;
use kmb_asm::link::{
    self, LINK_BREAK, LINK_INSERT, LINK_PIN, LINK_RELINK, LINK_UPDATE, LinkCommands, state,
};
use kmb_core::LinkStatus as LinkState;
use kmb_core::{
    Context, Document, Extension, FeatureId, Kernel, Outcome, RecomputeReport, body_root,
    visible_bodies,
};
use kmb_kernel_smlib::SmlibKernel;
use kmb_samples::sample::DocBuilder;
use kmb_sketch::SketchPlane;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 長方形 `[x, y, w, h]` を高さ `t` に押し出した箱を足す。
fn block(b: &mut DocBuilder, name: &str, [x, y, w, h]: [f64; 4], t: f64) -> FeatureId {
    let s = rect_sketch(b, SketchPlane::Xy, x, y, w, h);
    b.feature(
        EXTRUDE,
        name,
        Extrude {
            profile: Some(s),
            distance: format!("{t} mm"),
            ..Default::default()
        },
    )
}

/// 試験ごとの空のフォルダ。
fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kmb-link-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Bench {
    doc: Document,
    reg: kmb_core::Registry,
    k: Arc<dyn Kernel>,
    report: RecomputeReport,
}

impl Bench {
    fn new(doc: Document) -> Self {
        let mut t = Bench {
            doc,
            reg: registry(),
            k: Arc::new(SmlibKernel::new()),
            report: Default::default(),
        };
        t.recompute();
        t
    }

    fn recompute(&mut self) {
        self.report = self.doc.recompute(&self.reg, &*self.k);
        assert_ok(&self.report);
    }

    /// 操作 `id` を(選んだ機能、ファイル)で実行して適用する。足した機能を返す。
    fn run(
        &mut self,
        id: &str,
        selected: Option<FeatureId>,
        file: Option<&Path>,
    ) -> Result<Vec<FeatureId>, String> {
        self.run_in(id, selected, file, None)
    }

    /// [`Bench::run`] を、文書を `doc_path` に保存してあるとして。
    fn run_in(
        &mut self,
        id: &str,
        selected: Option<FeatureId>,
        file: Option<&Path>,
        doc_path: Option<&Path>,
    ) -> Result<Vec<FeatureId>, String> {
        let cx = Context {
            selected,
            file,
            doc_path,
            ..Context::new(self.doc.data(), &self.report, &self.reg, &self.k)
        };
        let Some(r) = LinkCommands::default().run(id, &cx) else {
            panic!("{id} は kmb-asm の操作");
        };
        let (label, edits) = match r? {
            Outcome::Change { label, edits } => (label, edits),
            // リンクで挿入は時間のかかる仕事で、終わりに変更を返す(CLI・MCP と同じく最後まで行う)
            Outcome::Job(job) => {
                let c = job(&kmb_core::JobControl::new())
                    .change
                    .unwrap_or_else(|| panic!("{id} は文書を変える"))?;
                (c.label, c.edits)
            }
            _ => panic!("{id} は文書を変える"),
        };
        let added = self.doc.apply_edits(&label, edits).unwrap();
        self.recompute();
        Ok(added)
    }

    /// 操作 `id` を実行して適用し、変更の名前を返す(計算の誤りを許す: 見つからないボディの確かめ用)。
    fn run_label(&mut self, id: &str, selected: FeatureId, file: &Path) -> Result<String, String> {
        let cx = Context {
            selected: Some(selected),
            file: Some(file),
            ..Context::new(self.doc.data(), &self.report, &self.reg, &self.k)
        };
        let Some(r) = LinkCommands::default().run(id, &cx) else {
            panic!("{id} は kmb-asm の操作");
        };
        let Outcome::Change { label, edits } = r? else {
            panic!("{id} は文書を変える");
        };
        self.doc.apply_edits(&label, edits).unwrap();
        self.report = self.doc.recompute(&self.reg, &*self.k);
        Ok(label)
    }

    /// 見えているボディの(最初の機能、外形の箱の高さ)。
    fn heights(&self) -> Vec<(FeatureId, f64)> {
        let data = self.doc.data();
        visible_bodies(data, &self.reg, &self.report)
            .into_iter()
            .map(|(id, h)| {
                let (lo, hi) = self.k.bounds(h).unwrap();
                (body_root(data, &self.reg, id), hi[2] - lo[2])
            })
            .collect()
    }

    fn link(&self, id: FeatureId) -> kmb_asm::Link {
        serde_json::from_value(self.doc.data().feature(id).unwrap().data.clone()).unwrap()
    }

    fn state_of(&self, id: FeatureId, path: &Path) -> LinkState {
        let src = std::fs::read_to_string(path).map_err(|e| e.to_string());
        state(
            &self.link(id),
            src.as_deref().map_err(Clone::clone),
            &self.reg,
        )
        .0
    }
}

/// 蓋の文書(板 2 枚)を箱の文書にリンクで挿入する。
/// - リンク 1 つとボディ 2 つの機能が入り、ボディは「蓋」の部品にまとまり、元のボディの名前が付く
/// - 元の板を厚くし、板を 1 枚足すと「古い」。固定すると「固定」
/// - 最新にすると厚さが変わり、増えたボディは同じ部品に入る。取り消すと前の写しに戻る
/// - 元のファイルを消しても写しで計算できる
/// - リンクを切ると、最新にする操作は断る
#[test]
fn linked_part_is_inserted_flagged_updated_pinned_and_broken() {
    let dir = scratch("update");
    let lid_path = dir.join("蓋.json");
    let mut b = DocBuilder::new();
    block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 2.0);
    block(&mut b, "つまみ", [13.0, 8.0, 4.0, 4.0], 6.0);
    let lid = b.finish("蓋");
    std::fs::write(&lid_path, lid.to_json()).unwrap();

    let mut b = DocBuilder::new();
    block(&mut b, "箱", [40.0, 0.0, 30.0, 20.0], 10.0);
    let mut t = Bench::new(b.finish("箱"));

    let added = t.run(LINK_INSERT, None, Some(&lid_path)).unwrap();
    assert_eq!(added.len(), 3, "リンクとボディ 2 つ");
    let link_id = added[0];
    assert_eq!(t.heights().len(), 3);
    let data = t.doc.data();
    let comp = data.component_of(added[1]).expect("部品に入る");
    assert_eq!(comp.name, "蓋");
    assert_eq!(comp.bodies, vec![added[1], added[2]]);
    assert_eq!(
        data.body_names.get(&added[1]).map(String::as_str),
        Some("ボディ1")
    );
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Latest);
    let plate = |t: &Bench| {
        t.heights()
            .into_iter()
            .find(|(r, _)| *r == added[1])
            .unwrap()
            .1
    };
    assert!((plate(&t) - 2.0).abs() < 1e-3);

    // 元を直す: 板を 5 mm に、ボディを 1 つ足す
    let mut b = DocBuilder::new();
    block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 5.0);
    block(&mut b, "つまみ", [13.0, 8.0, 4.0, 4.0], 6.0);
    block(&mut b, "脚", [0.0, 0.0, 2.0, 2.0], 1.0);
    std::fs::write(&lid_path, b.finish("蓋").to_json()).unwrap();
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Stale);
    t.run(LINK_PIN, Some(added[2]), None).unwrap();
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Pinned);
    t.run(LINK_PIN, Some(link_id), None).unwrap();
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Stale);

    let more = t.run(LINK_UPDATE, Some(added[1]), Some(&lid_path)).unwrap();
    assert_eq!(more.len(), 1, "増えたボディ 1 つ");
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Latest);
    assert!((plate(&t) - 5.0).abs() < 1e-3);
    assert_eq!(t.heights().len(), 4);
    let comp = t.doc.data().component_of(more[0]).expect("同じ部品に入る");
    assert_eq!(comp.name, "蓋");
    assert_eq!(comp.bodies.len(), 3);

    // 取り消すと前の写し
    assert!(t.doc.undo());
    t.recompute();
    assert!((plate(&t) - 2.0).abs() < 1e-3);
    assert_eq!(t.heights().len(), 3);
    assert!(t.doc.redo());
    t.recompute();

    // 元を消しても、写しで計算できる(見つからない、と知らせる)
    std::fs::remove_file(&lid_path).unwrap();
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Missing);
    assert!(link::resolve(&t.link(link_id), None).is_none());
    let mut again = Document::from_json(&t.doc.to_json()).unwrap();
    let r = again.recompute(&t.reg, &*t.k);
    assert_ok(&r);
    assert_eq!(visible_bodies(again.data(), &t.reg, &r).len(), 4);

    // リンクを切ると、最新にしない
    t.run(LINK_BREAK, Some(link_id), None).unwrap();
    assert_eq!(t.state_of(link_id, &lid_path), LinkState::Broken);
    assert!(t.run(LINK_UPDATE, Some(link_id), None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 元のファイルが動いた時は、文書と同じフォルダの同じ名前を探す。
#[test]
fn moved_source_is_found_beside_the_document() {
    let dir = scratch("resolve");
    let mut b = DocBuilder::new();
    block(&mut b, "板", [0.0, 0.0, 10.0, 10.0], 1.0);
    let src = dir.join("板.json");
    std::fs::write(&src, b.finish("板").to_json()).unwrap();
    let mut t = Bench::new(DocBuilder::new().finish("空"));
    let added = t.run(LINK_INSERT, None, Some(&src)).unwrap();
    let mut l = t.link(added[0]);
    assert_eq!(link::resolve(&l, None).as_deref(), Some(src.as_path()));
    l.path = "/どこにもない/板.json".into();
    assert_eq!(link::resolve(&l, None), None);
    let found = link::resolve(&l, Some(&dir.join("組立.json")));
    assert_eq!(found.as_deref(), Some(src.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 組み込むと輪になる(元の文書が、この文書をリンクで組み込んでいる)時は断る。
#[test]
fn inserting_a_document_that_links_back_is_refused() {
    let dir = scratch("cycle");
    let a = dir.join("A.json");
    let bpath = dir.join("B.json");
    let mut b = DocBuilder::new();
    block(&mut b, "板", [0.0, 0.0, 10.0, 10.0], 1.0);
    std::fs::write(&bpath, b.finish("B").to_json()).unwrap();
    // A は B を組み込む
    let mut t = Bench::new(DocBuilder::new().finish("A"));
    t.run(LINK_INSERT, None, Some(&bpath)).unwrap();
    std::fs::write(&a, t.doc.to_json()).unwrap();
    // B に A を組み込もうとすると、A の中に B がいるので断る
    let mut tb =
        Bench::new(Document::from_json(&std::fs::read_to_string(&bpath).unwrap()).unwrap());
    let e = tb
        .run_in(LINK_INSERT, None, Some(&a), Some(&bpath))
        .unwrap_err();
    assert!(e.contains("輪"), "{e}");
    // 自分自身も断る
    let e = tb
        .run_in(LINK_INSERT, None, Some(&bpath), Some(&bpath))
        .unwrap_err();
    assert!(e.contains("輪"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 文書 `doc` のボディ(最初の機能)に名前を付けて JSON にする。
fn named(doc: Document, names: &[(FeatureId, &str)]) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&doc.to_json()).unwrap();
    let map = v
        .as_object_mut()
        .unwrap()
        .entry("body_names")
        .or_insert_with(|| serde_json::json!({}));
    for (id, n) in names {
        map[id.0.to_string()] = (*n).into();
    }
    v.to_string()
}

/// 元のファイルを選び直す(10-20 a7)。
/// - 別のファイルに替えても、同じ名前のボディは付いて来る(元の機能の番号が違っても)
/// - 新しい元に無いボディは機能を残して誤りにし、変更の名前に並べる
/// - 新しい元に増えたボディは同じ部品に入る
/// - 元が見つからないリンクでも選び直しを出す(最新にするは出さない)
#[test]
fn relink_follows_bodies_by_name_and_lists_missing_ones() {
    let dir = scratch("relink");
    let old_path = dir.join("蓋.json");
    let mut b = DocBuilder::new();
    let plate = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 2.0);
    let knob = block(&mut b, "つまみ", [13.0, 8.0, 4.0, 4.0], 3.0);
    let src = named(b.finish("蓋"), &[(plate, "板"), (knob, "つまみ")]);
    std::fs::write(&old_path, src).unwrap();

    let mut b = DocBuilder::new();
    block(&mut b, "箱", [40.0, 0.0, 30.0, 20.0], 10.0);
    let mut t = Bench::new(b.finish("箱"));
    let added = t.run(LINK_INSERT, None, Some(&old_path)).unwrap();
    let link_id = added[0];

    // 元を消すと、右クリックに選び直しが出て、最新にするは出ない
    std::fs::remove_file(&old_path).unwrap();
    let cx = Context {
        selected: Some(link_id),
        ..Context::new(t.doc.data(), &t.report, &t.reg, &t.k)
    };
    let infos = LinkCommands::default().links(&cx);
    assert_eq!(infos[0].status, LinkState::Missing);
    assert!(infos[0].actions.iter().any(|a| a == LINK_RELINK));
    assert!(!infos[0].actions.iter().any(|a| a == LINK_UPDATE));

    // 新しい元: 脚を先に作るので、板の機能の番号は前と違う。つまみは無い
    let new_path = dir.join("新しい蓋.json");
    let mut b = DocBuilder::new();
    let leg = block(&mut b, "脚", [0.0, 0.0, 2.0, 2.0], 1.0);
    let plate2 = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 5.0);
    assert_ne!(plate2, plate, "番号で対応しない形にする");
    let src = named(b.finish("蓋"), &[(leg, "脚"), (plate2, "板")]);
    std::fs::write(&new_path, src).unwrap();

    let label = t.run_label(LINK_RELINK, added[1], &new_path).unwrap();
    assert!(label.contains("見つからないボディ: つまみ"), "{label}");
    let r = &t.report;
    assert!(
        matches!(
            r.feature(added[1]),
            Some(kmb_core::FeatureStatus::Ok { .. })
        ),
        "板は名前で付いて来る"
    );
    assert!(
        matches!(
            r.feature(added[2]),
            Some(kmb_core::FeatureStatus::Error { .. })
        ),
        "つまみは誤りで残る"
    );
    let h: Vec<(FeatureId, f64)> = t.heights();
    let plate_h = h.iter().find(|(id, _)| *id == added[1]).unwrap().1;
    assert!((plate_h - 5.0).abs() < 1e-3, "新しい元の板の厚さ");
    let comp = t.doc.data().component_of(added[1]).unwrap();
    assert_eq!(comp.bodies.len(), 3, "増えた脚も同じ部品に入る");
    assert_eq!(t.link(link_id).file, "新しい蓋.json");
    assert_eq!(t.state_of(link_id, &new_path), LinkState::Latest);

    // 取り消すと前の元に戻る
    assert!(t.doc.undo());
    assert_eq!(t.link(link_id).file, "蓋.json");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 確かめること: リンクした部品の板の上面に置いたスケッチは、元を直して最新にすると(板を 2 mm から
/// 5 mm に)厚くなった板の上面に付いて来る。その部品をジョイントで回すと、スケッチも一緒に回る。
#[test]
fn a_sketch_on_a_linked_part_follows_the_update_and_a_joint() {
    use kmb_asm::{AsmCommands, Joint, NEW_JOINT, Origin};
    let dir = scratch("sketch");
    let src = dir.join("板.json");
    let write = |t: f64| {
        let mut b = DocBuilder::new();
        block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], t);
        std::fs::write(&src, b.finish("板").to_json()).unwrap();
    };
    write(2.0);
    let mut b = DocBuilder::new();
    block(&mut b, "箱", [40.0, 0.0, 30.0, 20.0], 10.0);
    let mut t = Bench::new(b.finish("箱"));
    let added = t.run(LINK_INSERT, None, Some(&src)).unwrap();
    let plate = added[1];
    let out = |t: &Bench, id: FeatureId| match t.report.feature(id) {
        Some(kmb_core::FeatureStatus::Ok { outputs, .. }) => outputs.clone(),
        other => panic!("{id}: {other:?}"),
    };
    let kmb_core::Value::Shape(h) = out(&t, plate)["body"] else {
        panic!("板のボディ");
    };
    let top =
        t.k.faces(h)
            .unwrap()
            .into_iter()
            .find(|f| f.planar.as_ref().is_some_and(|p| p.normal[2] > 0.99))
            .expect("板の上面")
            .name;
    let mut s = kmb_samples::sample::SketchBuilder::new(SketchPlane::Face {
        feature: plate,
        face: top,
        origin: kmb_sketch::FaceOrigin::World,
    });
    let o = s.fixed_point(5.0, 5.0);
    s.rectangle(o, "4 mm", "4 mm", [5.0, 5.0, 9.0, 9.0]);
    let sk = t
        .doc
        .apply_edits(
            "スケッチ",
            vec![kmb_core::Edit::Insert {
                type_id: kmb_sketch::SKETCH.into(),
                name: "板の上".into(),
                data: serde_json::to_value(s.build()).unwrap(),
            }],
        )
        .unwrap()[0];
    t.recompute();
    let plane = |t: &Bench| {
        kmb_core::Profile::from_value(&out(t, sk)["profile"])
            .expect("輪郭")
            .plane
    };
    assert!((plane(&t).origin[2] - 2.0).abs() < 1e-6);
    write(5.0);
    t.run(LINK_UPDATE, Some(plate), Some(&src)).unwrap();
    assert!(
        (plane(&t).origin[2] - 5.0).abs() < 1e-6,
        "最新にした板の上面に付いて来ない {:?}",
        plane(&t)
    );
    // 板の部品を、手前の下の辺(X の向き)のまわりに 90° 回す
    let args = serde_json::json!({"moving": "f", "origin": Origin {
        feature: plate,
        point: [0.0, 0.0, 0.0],
        axis: [1.0, 0.0, 0.0],
        at: None,
    }});
    let cx = Context {
        args: &args,
        ..Context::new(t.doc.data(), &t.report, &t.reg, &t.k)
    };
    let Some(Ok(Outcome::Change { label, edits })) = AsmCommands.run(NEW_JOINT, &cx) else {
        panic!("ジョイントを作れない");
    };
    let j = t.doc.apply_edits(&label, edits).unwrap()[0];
    let mut data: Joint =
        serde_json::from_value(t.doc.data().feature(j).unwrap().data.clone()).unwrap();
    assert!(
        data.attached.iter().any(|a| a.feature == sk),
        "板の上のスケッチが一緒に動く物に入る: {:?}",
        data.attached
    );
    data.angle = "90 deg".into();
    t.doc
        .apply(kmb_core::Transaction::new(
            "回す",
            vec![kmb_core::Op::SetFeatureData {
                id: j,
                data: serde_json::to_value(data).unwrap(),
            }],
        ))
        .unwrap();
    t.recompute();
    let n = plane(&t).normal();
    assert!(
        n[2].abs() < 1e-6 && n[1].abs() > 0.99,
        "スケッチが板と一緒に回らない {n:?}"
    );
}

/// 確かめること: 元を選び直す・最新にする時、リンクしたボディを使うパターン・ミラーを知らせ、
/// 黙って崩さない(使う側の知らせ)。
/// - 選び直すと、変更の名前に使う側を種類ごとの数で挙げる
/// - 新しい元に無いボディを写すパターンと、無い面を対称の平面にしたミラーは「作れなくなる使う側」に
///   理由つきで並び、計算ではその 2 つだけが止まる(リンクの残りのボディは計算できる)
/// - 別のファイルに同じ名前の面があってミラーが作れる時も、選んだ面か確かめるよう挙げる
/// - 同じファイルを最新にする時は、使う側の数は挙げず、作れなくなる物だけを挙げる
#[test]
fn relink_lists_patterns_and_mirrors_that_use_the_linked_bodies() {
    let dir = scratch("users");
    let old_path = dir.join("蓋.json");
    let lid = |plate_w: f64, knob: bool| {
        let mut b = DocBuilder::new();
        let plate = block(&mut b, "板", [0.0, 0.0, plate_w, 20.0], 2.0);
        let mut n = vec![(plate, "板")];
        if knob {
            n.push((
                block(&mut b, "つまみ", [13.0, 8.0, 4.0, 4.0], 3.0),
                "つまみ",
            ));
        }
        named(b.finish("蓋"), &n)
    };
    std::fs::write(&old_path, lid(30.0, true)).unwrap();
    let mut b = DocBuilder::new();
    block(&mut b, "箱", [40.0, 0.0, 30.0, 20.0], 10.0);
    let mut t = Bench::new(b.finish("箱"));
    let added = t.run(LINK_INSERT, None, Some(&old_path)).unwrap();
    let (plate, knob) = (added[1], added[2]);
    // 板の +X の側面を対称の平面にしたミラーと、つまみを Y に並べるパターン
    let kmb_core::FeatureStatus::Ok { outputs, .. } = t.report.feature(plate).unwrap() else {
        panic!("板");
    };
    let kmb_core::Value::Shape(h) = outputs["body"] else {
        panic!("板のボディ");
    };
    let side =
        t.k.faces(h)
            .unwrap()
            .into_iter()
            .find(|f| f.planar.as_ref().is_some_and(|p| p.normal[0] > 0.99))
            .expect("板の +X の側面")
            .name;
    let users = t
        .doc
        .apply_edits(
            "使う側",
            vec![
                kmb_core::Edit::Insert {
                    type_id: LINEAR_PATTERN.into(),
                    name: "並び".into(),
                    data: serde_json::json!({"kind": "bodies", "bodies": [knob],
                        "direction": [0.0, 1.0, 0.0], "spacing": "5 mm", "count": "3"}),
                },
                kmb_core::Edit::Insert {
                    type_id: MIRROR.into(),
                    name: "鏡".into(),
                    data: serde_json::json!({"kind": "bodies", "bodies": [plate], "separate": true,
                        "plane_ref": {"kind": "face", "feature": plate, "face": side}}),
                },
            ],
        )
        .unwrap();
    t.recompute();
    let (row, mirror) = (users[0], users[1]);
    let ok = |t: &Bench, id: FeatureId| {
        matches!(
            t.report.feature(id),
            Some(kmb_core::FeatureStatus::Ok { .. })
        )
    };

    // 別のファイル: 脚を先に作るので板の面の名前が変わり、つまみは無い
    let other = dir.join("脚つきの蓋.json");
    let mut b = DocBuilder::new();
    let leg = block(&mut b, "脚", [0.0, 0.0, 2.0, 2.0], 1.0);
    let plate2 = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 5.0);
    std::fs::write(
        &other,
        named(b.finish("蓋"), &[(leg, "脚"), (plate2, "板")]),
    )
    .unwrap();
    let label = t.run_label(LINK_RELINK, plate, &other).unwrap();
    assert!(
        label.contains("使う側: ミラー 1・矩形状パターン 1"),
        "{label}"
    );
    assert!(
        label.contains("矩形状パターン「並び」(ボディ「つまみ」が新しい元に無い)"),
        "{label}"
    );
    assert!(
        label.contains(&format!(
            "ミラー「鏡」(面 {side} が新しい元のボディ「板」に無い)"
        )),
        "{label}"
    );
    assert!(
        !ok(&t, row) && !ok(&t, mirror),
        "作れなくなった 2 つは止まる"
    );
    assert!(ok(&t, plate), "板は名前で付いて来て計算できる");
    assert!(t.doc.undo());
    t.recompute();

    // 別のファイルでも同じ番号で作った板: 同じ名前の面があるのでミラーは作れるが、確かめるよう挙げる
    let same_ids = dir.join("広い蓋.json");
    std::fs::write(&same_ids, lid(50.0, false)).unwrap();
    let label = t.run_label(LINK_RELINK, plate, &same_ids).unwrap();
    assert!(ok(&t, mirror), "{label}");
    assert!(
        label.contains("選んだ面か確かめてください): ミラー「鏡」"),
        "{label}"
    );
    assert!(!label.contains("ミラー「鏡」("), "ミラーは作れる: {label}");
    assert!(t.doc.undo());
    t.recompute();

    // 同じファイルを最新にする: 使う側の数は挙げず、無くなったつまみのパターンだけを挙げる
    std::fs::write(&old_path, lid(30.0, false)).unwrap();
    let label = t.run_label(LINK_UPDATE, plate, &old_path).unwrap();
    assert!(!label.contains("(使う側:"), "{label}");
    assert!(
        label.contains("作れなくなる使う側: 矩形状パターン「並び」"),
        "{label}"
    );
    assert!(!label.contains("確かめてください"), "{label}");
    assert!(ok(&t, mirror), "同じファイルの同じ面に付いたまま");
    let _ = std::fs::remove_dir_all(&dir);
}
