//! 別のボディとして作った写し(パターン・ミラー)と分割の残りが、元のボディの材料と外観に従う。
//! 試験の組立と道具は親(`asm_tests`)のものを使う。

use super::*;
use kmb_cad_modify::{MOVE, SPLIT, SPLIT_PART};
use kmb_cad_pattern::{LINEAR_PATTERN, MIRROR, PATTERN_COPY};

/// 板 30×20×5(y は 10〜30)を、別のボディの写し 2 つ(写しの 2 つ目は写しのボディの機能)と、
/// 別のボディのミラーにして、最後に元の板を厚みの半分で割る。返すのは元の板・パターン・写しの
/// ボディ・ミラー・分割・分割の残り。
fn plate_copies() -> (Document, [FeatureId; 6]) {
    let mut b = DocBuilder::new();
    let a = block(&mut b, "板", [0.0, 10.0, 30.0, 20.0], 5.0, 0.0);
    let p = b.feature(
        LINEAR_PATTERN,
        "パターン",
        json!({"kind": "bodies", "bodies": [a.0], "spacing": "40 mm", "count": "3", "separate": true}),
    );
    let c = b.feature(
        PATTERN_COPY,
        "写し",
        json!({"of": p.0, "index": 2, "source": a.0, "at": 2}),
    );
    let m = b.feature(
        MIRROR,
        "ミラー",
        json!({"kind": "bodies", "bodies": [a.0], "plane_ref": {"kind": "origin_zx"}, "separate": true}),
    );
    let s = b.feature(SPLIT, "分割", json!({"body": a.0, "normal": [0, 0, 1]}));
    let r = b.feature(SPLIT_PART, "分割の残り", json!({"of": s.0}));
    (b.finish("写しの材料"), [a, p, c, m, s, r])
}

/// 部品表の行ごとの (材料, 1 個の質量, 個数)。
fn bom(
    doc: &mut Document,
    reg: &Registry,
    k: &Arc<dyn Kernel>,
) -> Vec<(String, Option<f64>, usize)> {
    let report = doc.recompute(reg, &**k);
    bom_rows(&Context::new(doc.data(), &report, reg, k))
        .into_iter()
        .map(|r| (r.material, r.mass, r.count))
        .collect()
}

fn set_material(doc: &mut Document, root: FeatureId, name: &str) {
    let mut mats = kmb_look::material::of(doc.data());
    mats.set(root, Some(name));
    let op = doc.data().section_op(&mats).unwrap();
    doc.apply(Transaction::new("材料", vec![op])).unwrap();
}

/// 確かめること:
/// - 元の板に付けた外観は、写しと分割の残りの外観にもなる。写しにだけ付けた外観はその写しだけ
/// - 元の板にアルミを付けると、パターンの写し(写し 1 と写しのボディ)・ミラー・分割の両側の
///   どれもアルミで数える(部品表の材料と質量)
/// - 元の材料を替えれば写しも替わる。写しにだけ付けた材料は、その写しだけに効く
#[test]
fn copies_and_split_parts_follow_the_material_of_the_source_body() {
    let reg = registry();
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let (mut doc, [a, p, c, m, s, r]) = plate_copies();
    let report = doc.recompute(&reg, &*k);
    let mut shown: Vec<FeatureId> = visible_bodies(doc.data(), &reg, &report)
        .into_iter()
        .map(|b| b.0)
        .collect();
    shown.sort();
    assert_eq!(shown, vec![p, c, m, s, r], "元の板は割られて見えない");
    let root = body_root(doc.data(), &reg, a);
    assert_eq!(body_root(doc.data(), &reg, s), root);
    let mut looks = kmb_look::appearance::of(doc.data());
    looks.set_body(root, Some("赤"));
    looks.set_body(m, Some("青"));
    let op = doc.data().section_op(&looks).unwrap();
    doc.apply(Transaction::new("外観", vec![op])).unwrap();
    let look = |id| {
        let root = body_root(doc.data(), &reg, id);
        kmb_look::appearance::appearance_of(doc.data(), &reg, root)
    };
    let got: Vec<_> = [p, c, m, s, r].into_iter().map(look).collect();
    let want = ["赤", "赤", "青", "赤", "赤"].map(|n| Some(n.to_string()));
    assert_eq!(got, want);
    // 受け継いだ外観は文書に書かない(元を替えれば写しも替わる)
    assert_eq!(kmb_look::appearance::of(doc.data()).bodies.len(), 2);
    set_material(&mut doc, root, "アルミ");
    let rows = bom(&mut doc, &reg, &k);
    let density = kmb_look::material::phys_material("アルミ").unwrap().density;
    let whole = 30.0 * 20.0 * 5.0 * density / 1000.0;
    assert!(
        rows.iter().all(|(mat, _, _)| mat == "アルミ"),
        "どのボディもアルミ: {rows:?}"
    );
    let count = |g: f64| {
        rows.iter()
            .filter(|(_, mass, _)| mass.is_some_and(|x| (x - g).abs() < 0.01))
            .map(|(_, _, n)| n)
            .sum::<usize>()
    };
    assert_eq!(
        count(whole),
        3,
        "写し 2 つとミラーは板 1 枚の重さ: {rows:?}"
    );
    assert_eq!(count(whole / 2.0), 2, "分割の両側は半分の重さ: {rows:?}");

    // 元を替えると写しも替わり、写しにだけ付けた材料はその写しだけ
    set_material(&mut doc, root, "銅");
    set_material(&mut doc, c, "真鍮");
    let mut mats: Vec<String> = bom(&mut doc, &reg, &k)
        .into_iter()
        .flat_map(|(mat, _, n)| std::iter::repeat_n(mat, n))
        .collect();
    mats.sort();
    assert_eq!(mats, ["真鍮", "銅", "銅", "銅", "銅"]);
}

/// 「移動/コピー」で写したボディも、元の板の外観と材料に従い、元と同じ重さになる。写しの写しも同じ。
/// 写しにだけ付けた材料はその写しから先に効く。写さずに動かすだけなら、同じボディのまま。
#[test]
fn a_moved_copy_follows_the_look_and_the_material_of_the_source_body() {
    let reg = registry();
    let k: Arc<dyn Kernel> = Arc::new(SmlibKernel::new());
    let mut b = DocBuilder::new();
    let a = block(&mut b, "板", [0.0, 0.0, 30.0, 20.0], 5.0, 0.0);
    let copy = |of: FeatureId, copy: bool| json!({"body": of.0, "x": "40 mm", "copy": copy});
    let c = b.feature(MOVE, "写し", copy(a, true));
    let cc = b.feature(MOVE, "写しの写し", copy(c, true));
    let m = b.feature(MOVE, "動かす", copy(a, false));
    let mut doc = b.finish("写しの材料");
    assert_eq!(body_root(doc.data(), &reg, m), a);
    let mut looks = kmb_look::appearance::of(doc.data());
    looks.set_body(a, Some("赤"));
    let op = doc.data().section_op(&looks).unwrap();
    doc.apply(Transaction::new("外観", vec![op])).unwrap();
    let look = |id| kmb_look::appearance::appearance_of(doc.data(), &reg, id);
    assert_eq!([a, c, cc].map(look), [(); 3].map(|_| Some("赤".into())));
    set_material(&mut doc, a, "アルミ");
    let density = |n: &str| kmb_look::material::phys_material(n).unwrap().density;
    let mass = |n: &str| 30.0 * 20.0 * 5.0 * density(n) / 1000.0;
    // 部品表の (材料, 1 個の質量) を個数だけ並べた物が `want` か
    let check = |doc: &mut Document, want: [&str; 3]| {
        let mut rows: Vec<(String, f64)> = bom(doc, &reg, &k)
            .into_iter()
            .flat_map(|(mat, g, n)| std::iter::repeat_n((mat, g.unwrap()), n))
            .collect();
        rows.sort_by(|x, y| x.0.cmp(&y.0));
        let names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(names, want, "{rows:?}");
        assert!(
            rows.iter().all(|(n, g)| (g - mass(n)).abs() < 0.01),
            "{rows:?}"
        );
    };
    check(&mut doc, ["アルミ"; 3]);
    set_material(&mut doc, c, "真鍮");
    check(&mut doc, ["アルミ", "真鍮", "真鍮"]);
}
