//! ブーリアンが途中で失敗した後に同じ手順で作った形が、失敗の前と変わらないこと。
//! カーネルの中の状態(文脈)はプロセスに 1 つで使い回すので、失敗の道で戻し忘れた印が残ると、
//! 後の形の作り方が変わる。わずかに傾いて接する組の結合が、カーネルごと落ちないことと、違う体積の
//! 立体を成功として返さないことも確かめる。
use kmb_contract::kernel::rect_loop;
use kmb_core::kernel::*;

use crate::{SmlibKernel, ffi};

/// `origin` を通り、x 軸のまわりに `tilt`(rad)傾けた XY 平面。
fn tilted(origin: P3, tilt: f64) -> Plane {
    Plane {
        origin,
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, tilt.cos(), tilt.sin()],
    }
}

fn on(plane: Plane, outer: ProfileLoop) -> Profile {
    Profile {
        plane,
        regions: vec![Region {
            outer,
            holes: vec![],
        }],
    }
}

/// 一辺 10 の箱。
fn cube(k: &SmlibKernel, plane: Plane, tag: &str) -> ShapeHandle {
    k.extrude(
        &on(plane, rect_loop(0.0, 0.0, 10.0, 10.0, 1)),
        0.0,
        10.0,
        tag,
    )
    .unwrap()
}

fn circle(radius: f64) -> ProfileLoop {
    ProfileLoop {
        edges: vec![ProfileEdge {
            curve: None,
            name: "c1".into(),
            segment: Segment::Circle {
                center: [0.0, 0.0],
                radius,
            },
            reversed: false,
        }],
    }
}

/// 高さ 10 の円柱。
fn cylinder(k: &SmlibKernel, plane: Plane, radius: f64, tag: &str) -> ShapeHandle {
    k.extrude(&on(plane, circle(radius)), 0.0, 10.0, tag)
        .unwrap()
}

/// 形を比べる値: 体積と、立体の数・面の名前・表示用の網の三角形の数。
fn snapshot(k: &SmlibKernel, h: ShapeHandle) -> (f64, String) {
    let mut names: Vec<String> = k.faces(h).unwrap().into_iter().map(|f| f.name).collect();
    names.sort();
    let text = format!(
        "立体 {:?} 面 {names:?} 三角形 {}",
        k.check(h).unwrap(),
        k.mesh(h, 0.05).unwrap().triangles.len()
    );
    (k.volume(h).unwrap(), text)
}

/// 作り比べる形: 傾いた円柱が抜ける箱の 3 つの演算と、箱の丸め・シェル。
fn shapes() -> Vec<(f64, String)> {
    let k = SmlibKernel::new();
    let a = cube(&k, Plane::XY, "a");
    let b = cylinder(&k, tilted([10.0, 5.0, 2.0], 0.05), 3.0, "b");
    let mut made: Vec<ShapeHandle> = [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect]
        .into_iter()
        .map(|op| k.boolean(op, a, b).unwrap())
        .collect();
    let edge = EdgeBlend::new(
        ["a:end".into(), "a:side:e1".into()],
        [5.0, 0.0, 10.0],
        2.0,
        false,
    );
    let round = k.blend_edges(a, &[edge], "r").unwrap();
    made.push(round);
    made.push(k.shell(round, &["a:start".into()], 1.0, "s").unwrap());
    made.into_iter().map(|h| snapshot(&k, h)).collect()
}

/// 太さ 5・軸からの距離 10 の輪(軸は `plane` の y 軸)。
fn ring(k: &SmlibKernel, plane: Plane, tag: &str) -> ShapeHandle {
    let mut tube = circle(5.0);
    if let Segment::Circle { center, .. } = &mut tube.edges[0].segment {
        *center = [10.0, 0.0];
    }
    let (o, axis) = (plane.origin, plane.y_axis);
    k.revolve(&on(plane, tube), o, axis, std::f64::consts::TAU, tag)
        .unwrap()
}

/// カーネルが計算の途中で失敗する組(輪どうし・輪と箱・円柱どうしがかする)を当て、失敗した数と、
/// そのうち「結合の計算中」の印が残った数を返す。どれが失敗するかは版や環境で変わりうるので、組を
/// 幾つか持つ。
fn fail() -> (usize, usize) {
    let k = SmlibKernel::new();
    let pairs = [
        (
            ring(&k, Plane::XY, "a"),
            ring(&k, tilted([-10.0, 0.0, 0.0], 0.0), "b"),
        ),
        (
            cube(&k, tilted([10.0, 5.0, 5.0], 0.7), "a"),
            ring(&k, tilted([15.0, 10.0, 5.0], 0.7), "b"),
        ),
        (
            cylinder(&k, tilted([10.0, 10.0, 15.0], 0.7), 5.0, "a"),
            cylinder(&k, tilted([0.0, 10.0, 5.0], 1e-4), 5.0, "b"),
        ),
    ];
    let (mut failed, mut left) = (0, 0);
    for (a, b) in pairs {
        for op in [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect] {
            if let Err(e) = k.boolean(op, a, b)
                && e.to_string().contains("SMLib の状態")
            {
                failed += 1;
                let _g = ffi::lock_wait();
                left += usize::from(ffi::test_doing_boolean());
            }
        }
    }
    (failed, left)
}

#[test]
fn a_failed_boolean_leaves_later_shapes_unchanged() {
    let before = shapes();
    let (failed, left) = fail();
    assert!(failed > 0, "カーネルの中で失敗する組が 1 つも無い");
    let after = shapes();
    for ((v0, s0), (v1, s1)) in before.iter().zip(&after) {
        assert_eq!(s0, s1, "失敗の前と後で形が違う");
        // 体積の計算は、同じ形でもメモリの置かれ方で相対 1e-7 ほど揺れる
        assert!((v0 - v1).abs() <= 1e-6 * v0, "体積 {v0} → {v1}");
    }
    assert_eq!(left, 0, "失敗 {failed} 回のうち、計算中の印が残った数");
}

/// 内径 5・外径 15・高さ 10 の筒(軸は `plane` の y 軸)。
fn tube(k: &SmlibKernel, plane: Plane, tag: &str) -> ShapeHandle {
    let (o, axis) = (plane.origin, plane.y_axis);
    let wall = rect_loop(5.0, 0.0, 10.0, 10.0, 1);
    k.revolve(&on(plane, wall), o, axis, std::f64::consts::TAU, tag)
        .unwrap()
}

/// 確かめること: 3 つの演算のどれでも、カーネルが強制終了せず立体か誤りを返し、その後も形を作れる。
/// 立体と誤りのどちらになるかは版や環境で変わりうるので見ない。
fn survives(a: impl Fn(&SmlibKernel) -> ShapeHandle, b: impl Fn(&SmlibKernel) -> ShapeHandle) {
    let k = SmlibKernel::new();
    let (a, b) = (a(&k), b(&k));
    for op in [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect] {
        if let Err(e) = k.boolean(op, a, b) {
            eprintln!("{op:?}: {e}");
        }
    }
    let c = cube(&k, Plane::XY, "c");
    assert!((k.volume(c).unwrap() - 1000.0).abs() < 1e-3);
}

/// 縁がまだ閉じていない面で、区画の内外を決められずに失敗する組。作りかけの区画の木を次の計算が使う。
#[test]
fn a_ring_and_a_slightly_tilted_tube_do_not_crash() {
    survives(
        |k| {
            let o = [
                15.000000073210831,
                -6.991974370211149e-8,
                -9.999999901696501,
            ];
            ring(k, tilted(o, 1e-3), "a")
        },
        |k| {
            let o = [
                4.999999209515141,
                -4.983666529886361e-7,
                -10.000000873556468,
            ];
            tube(k, tilted(o, 0.0), "b")
        },
    );
}

/// 仕上げで要らない頂点を消す時に、控えておいた頂点の幾つかがもう無くなっている組。
#[test]
fn nearly_touching_cylinders_and_tubes_do_not_crash() {
    survives(
        |k| {
            let o = [5.000000040442637, -9.999999978339066, 5.000000069548903];
            cylinder(k, tilted(o, 0.7), 5.0, "a")
        },
        |k| {
            let o = [4.999999978947319, -10.000000037416669, 5.759272113851588e-8];
            cylinder(k, tilted(o, 1e-5), 5.0, "b")
        },
    );
    survives(
        |k| tube(k, tilted([10.0, -10.0, 5.0], 1e-3), "a"),
        |k| {
            let o = [5.000000510373677, -9.999999642498905, 5.000000561028287];
            tube(k, tilted(o, 0.0), "b")
        },
    );
}

/// ごく短い辺を縮めて頂点にする時、その辺だけでできた縁が頂点の縁に変わる組。
#[test]
fn edges_squeezed_to_a_vertex_do_not_crash() {
    survives(
        |k| {
            let o = [15.000000086234712, 8.944505831437546e-8, 4.999999915072935];
            tube(k, tilted(o, 1e-5), "a")
        },
        |k| {
            let o = [14.999999281809377, 4.999999283112972, 5.000000457744779];
            cylinder(k, tilted(o, 1e-3), 5.0, "b")
        },
    );
    survives(
        |k| {
            let o = [-10.000001823692584, 10.000003615999002, 4.999998694950303];
            ring(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [-5.471272868057153e-8, 10.00000003554635, 5.000000035184789];
            ring(k, tilted(o, 0.05), "b")
        },
    );
}

/// 面を消した時に、離れた頂点と離れた塊が同時にできる組。塊を別の殻に分けないと、殻が先に消える。
#[test]
fn a_face_deleted_between_separate_pieces_does_not_crash() {
    survives(
        |k| {
            let o = [9.999999908249327, -9.999999924904582, 10.000000003924402];
            tube(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [4.999999908764161, 5.00000457403553, 14.999995862343267];
            cylinder(k, tilted(o, 1e-4), 5.0, "b")
        },
    );
}

/// 近い頂点をまとめると、片方の立体だけで辺が縮んで消える組。消えた辺が相手との対応表に残ってはいけない。
#[test]
fn an_edge_squeezed_on_one_side_only_does_not_crash() {
    survives(
        |k| cylinder(k, tilted([10.0, 10.0, 0.0], 0.0), 5.0, "a"),
        |k| {
            let o = [15.000002597802903, 9.99999680806183, -9.999996005771113];
            cylinder(k, tilted(o, 1e-5), 5.0, "b")
        },
    );
}

/// 軸がほぼそろい、半分重なった円柱どうし。側面が重なる面になり、交わりの線を 1 本にまとめた後で、
/// 消した線が重なる面の縁の一覧に残ってはいけない。
#[test]
fn an_intersection_line_merged_into_another_leaves_the_coincident_face() {
    survives(
        |k| {
            let o = [-10.000000100069775, 10.000000665182947, 15.000000359374324];
            cylinder(k, tilted(o, 1e-3), 5.0, "a")
        },
        |k| {
            let o = [-10.000000388744136, 9.999999982205315, 10.0000000324554];
            cylinder(k, tilted(o, 1e-5), 5.0, "b")
        },
    );
}

/// 辺を相手の立体に刻む途中で、頂点を 1 つ消した後に失敗する組。控えた頂点を集め直せば最後まで計算できる。
#[test]
fn a_vertex_deleted_before_a_failed_imprint_is_not_read_again() {
    let common = std::f64::consts::PI * 25.0 * 5.0;
    right_or_refused(
        |k| {
            let o = [
                4.019530622780378e-8,
                -4.7019886230523574e-8,
                5.000000033751321,
            ];
            cylinder(k, tilted(o, 1e-4), 5.0, "a")
        },
        |k| {
            let o = [
                -1.892622232727279e-8,
                4.6670089955032966e-9,
                9.3310501143542e-9,
            ];
            cylinder(k, tilted(o, 1e-4), 5.0, "b")
        },
        common,
    );
}

/// 確かめること: 3 つの演算のどれも、式で出した体積の立体か誤りを返す。`common` は 2 つの形の重なりの
/// 体積。立体と誤りのどちらになるかは版や環境で変わりうるので見ない。
fn right_or_refused(
    a: impl Fn(&SmlibKernel) -> ShapeHandle,
    b: impl Fn(&SmlibKernel) -> ShapeHandle,
    common: f64,
) {
    let k = SmlibKernel::new();
    let (a, b) = (a(&k), b(&k));
    let (va, vb) = (k.volume(a).unwrap(), k.volume(b).unwrap());
    let mut wrong = Vec::new();
    for (op, want) in [
        (BooleanOp::Union, va + vb - common),
        (BooleanOp::Subtract, va - common),
        (BooleanOp::Intersect, common),
    ] {
        match k.boolean(op, a, b) {
            Ok(h) => {
                let got = k.volume(h).unwrap();
                if (got - want).abs() > 0.1 {
                    wrong.push(format!("{op:?} の体積 {got}(正しくは {want})"));
                }
            }
            Err(e) => eprintln!("{op:?}: {e}"),
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// 交わりの線が閉じない組。線の片側で決めた「中か外か」を、続きの面の全部に当てはめてはいけない。
/// 箱と、箱に軽く触れるだけの円柱、箱の角を軸が通る円柱。
#[test]
fn an_open_intersection_does_not_keep_or_drop_a_whole_solid() {
    right_or_refused(
        |k| {
            let o = [
                -8.642847193584147e-9,
                -9.99999990243529,
                -9.099559674987702e-8,
            ];
            cube(k, tilted(o, 0.0), "a")
        },
        |k| cylinder(k, tilted([10.0, 5.0, 10.0], 0.05), 5.0, "b"),
        0.0,
    );
    right_or_refused(
        |k| cube(k, tilted([5.0, -10.0, 10.0], 0.0), "a"),
        |k| {
            let o = [5.000000052935895, -2.3131926974053705e-8, 4.999999907511368];
            cylinder(k, tilted(o, 1e-5), 5.0, "b")
        },
        // 円柱の 4 分の 1 が、高さ 5 だけ箱に入る
        std::f64::consts::PI * 25.0 / 4.0 * 5.0,
    );
}

/// 交わりの線は閉じても、線の両側で決め方が食い違う組(箱の縁に軽く触れる円柱)。
#[test]
fn faces_beside_a_closed_intersection_agree_with_each_other() {
    right_or_refused(
        |k| cylinder(k, tilted([5.0, 10.0, 15.0], 0.0), 5.0, "a"),
        |k| {
            let o = [9.999999958913492, -1.885727611244501e-8, 15.000000072115135];
            cube(k, tilted(o, 0.0), "b")
        },
        0.0,
    );
}

/// 縁だけが触れる 2 つの箱、筒と箱。足した片方が、両側とも外の面だけになって体積から抜けてはいけない。
#[test]
fn a_union_of_solids_touching_at_an_edge_keeps_both() {
    right_or_refused(
        |k| {
            let o = [15.000000725647165, 4.54720409165384e-7, 5.0000005379119195];
            cube(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [9.999998193673154, -9.999995441732224, 5.0000035347601];
            cube(k, tilted(o, 1e-5), "b")
        },
        0.0,
    );
    right_or_refused(
        |k| {
            let o = [5.000004951295912, 9.999996599821847, 15.000004988949671];
            tube(k, tilted(o, 1e-5), "a")
        },
        |k| cube(k, tilted([15.0, 0.0, 5.0], 0.0), "b"),
        0.0,
    );
}

/// 計算が終わる組。ほぼ平行に触れる曲線の交点を解く時、次の候補が曲線の周期の何十億倍も離れた所へ飛ぶ。
/// そこから周期を 1 つずつ戻してはいけない(戻し終わるまで帰らず、この試験が終わらない)。
#[test]
fn nearly_touching_pairs_finish_when_a_step_lands_far_away() {
    right_or_refused(
        |k| {
            let o = [4.9999999469066285, 5.000000038400047, 14.999999913700583];
            cylinder(k, tilted(o, 1e-4), 5.0, "a")
        },
        |k| {
            let o = [2.467356282859965e-6, 3.04686636268504e-6, 5.000001139692623];
            cylinder(k, tilted(o, 0.0), 5.0, "b")
        },
        0.0,
    );
    right_or_refused(
        |k| {
            let o = [9.999997840489053, 4.999995680770207, -9.999997960083913];
            cube(k, tilted(o, 0.001), "a")
        },
        |k| cylinder(k, tilted([15.0, 5.0, -10.0], 1e-4), 5.0, "b"),
        // 円柱の半分。傾きの違いの分だけ、半円柱の体積 392.7 より大きい
        393.074,
    );
    right_or_refused(
        |k| {
            let o = [
                10.000003671830074,
                -4.892036989902211e-6,
                3.946122953792062e-6,
            ];
            cube(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [14.999996286409415, 5.000000120508372, 9.999998001119573];
            cylinder(k, tilted(o, 1e-4), 5.0, "b")
        },
        0.0,
    );
}

/// 円柱の面が継ぎ目(1 周した角度の始まりと終わりが重なる線)をまたいで残る組。継ぎ目を飛び越える所を
/// 面の縁として積分すると、形は正しいのに体積だけが違う。箱と筒、筒と輪、輪どうし。
/// `common` は、8 分木で細かく分けて数えた重なりの体積。
#[test]
fn a_face_left_across_its_seam_has_the_right_volume() {
    right_or_refused(
        |k| {
            let o = [14.99999800540388, -1.314001970692711e-6, 5.000003114091968];
            cube(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [2.21152717122693e-6, 5.0000024660994375, 4.99999671248231];
            tube(k, tilted(o, 0.0), "b")
        },
        0.0,
    );
    right_or_refused(
        |k| {
            let o = [5.000000044373094, 15.000000076714784, -8.087784750279111e-8];
            cube(k, tilted(o, 0.7), "a")
        },
        |k| {
            let o = [
                2.244731014604122e-7,
                14.999999568759318,
                7.644586655659046e-7,
            ];
            tube(k, tilted(o, 0.7), "b")
        },
        879.96,
    );
    right_or_refused(
        |k| {
            let o = [-3.581168385218271e-6, 4.999997757163815, 14.999995915122184];
            tube(k, tilted(o, 0.0), "a")
        },
        |k| {
            let o = [-10.000000036292827, 14.999999907078232, -10.000000090614408];
            ring(k, tilted(o, 0.0), "b")
        },
        81.75,
    );
    right_or_refused(
        |k| {
            let o = [14.999995843229561, -10.000002226476747, 14.999999311765178];
            ring(k, tilted(o, 1e-4), "a")
        },
        |k| {
            let o = [9.999999561201518, -10.000000251448792, 9.999999781366112];
            ring(k, tilted(o, 0.05), "b")
        },
        2326.73,
    );
}

/// 面の上に写した縁の曲線が、立体の縁から離れてしまう組。作り直せれば正しい体積で返し、作り直せない
/// 組(軸のそろった円柱どうし)は、体積の計算できない立体を返さずに断る。
#[test]
fn an_edge_that_leaves_its_face_is_put_back_or_refused() {
    right_or_refused(
        |k| {
            let o = [15.000003205538292, 5.000002582958633, 5.000000788367716];
            tube(k, tilted(o, 1e-5), "a")
        },
        |k| ring(k, tilted([-10.0, 15.0, 15.0], 0.0), "b"),
        81.77,
    );
    right_or_refused(
        |k| {
            let o = [-10.000000100069775, 10.000000665182947, 15.000000359374324];
            cylinder(k, tilted(o, 0.001), 5.0, "a")
        },
        |k| {
            let o = [-10.000000388744136, 9.999999982205315, 10.0000000324554];
            cylinder(k, tilted(o, 1e-5), 5.0, "b")
        },
        392.70,
    );
}

/// 交わりの線が 1 周まるごと足りない組(中心の同じ輪と、傾いた筒)。残りの線は閉じているので、線のそばを
/// 見るだけでは分からず、輪の半分がずれた体積の立体になる。
#[test]
fn a_whole_missing_intersection_loop_is_noticed() {
    right_or_refused(
        |k| ring(k, tilted([10.0, -10.0, -10.0], 0.0), "a"),
        |k| tube(k, tilted([10.0, -10.0, -10.0], 0.7), "b"),
        2295.93,
    );
}

/// つぶれた細い面の縁が面から外れていても、体積の正しい立体は断らない。輪と円柱、円柱どうし。
#[test]
fn an_edge_off_a_sliver_face_does_not_refuse_a_right_solid() {
    let k = SmlibKernel::new();
    let o = [
        8.732310976664121e-8,
        6.469323245525271e-8,
        14.999999935969575,
    ];
    let a = ring(&k, tilted(o, 0.0), "a");
    let o = [9.59092604585982e-7, 5.0000003262763375, 4.99999968425687];
    let b = cylinder(&k, tilted(o, 1e-5), 5.0, "b");
    let c = cylinder(&k, tilted([5.0, 0.0, 10.0], 1e-4), 5.0, "c");
    let o = [
        4.303673557031613e-6,
        -4.215141674944242e-6,
        9.999997281918581,
    ];
    let d = cylinder(&k, tilted(o, 1e-5), 5.0, "d");
    let (va, vc) = (k.volume(a).unwrap(), k.volume(c).unwrap());
    for (op, x, y, want) in [
        (BooleanOp::Subtract, a, b, va - 165.95),
        (BooleanOp::Intersect, a, b, 165.95),
        (BooleanOp::Union, c, d, 2.0 * vc - 307.09),
    ] {
        match k.boolean(op, x, y) {
            Ok(h) => {
                let got = k.volume(h).unwrap();
                assert!(
                    (got - want).abs() < 0.1,
                    "{op:?} の体積 {got}(正しくは {want})"
                );
            }
            Err(e) => assert!(
                !e.to_string().contains("面の縁が面に乗りません"),
                "{op:?}: {e}"
            ),
        }
    }
}

/// 確かめを足しても、傾きや接し方が普通の組は正しい体積で作れる: 面どうしが重なる箱、箱を抜ける円柱、
/// 箱の側面に内から接する円柱。
#[test]
fn plain_and_touching_pairs_are_still_made() {
    let k = SmlibKernel::new();
    let a = cube(&k, Plane::XY, "a");
    let quarter = std::f64::consts::PI * 9.0 / 4.0 * 10.0;
    for (b, common) in [
        (cube(&k, tilted([10.0, 0.0, 0.0], 0.0), "b"), 0.0),
        (cube(&k, tilted([5.0, 5.0, 0.0], 0.0), "b"), 250.0),
        (
            cylinder(&k, tilted([5.0, 5.0, 0.0], 0.0), 3.0, "b"),
            quarter * 4.0,
        ),
        (
            cylinder(&k, tilted([10.0, 10.0, 0.0], 0.0), 3.0, "b"),
            quarter,
        ),
        (
            cylinder(&k, tilted([7.0, 5.0, 2.0], 0.0), 3.0, "b"),
            quarter * 3.2,
        ),
    ] {
        let (va, vb) = (1000.0, k.volume(b).unwrap());
        for (op, want) in [
            (BooleanOp::Union, va + vb - common),
            (BooleanOp::Subtract, va - common),
            (BooleanOp::Intersect, common),
        ] {
            let got = k.volume(k.boolean(op, a, b).unwrap()).unwrap();
            assert!(
                (got - want).abs() < 1e-2,
                "{op:?} の体積 {got}(正しくは {want})"
            );
        }
    }
}

/// 裏どうしで向き合う 2 枚の円板を、輪になった 1 本の辺だけでつないだ薄い立体。つぶれた面の短い辺を
/// まとめるとできる形で、その辺を消すと面は 1 枚になり、頂点は残った面の縁に付く。消えた方の縁に
/// 付いたままだと、続く縫い合わせが解放済みの縁を読み、メモリの置かれ方によって落ちる。
#[test]
fn deleting_the_only_edge_of_two_faces_leaves_the_vertex_on_the_kept_face() {
    let (segments, lens) = crate::segments(&[&circle(5.0)]);
    let disc = |side: f64| {
        let plane = Plane {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, side, 0.0],
        };
        ffi::planar_sheet(&crate::jc_plane(&plane), &segments, &lens).unwrap()
    };
    let _g = ffi::lock_wait();
    assert_eq!(ffi::test_delete_shared_edge(&disc(1.0), &disc(-1.0)), Ok(0));
}

/// 表示と書き出しに使う三角形の網が囲む体積
fn mesh_volume(k: &SmlibKernel, h: ShapeHandle) -> f64 {
    let m = k.mesh(h, 0.001).unwrap();
    let corner = |i: u32| m.positions[i as usize].map(f64::from);
    m.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(corner);
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// 立体の体積が正しく、網も同じ形を囲む。立体と誤りのどちらになるかは版や環境で変わりうるので見ない。
fn mesh_agrees(k: &SmlibKernel, op: BooleanOp, a: ShapeHandle, b: ShapeHandle, want: f64) {
    let h = match k.boolean(op, a, b) {
        Ok(h) => h,
        Err(e) => return eprintln!("{op:?}: {e}"),
    };
    let (_, solids, voids) = k.check(h).unwrap();
    assert!(solids >= 1 && voids == 0, "立体 {solids} 空洞 {voids}");
    let (solid, mesh) = (k.volume(h).unwrap(), mesh_volume(k, h));
    assert!((solid - want).abs() < 0.1, "体積 {solid}(正しくは {want})");
    // 丸い面を 0.001 mm まで平らに近づける分は、どの組も 0.7 mm³ より小さい
    assert!(
        (mesh - solid).abs() < 1.0,
        "網の体積 {mesh}(立体は {solid})"
    );
}

/// 輪の継ぎ目に乗った縁を継ぎ目の反対の側に写すと、縁が面を横切り、網から輪の面が無くなるか欠ける。
/// 筒と輪の結合。
#[test]
fn an_edge_on_the_seam_is_meshed_on_the_side_of_its_neighbours() {
    let k = SmlibKernel::new();
    let o = [
        -10.000000059853802,
        6.48640631599265e-8,
        -2.972876999580245e-8,
    ];
    let a = tube(&k, tilted(o, 0.0), "a");
    let o = [
        14.999999534404962,
        10.000000842866152,
        -6.365959697733896e-7,
    ];
    let b = ring(&k, tilted(o, 1e-5), "b");
    mesh_agrees(&k, BooleanOp::Union, a, b, 11017.52);
    let o = [-3.581168385218271e-6, 4.999997757163815, 14.999995915122184];
    let a = tube(&k, tilted(o, 0.0), "a");
    let o = [-10.000000036292827, 14.999999907078232, -10.000000090614408];
    let b = ring(&k, tilted(o, 0.0), "b");
    mesh_agrees(&k, BooleanOp::Union, a, b, 11136.22);
}

/// 縁を面に写すのに途中で失敗すると、縁と端の点の許容差が何 mm にもなる。残ったままだと、網の丸い縁が
/// 1 本の線になる。筒と輪の交差、円柱どうしの結合。
#[test]
fn a_failed_projection_does_not_flatten_round_edges_in_the_mesh() {
    let k = SmlibKernel::new();
    let o = [15.000003205538292, 5.000002582958633, 5.000000788367716];
    let a = tube(&k, tilted(o, 1e-5), "a");
    let b = ring(&k, tilted([-10.0, 15.0, 15.0], 0.0), "b");
    mesh_agrees(&k, BooleanOp::Intersect, a, b, 81.77);
    let o = [15.000002984030669, -9.99999514480041, -9.71981723582709e-7];
    let a = cylinder(&k, tilted(o, 0.05), 5.0, "a");
    let o = [14.999999055707107, -9.999999855536007, 10.000000333987273];
    let b = cylinder(&k, tilted(o, 0.0), 5.0, "b");
    mesh_agrees(&k, BooleanOp::Union, a, b, 1567.10);
}

/// 触れ合う 2 つの形のブーリアンが、触れた点を離れた面の縁として残すと、網がその面をはみ出すか穴を埋める。
/// 円柱と筒の結合と切り取り。
#[test]
fn a_touching_point_away_from_a_face_does_not_change_its_mesh() {
    let k = SmlibKernel::new();
    let a = cylinder(&k, tilted([0.0, 10.0, 5.0], 1e-5), 5.0, "a");
    let o = [
        -9.999997013491745,
        -4.356410302752193e-6,
        4.9999954776576665,
    ];
    let b = tube(&k, tilted(o, 0.0), "b");
    mesh_agrees(&k, BooleanOp::Union, a, b, 6709.51);
    let a = tube(&k, tilted([10.0, 0.0, 15.0], 1e-4), "a");
    let b = cylinder(&k, tilted([0.0, 5.0, 15.0], 1e-5), 5.0, "b");
    mesh_agrees(&k, BooleanOp::Subtract, a, b, 5565.04);
}

/// 重なった 2 本の縁だけで囲まれた幅の無い面が、別の面の穴として残ると、網からその面が無くなる。
/// 残るかどうかはメモリの置かれ方で変わるので、結合と切り取りを続けて何度か作る。円柱から筒の切り取り。
#[test]
fn a_hole_without_width_does_not_remove_its_face_from_the_mesh() {
    for _ in 0..12 {
        let k = SmlibKernel::new();
        let o = [5.000001228603658, 10.000001984827884, -2.461529517316129e-6];
        let a = cylinder(&k, tilted(o, 1e-4), 5.0, "a");
        let o = [9.999999724219597, 4.99999962243696, 1.9178885358182084e-7];
        let b = tube(&k, tilted(o, 1e-4), "b");
        if let Err(e) = k.boolean(BooleanOp::Union, a, b) {
            eprintln!("Union: {e}");
        }
        mesh_agrees(&k, BooleanOp::Subtract, a, b, 145.21);
    }
}
