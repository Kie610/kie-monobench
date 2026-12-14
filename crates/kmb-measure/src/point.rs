//! 点がボディの内・外・面の上のどれかを聞く、読むだけの操作。AI に作らせた形の穴やすきまが
//! 合っているかを、座標で確かめるのに使う(文書は変えない)。

use super::*;
use kmb_core::{
    Action, Arg, Context, Extension, Outcome, PointSide, Problem, ProblemKind, ShapePart, Table,
    TableColumn,
};

/// 点の内外を聞く操作。
pub const POINT_SIDE: &str = "inspect.point_side";

/// 面の上とみなす距離の既定(mm)。
const ON_FACE: f64 = 1e-3;

/// 点の内外を聞く操作。測る計算は組み立てより下の層(inspect)なので、名乗りは画面・CLI・MCP の
/// 共通の道(kmb-session の `module()`)が持つ。
///
/// 点は数で渡すので、作業空間のどれにも属さないまとまり(`GROUP`)に置き、ツールバーに出さない
/// (コマンド検索とコマンド欄からは、どの作業空間でも呼べる)。
pub struct PointCommands;

/// 作業空間に属さないまとまり。ツールバーはその作業空間のまとまりの操作だけを並べる。
const GROUP: &str = "inspect";

impl Extension for PointCommands {
    fn actions(&self, _cx: &Context<'_>) -> Vec<Action> {
        vec![
            Action::new(POINT_SIDE, "点の内外", GROUP)
                .args([
                    Arg::vector("at", "調べる点(mm)").required(),
                    Arg::feature("body", "調べるボディの機能の番号(省くと見えているボディすべて)"),
                    Arg::length("tolerance", "面の上とみなす距離(mm)").default(ON_FACE),
                ])
                .aliases("てんのないがい 点の内外 内側 外側 point inside outside classify")
                .hint("点が見えているボディの内・外・面の上のどれかと、いちばん近い面とそこでの外向きの向きを表に出す(点は数で指す)"),
        ]
    }

    fn run(&self, id: &str, cx: &Context<'_>) -> Option<Result<Outcome, Problem>> {
        (id == POINT_SIDE).then(|| point_side(cx))
    }
}

fn point_side(cx: &Context<'_>) -> Result<Outcome, Problem> {
    let at = cx
        .arg("at")
        .and_then(|v| {
            let a = v.as_array()?;
            let c: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
            (c.len() == 3 && c.iter().all(|x| x.is_finite())).then(|| [c[0], c[1], c[2]])
        })
        .ok_or("at は 3 つの数 [x, y, z](mm)で指定します")?;
    let tolerance = cx.arg_f64("tolerance")?.unwrap_or(ON_FACE);
    if tolerance.is_nan() || tolerance < 0.0 {
        return Err("tolerance は 0 以上の長さです".into());
    }
    let want = cx.arg("body").and_then(|v| v.as_u64());
    let errors = cx.report.error_count();
    if errors > 0 {
        return Err(Problem::new(
            ProblemKind::Compute,
            format!("再計算で誤りが {errors} 件あります"),
        ));
    }
    let bodies: Vec<(FeatureId, ShapeHandle)> = cx
        .visible_bodies()
        .into_iter()
        .filter(|(f, _)| want.is_none_or(|w| f.0 == w))
        .collect();
    if bodies.is_empty() {
        return Err(match want {
            Some(w) => format!("ボディ {w} は見えているボディにありません").into(),
            None => "ボディがありません".into(),
        });
    }
    let ids: Vec<FeatureId> = bodies.iter().map(|(f, _)| *f).collect();
    let labels = kmb_core::body_labels(cx.data, cx.registry, &ids);
    let kernel = cx.kernel.as_ref();
    // どのボディも形の作りから答えられない(対応していないカーネル)なら、表にせず断る
    let sides: Vec<_> = bodies
        .iter()
        .map(|(_, h)| kernel.classify_point(*h, at, tolerance))
        .collect();
    if let Some(Err(e @ kmb_core::KernelError::Unsupported(_))) = sides.first()
        && sides
            .iter()
            .all(|s| matches!(s, Err(kmb_core::KernelError::Unsupported(_))))
    {
        return Err(Problem::new(ProblemKind::Unavailable, e.to_string()));
    }
    let mut rows = Vec::new();
    for (((f, h), label), side) in bodies.iter().zip(labels).zip(sides) {
        let near = kernel.closest_point(*h, &ShapePart::Body, at);
        let side = match side {
            Ok(PointSide::Inside) => "内".to_string(),
            Ok(PointSide::Outside) => "外".to_string(),
            Ok(PointSide::Boundary) => "面の上".to_string(),
            Err(e) => format!("分からない({e})"),
        };
        let (face, distance, normal) = match near {
            Ok(c) => (
                c.face.unwrap_or_default(),
                mm(c.distance),
                c.normal.map(numbers).unwrap_or_default(),
            ),
            Err(_) => Default::default(),
        };
        rows.push(vec![f.0.to_string(), label, side, face, distance, normal]);
    }
    let col = TableColumn::new;
    Ok(Outcome::Table {
        title: "点の内外".into(),
        table: Table {
            key: POINT_SIDE.into(),
            columns: vec![
                col("body", "機能の番号", true, true),
                col("name", "ボディ", false, true),
                col("side", "位置", false, true),
                col("face", "いちばん近い面", false, true),
                col("distance", "面までの距離", true, true),
                col("normal", "面の外向きの向き", false, true),
            ],
            rows,
            note: format!("点 ({}) mm。面の上は {} mm の中", numbers(at), tolerance),
            ..Default::default()
        },
    })
}
