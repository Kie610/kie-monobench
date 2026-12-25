//! ウォームとウォームホイールの立体。押し出しやスイープの作り方(`Recipe`)に無いらせんの掃引と、
//! のどの輪を引く形をカーネルで直に作り、最後に演算(新規・結合・切り取り・交差)を対象へ効かせる。
//!
//! ウォーム: 歯底の円柱に、軸を含む平面の台形の歯をリード L でらせんに掃引した物を、条ごとに軸の向きへ
//! L / z₁ ずらして足し、長さの外へはみ出た歯を外径より太い円柱との交わりで切る。歯の中心は、輪郭の
//! 回す角の向きで、ボディの始まりの端(諸元の軸の点)から円ピッチ π m ごとに並ぶ。
//!
//! ウォームホイール: はすば歯車の形から、のどの輪(ホイールの軸のまわりに、半径 d₁/2 − m の円を
//! 軸の間 a の所、歯の幅の真ん中の平面で回した物)を引く。

use crate::kinds::worm;
use crate::tooth;
use kmb_cad::{Operation, Recipe, apply_recipe, checked_boolean, kernel_err};
use kmb_core::kernel::{self as k, BooleanOp, Helix, HelixSpan, ShapeHandle};
use kmb_core::{EvalCtx, EvalError, Plane, Profile, ProfileLoop, Region, Segment};
use kmb_interchange::{GearSpec, gear::Hand};
use std::f64::consts::{PI, TAU};

fn circle(plane: Plane, center: [f64; 2], radius: f64, name: &str) -> Profile {
    Profile {
        plane,
        regions: vec![Region {
            outer: ProfileLoop {
                edges: vec![tooth::edge(
                    name,
                    Segment::Circle { center, radius },
                    [center[0] + radius, center[1]],
                )],
            },
            holes: vec![],
        }],
    }
}

/// 軸の向き `d` と、回す角だけ回した半径の向き `x`。
fn frame(spec: &GearSpec) -> (k::P3, k::P3) {
    let d = k::normalize(spec.axis.direction);
    let x0 = k::normalize(spec.axis.reference);
    let y0 = k::cross(d, x0);
    let (sin, cos) = spec.phase.sin_cos();
    (d, k::add(k::scale(x0, cos), k::scale(y0, sin)))
}

/// ウォームの立体(新規のボディ)。`base` は歯の幅の始まりの端の軸の点、`length` は長さ。
pub(super) fn worm_tool(
    ctx: &EvalCtx<'_>,
    spec: &GearSpec,
    base: k::P3,
    length: f64,
    tag: &str,
) -> Result<ShapeHandle, EvalError> {
    let kernel = ctx.kernel();
    let m = spec.module;
    let d1 = 2.0 * spec.pitch_radius;
    let w = worm::Worm {
        starts: spec.starts,
        diameter: d1,
        length,
    };
    worm::validate(m, spec.pressure_angle, &w).map_err(EvalError::InvalidData)?;
    let (d, x) = frame(spec);
    let y = k::cross(d, x);
    let across = Plane {
        origin: base,
        x_axis: x,
        y_axis: y,
    };
    let root = d1 / 2.0 - 1.25 * m;
    let mut body = kernel
        .extrude(
            &circle(across, [0.0, 0.0], root, "root"),
            0.0,
            length,
            &format!("{tag}:root"),
        )
        .map_err(kernel_err)?;
    let lead = worm::lead(m, spec.starts);
    let pitch = PI * m;
    let corners = worm::tooth(m, spec.pressure_angle, d1);
    for s in 0..spec.starts {
        // 1 リード手前から始め、長さの 1 リード先まで掃引する(端は後で切る)
        let start = s as f64 * pitch - lead;
        let origin = k::add(base, k::scale(d, start));
        let edges = (0..4)
            .map(|i| {
                tooth::edge(
                    ["low", "lead", "tip", "trail"][i],
                    Segment::Line {
                        a: corners[i],
                        b: corners[(i + 1) % 4],
                    },
                    corners[i],
                )
            })
            .collect();
        let profile = Profile {
            plane: Plane {
                origin,
                x_axis: x,
                y_axis: d,
            },
            regions: vec![Region {
                outer: ProfileLoop { edges },
                holes: vec![],
            }],
        };
        let helix = Helix {
            origin,
            axis: d,
            left: spec.hand == Hand::Left,
            spans: vec![HelixSpan {
                turns: (length + 2.0 * lead) / lead,
                pitch: lead,
            }],
            blend: 0.0,
            run_out: None,
        };
        let thread = kernel
            .helical_sweep(&profile, &helix, &format!("{tag}:thread{s}"))
            .map_err(kernel_err)?;
        body = kernel
            .boolean(BooleanOp::Union, body, thread)
            .map_err(kernel_err)?;
    }
    // 長さの外の歯を切る(外径より太い円柱との交わり。側面が歯先と重ならない)
    let trim = kernel
        .extrude(
            &circle(across, [0.0, 0.0], d1 / 2.0 + 2.0 * m, "trim"),
            0.0,
            length,
            &format!("{tag}:end"),
        )
        .map_err(kernel_err)?;
    checked_boolean(kernel, BooleanOp::Intersect, body, trim).map_err(kernel_err)
}

/// ウォームホイールの立体(新規のボディ): はすば歯車の作り方 `helical` から、のどの輪を引く。
/// `base` は歯の幅の始まりの端の軸の点。
pub(super) fn wheel_tool(
    ctx: &EvalCtx<'_>,
    spec: &GearSpec,
    helical: &Recipe,
    base: k::P3,
    width: f64,
    worm_diameter: f64,
    tag: &str,
) -> Result<ShapeHandle, EvalError> {
    let kernel = ctx.kernel();
    let gear = apply_recipe(ctx, helical, None, tag)?;
    let m = spec.module;
    let a = worm::center_distance(m, worm_diameter, spec.teeth);
    let r = worm::throat_radius(m, worm_diameter);
    let d = k::normalize(spec.axis.direction);
    let x = k::normalize(spec.axis.reference);
    let middle = k::add(base, k::scale(d, width / 2.0));
    let ring = kernel
        .revolve(
            &circle(
                Plane {
                    origin: middle,
                    x_axis: x,
                    y_axis: d,
                },
                [a, 0.0],
                r,
                "throat",
            ),
            middle,
            d,
            TAU,
            &format!("{tag}:throat"),
        )
        .map_err(kernel_err)?;
    checked_boolean(kernel, BooleanOp::Subtract, gear, ring).map_err(kernel_err)
}

/// 新規のボディ `tool` に演算を効かせる(新規ならそのまま)。
pub(super) fn apply(
    ctx: &EvalCtx<'_>,
    tool: ShapeHandle,
    operation: Operation,
    target: Option<kmb_core::FeatureId>,
) -> Result<ShapeHandle, EvalError> {
    match (operation.boolean(), target) {
        (None, _) => Ok(tool),
        (Some(b), Some(t)) => {
            let target = kmb_cad::boolean_target(ctx, t)?;
            checked_boolean(ctx.kernel(), b, target, tool).map_err(kernel_err)
        }
        (Some(_), None) => Err(EvalError::InvalidData(
            "結合・切り取り・交差には対象のボディ(target)が必要です".into(),
        )),
    }
}
