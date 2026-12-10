//! ほかのタブの重い計算が形状カーネルを使っている間も、このタブの画面が待たずに描けるか。
//! 形状カーネル(SMLib)の錠はすべての文書で 1 つなので、[`kmb_bundle::occupy_kernel`] でほかの文書の
//! 計算を作り、錠を持っている間に戻ったか([`kmb_bundle::KernelHeld::still_held`])で確かめる。

use super::*;
use egui_kittest::Harness;
use kmb_samples::reference_document;
use std::time::Duration;

/// 錠を持ち続ける上限(速さの確かめではない。待ってしまった時に試験が止まらないように放す)。
const LIMIT: Duration = Duration::from_secs(60);

fn settled() -> Workspace {
    let mut ws = Workspace::open(reference_document(), None, true, kmb_bundle::modules());
    ws.wait();
    assert!(!ws.cur.scene.bodies.is_empty());
    ws
}

fn edge_count(ws: &mut Workspace) -> usize {
    ws.scene_edges().iter().map(|(_, e)| e.len()).sum()
}

#[test]
fn the_view_keeps_its_meshes_and_edges_while_another_tab_computes() {
    let mut ws = settled();
    let shown = ws.cur.scene.bodies.len();
    let kernel = ws.cur.work.kernel().clone();
    let edges = edge_count(&mut ws);
    assert!(edges > 0);
    let busy = kmb_bundle::occupy_kernel(LIMIT);
    // 網の細かさを替える(網を作り直す)・辺を問い合わせ直す・ボディの種類を確かめる
    ws.cur.scene.set_tolerance(kernel.as_ref(), 0.2);
    ws.cur.edge_cache = Default::default();
    // 一度数えた形の辺は、カーネルが形ごとに控えていて錠を待たずに返す(まだ数えていない形は
    // 使用中で戻る。kmb-kernel-smlib の tests/busy.rs)
    assert_eq!(edge_count(&mut ws), edges, "辺はカーネルの控えから出す");
    ws.cur.scene.set_body_kinds(kernel.as_ref());
    assert!(busy.still_held(), "ほかのタブの計算が終わるのを待った");
    assert!(ws.cur.scene.is_pending(), "作り直しを待つ");
    assert_eq!(ws.cur.scene.bodies.len(), shown, "前の網のまま描く");
    // 計算が終われば作り直す
    drop(busy);
    assert!(ws.cur.scene.retry(kernel.as_ref()));
    assert!(!ws.cur.scene.is_pending());
    assert_eq!(ws.cur.scene.bodies.len(), shown);
    assert!(edge_count(&mut ws) > 0, "辺を問い合わせ直した");
}

#[test]
fn frames_of_this_tab_are_drawn_while_another_tab_computes() {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), settled());
    h.run();
    let busy = kmb_bundle::occupy_kernel(LIMIT);
    // 描画の設定で網の細かさを替え(こまの中で網を作り直す)、こまを描く
    let shown = h.state().cur.scene.bodies.len();
    h.state_mut().win.layout.render.mesh = kmb_ui_view3d::render::MeshDetail::Coarse;
    for _ in 0..3 {
        h.step();
    }
    assert!(busy.still_held(), "ほかのタブの計算が終わるのを待った");
    assert!(h.state().cur.scene.is_pending(), "作り直しを待つ");
    assert_eq!(h.state().cur.scene.bodies.len(), shown, "前の網のまま描く");
    drop(busy);
    h.run();
    assert!(
        !h.state().cur.scene.is_pending(),
        "計算が終わったら作り直す"
    );
}

fn blocks_in_the_background() -> Harness<'static, Workspace> {
    let doc = crate::assembly::components_tests::three_blocks_doc();
    let mut ws = Workspace::open(doc, None, true, kmb_bundle::modules());
    ws.wait();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, ws: &mut Workspace| ws.ui(ui), ws);
    h.run();
    h
}

/// 確かめること: 干渉を調べる間(形状カーネルが塞がっていても)操作がすぐ戻り、窓のこまを描き続け、
/// 調べ終わると表の窓に出る。錠を持っている間に戻ったかで確かめ、壁時計の時間には頼らない。
#[test]
fn the_window_keeps_drawing_while_interference_is_checked() {
    let mut h = blocks_in_the_background();
    let busy = kmb_bundle::occupy_kernel(LIMIT);
    h.state_mut().run_action("asm.interference");
    assert!(busy.still_held(), "調べ終わるまで操作が戻らなかった");
    assert!(h.state().is_running(), "裏で調べている");
    for _ in 0..3 {
        h.step();
    }
    assert!(busy.still_held(), "調べている間にこまを描けなかった");
    assert!(h.state().table_view().is_none(), "表は調べ終わってから出す");
    drop(busy);
    h.state_mut().wait_task();
    let (title, t) = h.state().table_view().expect("表の窓");
    assert_eq!(title, "干渉");
    assert_eq!(t.rows.len(), 1, "{:?}", t.rows);
    assert_eq!(t.rows[0][1], "2000.000");
}

/// 確かめること: 干渉を調べている途中で中止すると、途中までの組で表を出さずに止まる
/// (残りの組に干渉が無いと読まれないように)。
#[test]
fn interference_can_be_cancelled() {
    let mut h = blocks_in_the_background();
    let busy = kmb_bundle::occupy_kernel(LIMIT);
    h.state_mut().run_action("asm.interference");
    assert!(h.state().is_running());
    h.state_mut().cancel_task();
    drop(busy);
    h.state_mut().wait_task();
    assert!(!h.state().is_running());
    assert!(h.state().table_view().is_none(), "途中までの表は出さない");
}
