//! ボディのブーリアン(`solid.boolean@1`)。対象 1 つに、道具をいくつでも順に当てる。
use kmb_cad::*;
use kmb_core::{
    BooleanOp, EvalCtx, EvalError, Feature, FeatureId, Field, InputRef, Kernel, Outputs, RefKind,
    Registry, ShapeHandle, Value, WarningArg, WarningMessage,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const BOOLEAN: &str = "solid.boolean@1";

/// ボディの演算。例: `{"target": 2, "tool": 5, "operation": "cut"}`。道具が 2 つ以上なら
/// `"tool": [5, 7]`(1 つの時は前と同じく番号だけで書く)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BooleanFeature {
    pub target: FeatureId,
    #[serde(with = "kmb_core::one_or_many")]
    pub tool: Vec<FeatureId>,
    pub operation: Operation,
    /// 道具のボディを使い切らずに残す
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_tools: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Feature for BooleanFeature {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        if self.operation == Operation::New {
            return Err(EvalError::InvalidData(
                "ブーリアンの演算は join、cut、intersect のどれかです".into(),
            ));
        }
        if self.tool.is_empty() {
            return Err(EvalError::InvalidData(
                "道具のボディを選んでください".into(),
            ));
        }
        if self.tool.contains(&self.target) {
            return Err(EvalError::InvalidData(
                "対象のボディを道具にもしています。道具から外してください".into(),
            ));
        }
        Ok(std::iter::once(self.target)
            .chain(self.tool.iter().copied())
            .map(|f| output(f, "body"))
            .collect())
    }

    fn pass_through(&self) -> Vec<(String, InputRef)> {
        vec![("body".into(), output(self.target, "body"))]
    }

    fn keeps(&self) -> Vec<FeatureId> {
        if self.keep_tools {
            self.tool.clone()
        } else {
            Vec::new()
        }
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let ids: Vec<FeatureId> = std::iter::once(self.target)
            .chain(self.tool.iter().copied())
            .collect();
        let shapes = boolean_bodies(ctx, &ids)?;
        let first = shapes[0];
        let mut body = first;
        let b = self.operation.boolean().expect("inputs で確かめている");
        // 失敗した道具があっても残りを当てて、失敗した道具の名前を全部集める。形は 1 つでも失敗すれば
        // 作らない(一部の道具だけを当てた形を黙って出さない)
        let mut failed = Vec::new();
        // 当てても形が変わらなかった道具(`shapes` の番号)
        let mut idle = Vec::new();
        for (i, (id, tool)) in ids.iter().zip(&shapes).enumerate().skip(1) {
            match checked_boolean(ctx.kernel(), b, body, *tool) {
                Ok(next) => {
                    if self.tool.len() > 1 && unchanged(ctx.kernel(), body, next) {
                        idle.push(i);
                    }
                    body = next;
                }
                Err(e) if e.is_busy() => return Err(kernel_err(e)),
                Err(e) => failed.push(format!("道具の{}: {e}", named_body(ctx, *id))),
            }
        }
        if !failed.is_empty() {
            return Err(EvalError::Kernel(failed.join(" / ")));
        }
        let mut out: Outputs = [("body".to_string(), Value::Shape(body))].into();
        let detached = (self.operation == Operation::Join)
            .then(|| kmb_cad::detached_join(ctx.kernel(), first, body))
            .flatten();
        if let Some(m) = kmb_cad::unreached(ctx.kernel(), self.operation, first, body) {
            kmb_core::add_warning_messages(&mut out, vec![m]);
        } else if self.tool.len() > 1 && self.operation != Operation::Intersect {
            // 先の道具がもう取り除いた・足した所に重なるだけの道具は、届いているとみなす
            idle.retain(|i| self.misses(ctx.kernel(), first, shapes[*i]));
            if detached.is_some() {
                idle.extend(apart(ctx.kernel(), &shapes));
                idle.sort_unstable();
                idle.dedup();
            }
            if !idle.is_empty() {
                let names = idle.iter().map(|i| short_name(ctx, ids[*i])).collect();
                kmb_core::add_warning_messages(&mut out, vec![tools_unreached(names)]);
            }
        }
        if let Some(w) = detached {
            kmb_core::add_warnings(&mut out, vec![w]);
        }
        Ok(out)
    }
}

impl BooleanFeature {
    /// 道具 `tool` が、元の対象 `target` に当てても形を変えないか。計算できなければ、外れたとは言わない。
    fn misses(&self, kernel: &dyn Kernel, target: ShapeHandle, tool: ShapeHandle) -> bool {
        self.operation
            .boolean()
            .and_then(|b| checked_boolean(kernel, b, target, tool).ok())
            .is_some_and(|after| unchanged(kernel, target, after))
    }
}

/// 対象(`shapes` の先頭)に、直にもほかの道具を通しても付いていない道具の番号。2 つを足した塊の数が
/// 別々の塊の数の和より減れば、付いているとみなす。外形の箱が離れた組は、足さずに離れていると分かる。
fn apart(kernel: &dyn Kernel, shapes: &[ShapeHandle]) -> Vec<usize> {
    let measured: Option<Vec<_>> = shapes
        .iter()
        .map(|s| Some((kernel.bounds(*s).ok()?, kmb_cad::piece_count(kernel, *s)?)))
        .collect();
    let Some(measured) = measured else {
        return Vec::new();
    };
    let joined = |i: usize, j: usize| {
        let (((alo, ahi), na), ((blo, bhi), nb)) = (measured[i], measured[j]);
        let near = (0..3).all(|k| alo[k] <= bhi[k] + 1e-6 && blo[k] <= ahi[k] + 1e-6);
        // 足せない組は、付いているとみなす(確かでない道具を名指ししない)
        near && checked_boolean(kernel, BooleanOp::Union, shapes[i], shapes[j])
            .ok()
            .and_then(|u| kmb_cad::piece_count(kernel, u))
            .is_none_or(|n| n < na + nb)
    };
    let mut left: Vec<usize> = (1..shapes.len()).collect();
    let mut next = vec![0];
    while let Some(i) = next.pop() {
        let (found, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|j| joined(i, *j));
        next.extend(found);
        left = rest;
    }
    left
}

/// 注意に並べるボディの名前。部品に入っていれば「部品/ボディ」(どの言語の文にも入れるので、名前だけ)。
fn short_name(ctx: &EvalCtx<'_>, body: FeatureId) -> String {
    let name = ctx.body_label(body);
    match ctx.component_label(body) {
        Some(c) => format!("{c}/{name}"),
        None => name,
    }
}

/// 幾つもの道具のうち、対象に届いていない道具だけを名指しする注意。
fn tools_unreached(names: Vec<String>) -> WarningMessage {
    let names = names.join("・");
    WarningMessage {
        id: "feature-boolean-tools-unreached-warning".into(),
        fallback: format!(
            "道具のボディ「{names}」は、対象のボディに届いていません。位置か大きさを見直してください"
        ),
        args: [("names".into(), WarningArg::Text(names))].into(),
    }
}

/// 機能の種類を登録する。
pub fn register(reg: &mut Registry) {
    reg.register_described(
        solid(BOOLEAN, "ブーリアン")
            .menu("修正")
            .icon("boolean")
            .pinned()
            .order(-30)
            .hint("対象のボディに、道具のボディを結合、切り取り、交差する(道具はいくつでも)")
            .aliases("ぶーりあん boolean けつごう きりとり union subtract")
            .field(
                Field::pick("target", "ターゲットボディ", &[RefKind::Body], 1, Some(1))
                    .not_mesh()
                    .help("残すボディ。3D のビューでボディの面をクリックして選ぶ"),
            )
            .field(
                Field::pick("tool", "ツールボディ", &[RefKind::Body], 1, None)
                    .not_mesh()
                    .help("当てるボディ(いくつでも)。もう一度クリックすると外す"),
            )
            .field(Field::choice("operation", "演算", &OPERATIONS[1..]))
            .field(
                Field::bool("keep_tools", "ツールを維持")
                    .help("入れると、道具のボディを消さずに残す(同じ道具を別のボディにも使う時)"),
            )
            .template(json!({"operation": "cut"})),
        |d| Ok(Box::new(parse::<BooleanFeature>(d)?)),
    );
}

/// この crate の名乗り(登録する種類)。組み立て(kmb-bundle)が 1 回だけ並べる。
pub fn module() -> kmb_core::Module {
    kmb_core::Module::new("kmb-cad-boolean", register)
}
