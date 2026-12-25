//! ねじ(`solid.thread@1`): 円筒の面にねじの属性を付けるか、溝を引いて山の形を作る。
//! 面の径から近い呼び(M6×1 など)を提案し、呼び径とピッチを見せる。
//!
//! 円筒の向き・径・長さは、平らな面と直角に交わる円の辺([`kmb_core::Kernel::arc_edges`])から
//! 求める。外ねじ(ボス)か内ねじ(穴)かは、円の辺の内か外に平らな面があるかと、辺が出っ張りか
//! へこみかで決める(ボスの上の縁は内・出っ張り、根もとは外・へこみ。穴の口は外・出っ張り、
//! 止まり穴の底は内・へこみ)。

use kmb_cad::*;
use kmb_core::kernel::{self as k, P3};
use kmb_core::{
    Action, Context, EvalCtx, EvalError, Extension, Feature, FeatureId, Field, Gesture, Handle,
    InputRef, Outcome, Outputs, Place, Registry, ShapeHandle, Value,
};
use serde::{Deserialize, Serialize};

use super::is_default;

pub const THREAD: &str = "solid.thread@1";
/// 円筒の面をクリックしてねじを付ける操作。
pub const THREAD_ON_FACE: &str = "cad.thread";

/// メートルねじの呼び径と、並目・細目のピッチ(mm)。ISO 261・ISO 262 の第 1 選択と、よく使う
/// 第 2 選択(M14・M18・M22・M27・M33)。
pub const METRIC: &[(f64, f64, &[f64])] = &[
    (1.6, 0.35, &[0.2]),
    (2.0, 0.4, &[0.25]),
    (2.5, 0.45, &[0.35]),
    (3.0, 0.5, &[0.35]),
    (3.5, 0.6, &[0.35]),
    (4.0, 0.7, &[0.5]),
    (5.0, 0.8, &[0.5]),
    (6.0, 1.0, &[0.75]),
    (8.0, 1.25, &[1.0, 0.75]),
    (10.0, 1.5, &[1.25, 1.0]),
    (12.0, 1.75, &[1.5, 1.25]),
    (14.0, 2.0, &[1.5]),
    (16.0, 2.0, &[1.5]),
    (18.0, 2.5, &[2.0, 1.5]),
    (20.0, 2.5, &[2.0, 1.5]),
    (22.0, 2.5, &[2.0, 1.5]),
    (24.0, 3.0, &[2.0]),
    (27.0, 3.0, &[2.0]),
    (30.0, 3.5, &[2.0]),
    (33.0, 3.5, &[2.0]),
    (36.0, 4.0, &[3.0]),
];

/// ねじの族。管用は平行ねじだけを扱う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Metric,
    Unified,
    Pipe,
}

/// ねじの呼び。寸法はすべて mm。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub family: Family,
    /// 呼び径(ねじ山の外径)
    pub major: f64,
    pub pitch: f64,
    /// メートルの並目、またはユニファイの UNC か。
    pub coarse: bool,
    nominal: &'static str,
    tap: f64,
    /// 管用の平行内ねじ Rp か。
    pipe_internal: bool,
}

/// ASME B1.1 の呼び径(in)、UNC・UNF の山数と、切削タップ用の代表下穴(in)。
/// 下穴はねじ山の基本の谷の径とは別の、切削のための値。
struct Unified {
    nominal: &'static str,
    inch: f64,
    tpi: [u16; 2],
    tap: [f64; 2],
}

#[rustfmt::skip]
const UNIFIED: &[Unified] = &[
    Unified { nominal: "#4", inch: 0.112, tpi: [40, 48], tap: [0.0890, 0.0935] },
    Unified { nominal: "#5", inch: 0.125, tpi: [40, 44], tap: [0.1015, 0.1040] },
    Unified { nominal: "#6", inch: 0.138, tpi: [32, 40], tap: [0.1065, 0.1130] },
    Unified { nominal: "#8", inch: 0.164, tpi: [32, 36], tap: [0.1360, 0.1360] },
    Unified { nominal: "#10", inch: 0.190, tpi: [24, 32], tap: [0.1495, 0.1590] },
    Unified { nominal: "#12", inch: 0.216, tpi: [24, 28], tap: [0.1770, 0.1820] },
    Unified { nominal: "1/4", inch: 0.25, tpi: [20, 28], tap: [0.2010, 0.2130] },
    Unified { nominal: "5/16", inch: 0.3125, tpi: [18, 24], tap: [0.2570, 0.2720] },
    Unified { nominal: "3/8", inch: 0.375, tpi: [16, 24], tap: [0.3125, 0.3320] },
    Unified { nominal: "7/16", inch: 0.4375, tpi: [14, 20], tap: [0.3680, 25.0 / 64.0] },
    Unified { nominal: "1/2", inch: 0.5, tpi: [13, 20], tap: [27.0 / 64.0, 29.0 / 64.0] },
    Unified { nominal: "9/16", inch: 0.5625, tpi: [12, 18], tap: [31.0 / 64.0, 13.0 / 25.4] },
    Unified { nominal: "5/8", inch: 0.625, tpi: [11, 18], tap: [17.0 / 32.0, 14.5 / 25.4] },
    Unified { nominal: "3/4", inch: 0.75, tpi: [10, 16], tap: [21.0 / 32.0, 11.0 / 16.0] },
    Unified { nominal: "7/8", inch: 0.875, tpi: [9, 14], tap: [49.0 / 64.0, 13.0 / 16.0] },
    Unified { nominal: "1", inch: 1.0, tpi: [8, 12], tap: [7.0 / 8.0, 59.0 / 64.0] },
    Unified { nominal: "1-1/8", inch: 1.125, tpi: [7, 12], tap: [63.0 / 64.0, 1.0 + 3.0 / 64.0] },
    Unified { nominal: "1-1/4", inch: 1.25, tpi: [7, 12], tap: [1.0 + 7.0 / 64.0, 1.0 + 11.0 / 64.0] },
    Unified { nominal: "1-3/8", inch: 1.375, tpi: [6, 12], tap: [1.0 + 7.0 / 32.0, 1.0 + 19.0 / 64.0] },
    Unified { nominal: "1-1/2", inch: 1.5, tpi: [6, 12], tap: [1.0 + 11.0 / 32.0, 1.0 + 27.0 / 64.0] },
];

/// ISO 228-1・ISO 7-1 の管用平行ねじの基本寸法。呼びの数は外径(in)ではない。
struct Pipe {
    nominal: &'static str,
    major: f64,
    tpi: u16,
    tap: f64,
}

#[rustfmt::skip]
const PIPE: &[Pipe] = &[
    Pipe { nominal: "1/8", major: 9.728, tpi: 28, tap: 8.8 },
    Pipe { nominal: "1/4", major: 13.157, tpi: 19, tap: 11.8 },
    Pipe { nominal: "3/8", major: 16.662, tpi: 19, tap: 15.25 },
    Pipe { nominal: "1/2", major: 20.955, tpi: 14, tap: 19.0 },
    Pipe { nominal: "3/4", major: 26.441, tpi: 14, tap: 24.5 },
    Pipe { nominal: "1", major: 33.249, tpi: 11, tap: 30.75 },
    Pipe { nominal: "1 1/4", major: 41.910, tpi: 11, tap: 39.5 },
];

fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Size {
    /// 保存する名前。メートルは `M6x1`、ユニファイは `1/4-20 UNC`、管用は `G1/4`・`Rp1/4`。
    pub fn name(&self) -> String {
        match self.family {
            Family::Metric => format!("M{}x{}", num(self.major), num(self.pitch)),
            Family::Unified => format!(
                "{}-{:.0} {}",
                self.nominal,
                25.4 / self.pitch,
                if self.coarse { "UNC" } else { "UNF" }
            ),
            Family::Pipe => format!(
                "{}{}",
                if self.pipe_internal { "Rp" } else { "G" },
                self.nominal
            ),
        }
    }

    /// 見せる名前。メートルの区切りには × を使う。
    pub fn label(&self) -> String {
        self.name().replace('x', "×")
    }

    fn series_label(&self) -> &'static str {
        match self.family {
            Family::Metric => {
                if self.coarse {
                    "並目"
                } else {
                    "細目"
                }
            }
            Family::Unified => {
                if self.coarse {
                    "UNC"
                } else {
                    "UNF"
                }
            }
            Family::Pipe => "管用平行",
        }
    }

    /// 内ねじの代表下穴。メートル並目の表にある呼びは穴の機能と同じ値。
    pub fn tap_drill(&self) -> f64 {
        if self.family != Family::Metric {
            return self.tap;
        }
        match crate::THREADS.iter().find(|t| {
            self.coarse
                && (t.major - self.major).abs() < 1e-9
                && (t.pitch - self.pitch).abs() < 1e-9
        }) {
            Some(t) => t.tap_drill,
            None => self.major - self.pitch,
        }
    }
}

/// 族ごとに、径の小さい順、同じ径なら並目が先の呼び。
pub fn sizes() -> Vec<Size> {
    let mut out = Vec::new();
    for (major, coarse, fine) in METRIC {
        for (i, pitch) in std::iter::once(coarse).chain(fine.iter()).enumerate() {
            out.push(Size {
                family: Family::Metric,
                major: *major,
                pitch: *pitch,
                coarse: i == 0,
                nominal: "",
                tap: 0.0,
                pipe_internal: false,
            });
        }
    }
    for row in UNIFIED {
        for i in 0..2 {
            out.push(Size {
                family: Family::Unified,
                major: row.inch * 25.4,
                pitch: 25.4 / f64::from(row.tpi[i]),
                coarse: i == 0,
                nominal: row.nominal,
                tap: row.tap[i] * 25.4,
                pipe_internal: false,
            });
        }
    }
    for row in PIPE {
        for pipe_internal in [false, true] {
            out.push(Size {
                family: Family::Pipe,
                major: row.major,
                pitch: 25.4 / f64::from(row.tpi),
                coarse: true,
                nominal: row.nominal,
                tap: row.tap,
                pipe_internal,
            });
        }
    }
    out
}

fn fraction(s: &str) -> Option<f64> {
    let n = match s.split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok()?,
        None => s.parse::<f64>().ok()?,
    };
    (n.is_finite() && n > 0.0).then_some(n)
}

/// 分数と帯分数の呼びを読む。管用では呼びの数字であり、外径への換算には使わない。
fn nominal_inch(s: &str) -> Option<f64> {
    if s.trim().starts_with('-') {
        return None;
    }
    let s = s.trim().replace(['"', '″'], "");
    let s = s
        .strip_suffix("INCH")
        .or_else(|| s.strip_suffix("IN"))
        .unwrap_or(&s)
        .trim();
    if let Some(n) = s.strip_prefix('#') {
        let n = n.trim().parse::<u16>().ok()?;
        return Some(0.060 + 0.013 * f64::from(n));
    }
    let s = s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" /", "/")
        .replace("/ ", "/")
        .replace('-', " ");
    let parts: Vec<_> = s.split_whitespace().collect();
    match &parts[..] {
        [whole, part] if !whole.contains('/') && part.contains('/') => {
            Some(whole.parse::<f64>().ok()? + fraction(part)?)
        }
        [single] => fraction(single),
        _ => None,
    }
}

fn unified_parts(name: &str) -> Option<(f64, u16, Option<bool>)> {
    let s = name.trim();
    let (s, coarse) = match s.strip_suffix("UNC") {
        Some(s) => (s, Some(true)),
        None => match s.strip_suffix("UNF") {
            Some(s) => (s, Some(false)),
            None => (s, None),
        },
    };
    let (nominal, tpi) = s.trim().rsplit_once('-')?;
    Some((nominal_inch(nominal)?, tpi.trim().parse().ok()?, coarse))
}

fn pipe_parts(name: &str) -> Option<(bool, &str)> {
    name.strip_prefix("RP")
        .map(|s| (true, s.trim()))
        .or_else(|| name.strip_prefix('G').map(|s| (false, s.trim())))
}

/// メートル、ユニファイ、管用平行ねじの呼びを読む。族とピッチ・山数の矛盾は受けない。
pub fn parse_size(name: &str) -> Option<Size> {
    let upper = name.trim().to_ascii_uppercase().replace('×', "X");
    if upper.starts_with('M') {
        let s: String = upper.chars().filter(|c| !c.is_whitespace()).collect();
        let s = s.strip_prefix('M')?;
        let (major, pitch) = match s.split_once('X') {
            Some((d, p)) => (d.parse::<f64>().ok()?, Some(p.parse::<f64>().ok()?)),
            None => (s.parse::<f64>().ok()?, None),
        };
        return sizes().into_iter().find(|s| {
            s.family == Family::Metric
                && (s.major - major).abs() < 1e-9
                && pitch.map_or(s.coarse, |p| (s.pitch - p).abs() < 1e-9)
        });
    }
    if let Some((internal, nominal)) = pipe_parts(&upper) {
        let d = nominal_inch(nominal)?;
        let row = PIPE
            .iter()
            .find(|r| (nominal_inch(r.nominal).unwrap_or(0.0) - d).abs() < 1e-9)?;
        return sizes().into_iter().find(|s| {
            s.family == Family::Pipe && s.nominal == row.nominal && s.pipe_internal == internal
        });
    }
    let (major, tpi, coarse) = unified_parts(&upper)?;
    sizes().into_iter().find(|s| {
        s.family == Family::Unified
            && (s.major - major * 25.4).abs() < 1e-9
            && (s.pitch - 25.4 / f64::from(tpi)).abs() < 1e-9
            && coarse.is_none_or(|c| s.coarse == c)
    })
}

/// 表に無い呼びの誤り。族に応じた近い呼びと、正しい書き方を示す。
pub fn unknown_size(name: &str) -> String {
    let head = format!("ねじの呼び「{name}」は表にありません");
    let upper = name.trim().to_ascii_uppercase().replace('×', "X");
    if let Some((internal, nominal)) = pipe_parts(&upper) {
        let prefix = if internal { "Rp" } else { "G" };
        let near = nominal_inch(nominal)
            .map(|d| {
                let below = PIPE
                    .iter()
                    .rev()
                    .find(|r| nominal_inch(r.nominal).unwrap_or(0.0) <= d);
                let above = PIPE
                    .iter()
                    .find(|r| nominal_inch(r.nominal).unwrap_or(0.0) >= d);
                let mut names: Vec<_> = below
                    .into_iter()
                    .chain(above)
                    .map(|r| format!("{prefix}{}", r.nominal))
                    .collect();
                names.dedup();
                names.join(" と ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{prefix}1/8 と {prefix}1/4"));
        return format!(
            "{head}。管用の平行ねじは {prefix}1/4 のように書きます。近い呼びは {near}。テーパねじは扱いません"
        );
    }
    if upper.starts_with('R') {
        return format!(
            "{head}。テーパねじ R・Rc は扱いません。平行ねじ G1/4・Rp1/4 は別の種類です"
        );
    }
    if !upper.starts_with('M')
        && (upper.contains(['#', '/', '-']) || upper.ends_with("UNC") || upper.ends_with("UNF"))
    {
        let near = unified_parts(&upper)
            .map(|(d, _, _)| d)
            .or_else(|| nominal_inch(&upper))
            .map(|d| {
                let rows: Vec<_> =
                    if let Some(row) = UNIFIED.iter().find(|r| (r.inch - d).abs() < 1e-9) {
                        vec![row]
                    } else {
                        UNIFIED
                            .iter()
                            .rev()
                            .find(|r| r.inch < d)
                            .into_iter()
                            .chain(UNIFIED.iter().find(|r| r.inch > d))
                            .collect()
                    };
                rows.into_iter()
                    .map(|r| {
                        format!(
                            "{}-{} UNC・{}-{} UNF",
                            r.nominal, r.tpi[0], r.nominal, r.tpi[1]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" と ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "#4-40 UNC・#4-48 UNF".into());
        return format!(
            "{head}。近い呼びは {near}。並目 UNC・細目 UNF と山数を合わせて書いてください(例: 1/4-20 UNC・1/4-28 UNF)"
        );
    }
    let compact: String = upper.chars().filter(|c| !c.is_whitespace()).collect();
    let d = compact
        .strip_prefix('M')
        .and_then(|r| r.split('X').next())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    let Some(d) = d else {
        return format!(
            "{head}。M と呼び径で書き、細目はピッチを付けます(例: M6、M6x0.75)。ほかの族は 1/4-20 UNC・G1/4・Rp1/4 のように書きます"
        );
    };
    let pitches = |(major, coarse, fine): &(f64, f64, &[f64])| {
        let fine: Vec<String> = fine.iter().map(|p| num(*p)).collect();
        format!(
            "M{} のピッチは {}(並目)・{}(細目)",
            num(*major),
            num(*coarse),
            fine.join("・")
        )
    };
    if let Some(row) = METRIC.iter().find(|r| (r.0 - d).abs() < 1e-9) {
        return format!("{head}。{}", pitches(row));
    }
    let below = METRIC.iter().rev().find(|r| r.0 < d);
    let above = METRIC.iter().find(|r| r.0 > d);
    let near: Vec<String> = below
        .into_iter()
        .chain(above)
        .map(|(m, c, fine)| {
            let fine: Vec<String> = fine.iter().map(|p| num(*p)).collect();
            format!("M{}(並目 {}・細目 {})", num(*m), num(*c), fine.join("・"))
        })
        .collect();
    let example = below
        .or(above)
        .map(|(m, _, fine)| format!("M{}x{}", num(*m), num(fine[0])))
        .unwrap_or_default();
    format!(
        "{head}。近い呼びは {}。細目はピッチを付けて書きます(例: {example})",
        near.join(" と ")
    )
}

/// 面の径 `diameter` に近い順の呼び(同じ近さなら並目)。おねじもめねじも呼び径で比べる
/// (穴もねじの呼び径の概形で作ることが多いので、6 mm の穴は M6)。
pub fn suggest(diameter: f64) -> Vec<Size> {
    let mut v = sizes();
    v.sort_by(|a, b| {
        let da = (a.major - diameter).abs();
        let db = (b.major - diameter).abs();
        da.total_cmp(&db).then(b.coarse.cmp(&a.coarse))
    });
    v
}

/// 円筒 `c` に近い順の呼び。おねじもめねじも呼び径で比べる(穴もねじの呼び径の概形で作ることが
/// 多いので、6 mm の穴は M6)。ただし、めねじの径が表の下穴とちょうど
/// 同じなら、その呼びを先にする(JC のネジ穴で開けた M6 の 5 mm は M5 でなく M6)。
pub fn suggest_for(c: &Cylinder) -> Vec<Size> {
    let mut v = suggest(c.diameter);
    promote_tap_match(&mut v, c, false);
    v
}

/// 円筒の径が表の寸法と一致するとみなす幅(mm)。
const DIAMETER_MATCH: f64 = 1e-3;

/// 新しく付けるねじで、呼びを省いた時はメートルを優先し、ほかの族は寸法が一致する時だけ選ぶ。
fn automatic_size(c: &Cylinder) -> Size {
    let near = suggest_for(c);
    let matches = |s: &&Size| (s.major - c.diameter).abs() < DIAMETER_MATCH || tap_matches(s, c);
    near.iter()
        .filter(|s| s.family == Family::Metric)
        .find(matches)
        .or_else(|| {
            near.iter()
                .filter(|s| s.family != Family::Metric && (c.internal || !s.pipe_internal))
                .find(matches)
        })
        .or_else(|| near.iter().find(|s| s.family == Family::Metric))
        .copied()
        .expect("メートルの呼びがある")
}

/// 内ねじはメートルの並目と、ユニファイ・管用の表の下穴を照合する。
fn tap_matches(s: &Size, c: &Cylinder) -> bool {
    c.internal
        && (s.family != Family::Metric || s.coarse)
        && (s.tap_drill() - c.diameter).abs() < DIAMETER_MATCH
}

/// 下穴と一致する呼びを先にする。省略した呼びは保存された表の範囲だけを使う。
fn promote_tap_match(v: &mut Vec<Size>, c: &Cylinder, v1: bool) {
    if let Some(i) = v.iter().position(|s| {
        tap_matches(s, c)
            && (!v1
                || crate::THREADS.iter().any(|row| {
                    crate::shape::v1_thread_row(row) && (row.major - s.major).abs() < 1e-9
                }))
    }) {
        let size = v.remove(i);
        v.insert(0, size);
    }
}

/// 呼びを省いた保存データの既定。候補の追加で、保存したねじの種類を変えない。
fn v1_suggestions(c: &Cylinder) -> Vec<Size> {
    let mut v = suggest(c.diameter);
    v.retain(|size| size.family == Family::Metric);
    promote_tap_match(&mut v, c, true);
    v
}

/// 呼びの径と面の径の違いを許す幅(これを越えると注意を出す)。
fn tolerance(s: &Size) -> f64 {
    0.05 + 0.25 * s.pitch
}

/// 円筒 `c` の径が呼び `size` に合わない時の注意(合えば無し)。めねじは下穴の径か呼び径の
/// どちらかに合えばよく、合わなければ下穴の径を添える(例: M6 なら下穴は 5 mm)。
fn mismatch(c: &Cylinder, size: &Size, near: &Size) -> Option<String> {
    let tol = tolerance(size);
    let major = c.diameter - size.major;
    if !c.internal {
        return (major.abs() > tol).then(|| {
            format!(
                "面の径 {} mm は {} の呼び径 {} mm と {} mm 違います(面の径に近いのは {})",
                num(c.diameter),
                size.label(),
                num(size.major),
                num(major.abs()),
                near.label()
            )
        });
    }
    let tap = size.tap_drill();
    if (c.diameter - tap).abs() <= tol || major.abs() <= tol {
        return None;
    }
    Some(format!(
        "穴の径 {} mm は {} に合いません({} なら下穴は {} mm、呼び径は {} mm。穴の径に近いのは {})",
        num(c.diameter),
        size.label(),
        size.label(),
        num(tap),
        num(size.major),
        near.label()
    ))
}

pub use kmb_cad::cylinder::{Cylinder, cylinder_of};

/// 平らな面を選んだ時の案内。ねじ穴は穴の機能で作る。
pub const FLAT_FACE: &str = "平らな面にはねじを付けられません(ねじは円筒の面に付けます)。平らな面にねじ穴をあける時は、穴の機能で「ねじ穴のタイプ」をねじ穴にしてください";

/// ねじを付ける円筒の面。平らな面なら、穴の機能でねじ穴を作る道を案内する。
fn thread_cylinder(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
) -> Result<Cylinder, String> {
    cylinder_of(kernel, body, face).map_err(|why| {
        let flat = kernel
            .faces(body)
            .is_ok_and(|fs| fs.iter().any(|f| f.name == face && f.planar.is_some()));
        if flat { FLAT_FACE.to_string() } else { why }
    })
}

/// 3D のビューにねじ山の陰影を付ける印。ねじは開いた端(穴の口・ボスの先。出っ張りの円の辺)から
/// `length`(省くと面の全長)だけ続く。両端とも開いていれば(貫通の穴)軸の向きの手前の端から。
/// 両端の分からない面(円の辺が片側だけ)は印を出さない。
pub fn mark_of(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
    c: &Cylinder,
    pitch: f64,
    length: Option<f64>,
) -> Option<kmb_interchange::ThreadMark> {
    let ends: Vec<(f64, bool)> = kernel
        .arc_edges(body)
        .ok()?
        .into_iter()
        .filter(|e| e.faces[1] == face)
        .filter_map(|e| Some((k::dot(k::sub(e.arc?.center, c.center), c.axis), e.convex)))
        .collect();
    let lo = ends.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
    let hi = ends.iter().map(|e| e.0).fold(f64::NEG_INFINITY, f64::max);
    let full = hi - lo;
    if full <= 1e-9 || full.is_nan() {
        return None;
    }
    let open = |t: f64| {
        ends.iter()
            .any(|&(u, convex)| convex && (u - t).abs() < 1e-6)
    };
    let from_hi = open(hi) && !open(lo);
    let (t, axis) = if from_hi {
        (hi, k::scale(c.axis, -1.0))
    } else {
        (lo, c.axis)
    };
    Some(kmb_interchange::ThreadMark {
        start: k::add(c.center, k::scale(c.axis, t)),
        axis,
        length: length.unwrap_or(full).min(full),
        radius: c.diameter / 2.0,
        pitch,
        internal: c.internal,
    })
}

/// ねじの巻く向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    #[default]
    Right,
    Left,
}

/// 属性だけを残すか、溝を切って山の形を作るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    #[default]
    Cosmetic,
    Modeled,
}

/// 奥の端で溝を逃がすか、深さを保ったまま止めるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    RunOut,
    Abrupt,
}

/// 両方のねじの機能で同じ欄を使う。
pub(crate) fn form_fields() -> Vec<Field> {
    vec![
        Field::choice(
            "form",
            "ねじ山",
            &[("cosmetic", "属性のみ"), ("modeled", "形を作る")],
        ),
        Field::opt_expr("clearance", "すき間")
            .length()
            .only("form", "modeled", "cosmetic")
            .help("径で指定するすき間。空なら 0 mm"),
        Field::choice(
            "end",
            "奥の端",
            &[("run_out", "切り上げ"), ("abrupt", "切りっぱなし")],
        )
        .only("form", "modeled", "cosmetic"),
        Field::bool("flip", "反対の端から始める").only("form", "modeled", "cosmetic"),
    ]
}

pub(crate) fn form_args() -> Vec<kmb_core::Arg> {
    vec![
        kmb_core::Arg::choice(
            "form",
            "ねじ山",
            &[("cosmetic", "属性のみ"), ("modeled", "形を作る")],
        ),
        kmb_core::Arg::length("clearance", "ねじ山のすき間(径、mm)"),
        kmb_core::Arg::choice(
            "end",
            "ねじの奥の端",
            &[("run_out", "切り上げ"), ("abrupt", "切りっぱなし")],
        ),
        kmb_core::Arg::flag("flip", "反対の端からねじを始める"),
    ]
}

/// 60 度の台形の溝で作れる呼びだけを受ける。
pub(crate) fn validate_modeled_size(size: Size) -> Result<(), String> {
    if size.family == Family::Pipe {
        Err("管用平行ねじ G・Rp は 55 度の山と谷・頂の丸みが必要です。55 度のねじ山の形はまだ作れません。属性のみを使ってください".into())
    } else {
        Ok(())
    }
}

/// 円筒の両端。出っ張りの端を優先し、両端が自由なら軸の正の側から始める。
/// ねじの溝の始まりの向き(軸に直角)。円筒の面の端の閉じた辺の継ぎ目の点の向きを使う。継ぎ目は
/// ボディと一緒に動くので、回して置いた軸や、回して写した軸でも、溝の始まりが軸の同じ所に来る
/// (世界の向きで決めると、軸を回しても溝の始まりが回らない)。始まりの端 `start` の辺を先に見る。
/// 継ぎ目の点が無ければ、軸に直角な世界の向きを使う。
fn start_direction(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
    c: &Cylinder,
    start: P3,
) -> Result<P3, EvalError> {
    let across = |p: P3, center: P3| {
        let d = k::sub(p, center);
        let d = k::sub(d, k::scale(c.axis, k::dot(d, c.axis)));
        (k::dot(d, d) > 1e-12).then(|| k::normalize(d))
    };
    let mut seams: Vec<(f64, P3)> = Vec::new();
    for e in kernel.arc_edges(body).map_err(kernel_err)? {
        let Some(arc) = e
            .arc
            .filter(|a| a.sweep.abs() > std::f64::consts::TAU - 1e-6)
        else {
            continue;
        };
        if e.faces[1] == face
            && let Some(dir) = across(e.a, arc.center)
        {
            let gap = k::sub(arc.center, start);
            seams.push((k::dot(gap, gap), dir));
        }
    }
    if seams.is_empty() {
        // 面取りと円筒の境のように平らな面を持たない端は、閉じた曲がった辺の始まりの点を使う
        for e in kernel.curve_edges(body).map_err(kernel_err)? {
            let closed = k::dot(k::sub(e.a, e.b), k::sub(e.a, e.b)) <= 1e-12;
            if closed && e.faces.iter().any(|n| n == face) {
                let t = k::dot(k::sub(e.a, c.center), c.axis);
                let center = k::add(c.center, k::scale(c.axis, t));
                if let Some(dir) = across(e.a, center) {
                    let gap = k::sub(center, start);
                    seams.push((k::dot(gap, gap), dir));
                }
            }
        }
    }
    seams.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(seams.first().map_or_else(
        || {
            k::normalize(k::cross(
                c.axis,
                if c.axis[2].abs() < 0.9 {
                    [0.0, 0.0, 1.0]
                } else {
                    [0.0, 1.0, 0.0]
                },
            ))
        },
        |s| s.1,
    ))
}

fn modeled_ends(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
    c: &Cylinder,
    flip: bool,
) -> Result<(P3, P3, f64, bool), EvalError> {
    let mut ends: Vec<_> = kernel
        .arc_edges(body)
        .map_err(kernel_err)?
        .into_iter()
        .filter(|e| e.faces[1] == face)
        .filter_map(|e| Some((e.arc?.center, e.convex)))
        .collect();
    if ends.len() < 2 {
        // 面取りと円筒の境は平らな面を持たない。既知の軸と径に一致する閉じた円の辺だけを補う。
        for edge in kernel.curve_edges(body).map_err(kernel_err)? {
            if !edge.faces.iter().any(|name| name == face)
                || edge.curve.len() < 4
                || k::dot(k::sub(edge.a, edge.b), k::sub(edge.a, edge.b)) > 1e-12
            {
                continue;
            }
            let t = k::dot(k::sub(edge.a, c.center), c.axis);
            let center = k::add(c.center, k::scale(c.axis, t));
            let circular = edge.curve.iter().all(|p| {
                let d = k::sub(*p, center);
                k::dot(d, c.axis).abs() <= 1e-6
                    && (k::dot(d, d).sqrt() - c.diameter / 2.0).abs() <= 1e-6
            });
            if circular {
                ends.push((center, edge.convex));
            }
        }
    }
    ends.sort_by(|a, b| k::dot(a.0, c.axis).total_cmp(&k::dot(b.0, c.axis)));
    ends.dedup_by(|a, b| k::dot(k::sub(a.0, b.0), c.axis).abs() < 1e-6);
    let (Some(lo), Some(hi)) = (ends.first(), ends.last()) else {
        return Err(EvalError::InvalidData(
            "ねじの両端の円を持つ円筒の面を選んでください".into(),
        ));
    };
    let full = k::dot(k::sub(hi.0, lo.0), c.axis);
    if full <= 1e-6 {
        return Err(EvalError::InvalidData(
            "ねじの両端が分かりません。両端の円を持つ円筒の面を選んでください".into(),
        ));
    }
    if !lo.1 && !hi.1 {
        return Err(EvalError::InvalidData(
            "ねじの両端がへこんでいます。開いた端のある円筒の面を選んでください".into(),
        ));
    }
    let from_hi = (hi.1 || !lo.1) != flip;
    Ok(if from_hi {
        (hi.0, k::scale(c.axis, -1.0), full, lo.1)
    } else {
        (lo.0, c.axis, full, hi.1)
    })
}

/// 溝の台形と、壁の径に対する作れる範囲。
fn groove(
    c: &Cylinder,
    size: Size,
    clearance: f64,
) -> Result<([[f64; 2]; 4], f64, f64), EvalError> {
    let bad = |s: String| EvalError::InvalidData(s);
    validate_modeled_size(size).map_err(bad)?;
    if !clearance.is_finite() || clearance < 0.0 {
        return Err(bad("すき間は 0 mm 以上にしてください".into()));
    }
    let p = size.pitch;
    let h = 3f64.sqrt() / 2.0 * p;
    let radius = c.diameter / 2.0;
    let root = if c.internal {
        size.major / 2.0 + clearance / 2.0
    } else {
        size.major / 2.0 - 5.0 * h / 8.0 - clearance / 2.0
    };
    let rim = radius + if c.internal { -0.05 * p } else { 0.05 * p };
    let half_root = if c.internal { p / 16.0 } else { p / 8.0 };
    let depth = if c.internal { root - rim } else { rim - root };
    let half = half_root + depth / 3f64.sqrt();
    if half * 2.0 > 0.98 * p {
        return Err(bad(if c.internal {
            format!(
                "下穴 {} mm が小さすぎます。下穴を大きくしてください",
                num(c.diameter)
            )
        } else {
            format!(
                "軸の径 {} mm が呼び {} に対して太すぎて山の先が無くなります。{} mm 以下にしてください",
                num(c.diameter),
                size.label(),
                num(size.major - clearance)
            )
        }));
    }
    if root <= 1e-6
        || if c.internal {
            radius >= root - 0.1 * p
        } else {
            radius <= root + 0.1 * p
        }
    {
        return Err(bad(if c.internal {
            "下穴が大きすぎて山ができません。下穴の径を小さくしてください".into()
        } else {
            "軸が細すぎて山ができません。軸の径を大きくしてください".into()
        }));
    }
    Ok((
        [
            [root, -half_root],
            [rim, -half],
            [rim, half],
            [root, half_root],
        ],
        half,
        depth + 0.05 * p,
    ))
}

/// 円筒の壁に共通の道具を掃引し、ボディから 1 回だけ引く。
#[allow(clippy::too_many_arguments)]
pub(crate) fn cut_modeled(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
    size: Size,
    length: Option<f64>,
    clearance: f64,
    end: End,
    flip: bool,
    hand: Hand,
    tag: &str,
) -> Result<(ShapeHandle, Vec<String>), EvalError> {
    validate_modeled_size(size).map_err(EvalError::InvalidData)?;
    let c = cylinder_of(kernel, body, face).map_err(EvalError::InvalidData)?;
    let (start, axis, full, through) = modeled_ends(kernel, body, face, &c, flip)?;
    let (vertices, half, run_radial) = groove(&c, size, clearance)?;
    let p = size.pitch;
    let run_length = if end == End::RunOut { p / 4.0 } else { 0.0 };
    // おねじの奥がへこんだ端(肩)なら、山を肩の面まで通せる。めねじの止まり穴は奥が穴の底なので通さない
    let shoulder = !through && !c.internal;
    let short_of_end = full - run_length - half;
    let maximum = if through || shoulder {
        full
    } else {
        short_of_end
    };
    let length = length.unwrap_or(maximum);
    if !length.is_finite() || length <= 0.0 || (!through && length > maximum + 1e-6) {
        return Err(EvalError::InvalidData(format!(
            "ねじの長さは最大 {} mm です。0 より大きく、この長さ以下にしてください",
            num(maximum.max(0.0))
        )));
    }
    let escape = through && length >= full - 1e-6;
    if length > full + 1e-6 {
        return Err(EvalError::InvalidData(format!(
            "ねじの長さは最大 {} mm です。この長さ以下にしてください",
            num(full)
        )));
    }
    // 肩の手前で止めると溝の幅が肩に掛かる長さなら、肩の面まで全周で同じ深さに切る(切れ残りを作らず、
    // ナットが肩まで入る)。溝は肩の先まで回し、肩の面で切りそろえる
    let to_shoulder = shoulder && length > short_of_end + 1e-6;
    let distance = if escape {
        full + p
    } else if to_shoulder {
        full + p + half
    } else {
        length
    };
    let turns = (distance + p) / p;
    let radial = start_direction(kernel, body, face, &c, start)?;
    let origin = k::add(start, k::scale(axis, -p));
    let profile = k::Profile {
        plane: k::Plane {
            origin,
            x_axis: radial,
            y_axis: axis,
        },
        regions: vec![k::Region {
            outer: k::ProfileLoop {
                edges: (0..4)
                    .map(|i| k::ProfileEdge {
                        curve: None,
                        name: format!("e{i}"),
                        segment: k::Segment::Line {
                            a: vertices[i],
                            b: vertices[(i + 1) % 4],
                        },
                        reversed: false,
                    })
                    .collect(),
            },
            holes: vec![],
        }],
    };
    let helix = k::Helix {
        origin,
        axis,
        left: hand == Hand::Left,
        spans: vec![k::HelixSpan { turns, pitch: p }],
        blend: 0.0,
        run_out: (end == End::RunOut && !escape && !to_shoulder).then_some(k::HelixRun {
            turns: 0.25,
            radial: if c.internal { -run_radial } else { run_radial },
        }),
    };
    let mut tool = kernel
        .helical_sweep(&profile, &helix, tag)
        .map_err(kernel_err)?;
    if to_shoulder {
        // 肩の面から始まりの側へ、溝の道具をすべて含む円柱で切りそろえる
        let face = k::Plane {
            origin: k::add(start, k::scale(axis, full)),
            x_axis: radial,
            y_axis: k::cross(axis, radial),
        };
        let reach = vertices.iter().map(|v| v[0]).fold(0.0, f64::max) + p;
        let keep = kernel
            .extrude(
                &k::Profile {
                    plane: face,
                    regions: vec![k::Region {
                        outer: k::ProfileLoop {
                            edges: vec![k::ProfileEdge {
                                curve: None,
                                name: "shoulder".into(),
                                segment: k::Segment::Circle {
                                    center: [0.0, 0.0],
                                    radius: reach,
                                },
                                reversed: false,
                            }],
                        },
                        holes: vec![],
                    }],
                },
                -(full + 2.0 * p + half),
                0.0,
                &format!("{tag}:shoulder"),
            )
            .map_err(kernel_err)?;
        tool = kernel
            .boolean(k::BooleanOp::Intersect, tool, keep)
            .map_err(kernel_err)?;
    }
    let result = kernel
        .boolean(k::BooleanOp::Subtract, body, tool)
        .map_err(kernel_err)?;
    let count = turns + helix.run_out.map_or(0.0, |r| r.turns);
    let warnings = if count > 100.0 {
        vec![format!(
            "ねじ山が {} 巻きあり、再計算に時間がかかります",
            num(count)
        )]
    } else {
        vec![]
    };
    Ok((result, warnings))
}

/// 写したねじの山の形の決め([`Recipe::Thread`] の `modeled`)。式は元のねじで値にしてある。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ModeledSpec {
    size: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    clearance: f64,
    end: End,
    flip: bool,
    hand: Hand,
}

/// 写した位置の面に、山の形を作るねじを切る([`kmb_cad::ThreadCut`])。
fn cut_copy(
    kernel: &dyn kmb_core::Kernel,
    body: ShapeHandle,
    face: &str,
    spec: &serde_json::Value,
    tag: &str,
) -> Result<(ShapeHandle, Vec<String>), EvalError> {
    let spec: ModeledSpec = parse(spec)?;
    let size =
        parse_size(&spec.size).ok_or_else(|| EvalError::InvalidData(unknown_size(&spec.size)))?;
    cut_modeled(
        kernel,
        body,
        face,
        size,
        spec.length,
        spec.clearance,
        spec.end,
        spec.flip,
        spec.hand,
        tag,
    )
}

/// 円筒の面にねじの属性を付けるか、山の形を作る。
/// 例: `{"target": 3, "face": "f3:side", "size": "M6x1"}`。`size` を省くと面の径に近い呼び。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub target: FeatureId,
    pub face: String,
    /// 呼び(例: `M6x1`、`M6` は並目)。空なら面の径に近い呼び
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub size: String,
    /// ねじの長さ。省くと面の全長
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub hand: Hand,
    #[serde(default, skip_serializing_if = "is_default")]
    pub form: Form,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub end: End,
    #[serde(default, skip_serializing_if = "is_default")]
    pub flip: bool,
}

impl Exprs for Thread {
    fn exprs_mut(&mut self) -> Vec<&mut String> {
        self.length
            .iter_mut()
            .chain(self.clearance.iter_mut())
            .collect()
    }
}

/// ねじの呼びを決め、注意の文を返す。
fn resolve(t: &Thread, c: &Cylinder) -> Result<(Size, Vec<String>), String> {
    let near = if t.size.trim().is_empty() {
        v1_suggestions(c)
    } else {
        suggest_for(c)
    };
    let size = if t.size.trim().is_empty() {
        near[0]
    } else {
        parse_size(&t.size).ok_or_else(|| {
            format!(
                "{}(面の径に近いのは {})",
                unknown_size(&t.size),
                near[0].label()
            )
        })?
    };
    if size.family == Family::Pipe && size.pipe_internal && !c.internal {
        return Err("Rp は管用の平行内ねじです。穴の円筒の面を選んでください".into());
    }
    if t.form == Form::Modeled {
        validate_modeled_size(size)?;
    }
    Ok((size, mismatch(c, &size, &near[0]).into_iter().collect()))
}

impl Feature for Thread {
    fn inputs(&self) -> Result<Vec<InputRef>, EvalError> {
        let mut v = vec![output(self.target, "body")];
        v.extend(expr_refs(self)?);
        Ok(v)
    }

    fn pass_through(&self) -> Vec<(String, InputRef)> {
        vec![("body".into(), output(self.target, "body"))]
    }

    fn evaluate(&self, ctx: &mut EvalCtx<'_>) -> Result<Outputs, EvalError> {
        let body = body_of(ctx, self.target)?;
        let c = thread_cylinder(ctx.kernel(), body, &self.face).map_err(EvalError::InvalidData)?;
        let (size, mut warn) = resolve(self, &c).map_err(EvalError::InvalidData)?;
        let mut thread_length = None;
        if let Some(src) = &self.length {
            let l = length(ctx, src, "ねじの長さ")?;
            thread_length = Some(l);
            if l <= 0.0 {
                return Err(EvalError::InvalidData(
                    "ねじの長さは 0 より大きくしてください".into(),
                ));
            }
            if c.length > 0.0 && l > c.length + 1e-6 {
                warn.push(format!(
                    "ねじの長さ {} mm が面の長さ {} mm より長くなっています",
                    num(l),
                    num(c.length)
                ));
            }
        }
        let near = suggest_for(&c);
        let choices: Vec<kmb_core::Choice> = near
            .iter()
            .enumerate()
            .map(|(i, s)| kmb_core::Choice {
                icon: String::new(),
                value: s.name(),
                label: format!(
                    "{}(呼び径 {} mm・ピッチ {} mm・{}){}",
                    s.label(),
                    num(s.major),
                    num(s.pitch),
                    s.series_label(),
                    if i == 0 && c.internal {
                        " ← 穴の径に近い"
                    } else if i == 0 {
                        " ← 面の径に近い"
                    } else {
                        ""
                    }
                ),
            })
            .collect();
        let mut modeled = None;
        let result = if self.form == Form::Modeled {
            let clearance = self
                .clearance
                .as_deref()
                .map(|s| length(ctx, s, "すき間"))
                .transpose()?
                .unwrap_or(0.0);
            modeled = Some(
                serde_json::to_value(ModeledSpec {
                    size: size.name(),
                    length: thread_length,
                    clearance,
                    end: self.end,
                    flip: self.flip,
                    hand: self.hand,
                })
                .map_err(|e| EvalError::Other(e.to_string()))?,
            );
            let (result, warnings) = cut_modeled(
                ctx.kernel(),
                body,
                &self.face,
                size,
                thread_length,
                clearance,
                self.end,
                self.flip,
                self.hand,
                &tag(ctx),
            )?;
            warn.extend(warnings);
            result
        } else {
            body
        };
        let mut out: Outputs = [
            ("body".to_string(), Value::Shape(result)),
            ("sizes".to_string(), kmb_core::choices_value(choices)),
        ]
        .into();
        kmb_core::add_warnings(&mut out, warn);
        let marks: Vec<_> = (self.form == Form::Cosmetic)
            .then(|| {
                mark_of(
                    ctx.kernel(),
                    body,
                    &self.face,
                    &c,
                    size.pitch,
                    thread_length,
                )
            })
            .flatten()
            .into_iter()
            .collect();
        if !marks.is_empty() {
            out.insert(
                kmb_interchange::THREAD_MARKS_OUTPUT.into(),
                kmb_core::Payload::to_value(&kmb_interchange::ThreadMarks {
                    marks: marks.clone(),
                }),
            );
        }
        // パターン・ミラーが、写した位置の同じ円筒の面に同じねじを付け直せるように
        out.insert(
            "recipe".into(),
            kmb_core::Payload::to_value(&Recipe::Thread {
                face: (&c).into(),
                modeled,
                marks,
            }),
        );
        Ok(out)
    }

    fn rename_param(&self, old: &str, new: &str) -> Result<Option<serde_json::Value>, EvalError> {
        rename(self, old, new)
    }
}

/// 機能の種類を登録する。
pub fn register(reg: &mut Registry) {
    reg.register_described(
        solid(THREAD, "ねじ")
            .icon("thread")
            .hint("円筒の面にメートル・ユニファイ・管用平行ねじを付ける。属性のみか、ねじ山の形を作るかを選べる")
            .aliases("ねじ ネジ thread タップ おねじ めねじ")
            .field(Field::output("target", "対象", "body").not_mesh())
            .field(Field::info("face", "円筒の面"))
            .field(
                Field::text("size", "呼び")
                    .help("空ならメートルの呼びを優先。インチ・管用は呼び径(めねじは下穴も)と面の径の差が 0.001 mm 未満の時だけ選ぶ。一覧は面の径に近い順")
                    .suggest_own("sizes"),
            )
            .field(Field::opt_expr("length", "長さ").length().help("空なら面の全長。形を作る時、おねじは肩の面まで山を切り、止まり穴のめねじは奥の余裕を残した最大長さ"))
            .field(Field::choice(
                "hand",
                "方向",
                &[("right", "右ねじ"), ("left", "左ねじ")],
            ))
            .fields(form_fields())
            .retarget(kmb_core::Retarget::Face { key: "face".into() }),
        |d| Ok(Box::new(parse::<Thread>(d)?)),
    );
    reg.provide(std::sync::Arc::new(kmb_cad::ThreadCut(cut_copy)));
}

/// ねじの操作。
pub struct ThreadCommands;

/// クリックした円筒の面にねじを付ける(呼びは面の径に近いもの。CLI・MCP は引数 `face` と `feature`、
/// `size` で指定もできる)。
fn thread_on_face(cx: &Context<'_>) -> Result<Outcome, kmb_core::Problem> {
    let face = cx
        .arg("face")
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| cx.picked.map(|p| p.face.clone()))
        .ok_or("ねじを付ける円筒の面をクリックしてください")?;
    let feature = cx
        .arg("feature")
        .and_then(|v| v.as_u64())
        .map(FeatureId)
        .or_else(|| cx.picked.map(|p| p.feature))
        .or_else(|| kmb_cad::default_body(cx, &[], None))
        .ok_or("ボディがありません")?;
    let Some(Value::Shape(body)) = cx.output(feature, "body") else {
        return Err(format!("{feature} はボディではありません").into());
    };
    let c = thread_cylinder(cx.kernel.as_ref(), *body, &face)?;
    let mut data = Thread {
        target: feature,
        face,
        size: String::new(),
        length: None,
        hand: Hand::Right,
        form: Form::Cosmetic,
        clearance: None,
        end: End::RunOut,
        flip: false,
    };
    data.size = match cx.arg("size").and_then(|v| v.as_str()) {
        Some(s) => parse_size(s).ok_or_else(|| unknown_size(s))?.name(),
        None => match hole_size(cx, &data.face) {
            Some(s) => s.name(),
            None => automatic_size(&c).name(),
        },
    };
    if let Some(v) = cx.arg("form") {
        data.form = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    }
    if let Some(v) = cx.arg("end") {
        data.end = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    }
    data.clearance = cx.arg_f64("clearance")?.map(|c| format!("{c} mm"));
    data.flip = cx.arg("flip").and_then(|v| v.as_bool()).unwrap_or(false);
    Ok(Outcome::insert(
        "ねじを付ける",
        THREAD,
        format!("ねじ{}", cx.count_of(THREAD) + 1),
        serde_json::to_value(data).map_err(|e| e.to_string())?,
    ))
}

/// 面 `face` を作った機能が JC のネジ穴(穴の機能でネジ穴を選んだ物)なら、そのネジの呼び(並目)。
fn hole_size(cx: &Context<'_>, face: &str) -> Option<Size> {
    let f = cx.data.feature(kmb_core::face_feature(face)?)?;
    if f.type_id != crate::HOLE {
        return None;
    }
    let h: crate::Hole = serde_json::from_value(f.data.clone()).ok()?;
    if h.tap != crate::Tap::Tapped {
        return None;
    }
    parse_size(h.size.as_deref().unwrap_or(crate::DEFAULT_SIZE))
}

/// ねじの機能 `id` の要約(呼び径・ピッチ・内か外か・長さ)。
fn summary(cx: &Context<'_>, id: FeatureId) -> Option<String> {
    let f = cx.data.feature(id)?;
    if f.type_id != THREAD {
        return None;
    }
    let t: Thread = serde_json::from_value(f.data.clone()).ok()?;
    let Some(Value::Shape(body)) = cx.output(t.target, "body") else {
        return None;
    };
    let c = cylinder_of(cx.kernel.as_ref(), *body, &t.face).ok()?;
    let (s, _) = resolve(&t, &c).ok()?;
    let length = match &t.length {
        Some(l) if !l.trim().is_empty() => format!("長さ {l}"),
        _ if t.form == Form::Modeled => "長さ 自動(端に合わせた最大)".into(),
        _ if c.length > 0.0 => format!("長さ {} mm(全長)", num(c.length)),
        _ => "全長".into(),
    };
    Some(format!(
        "{}の{}: 呼び径 {} mm・ピッチ {} mm({})・{}・{}。面の径 {} mm{}",
        s.label(),
        if c.internal {
            "めねじ(内)"
        } else {
            "おねじ(外)"
        },
        num(s.major),
        num(s.pitch),
        s.series_label(),
        if t.hand == Hand::Left {
            "左ねじ"
        } else {
            "右ねじ"
        },
        length,
        num(c.diameter),
        if c.internal {
            format!("(下穴の目安 {} mm)", num(s.tap_drill()))
        } else {
            String::new()
        }
    ))
}

impl Extension for ThreadCommands {
    fn actions(&self, cx: &Context<'_>) -> Vec<Action> {
        let none = cx.visible_bodies().is_empty();
        vec![
            Action::new(THREAD_ON_FACE, "ねじ", "cad")
                .args([
                    kmb_core::Arg::text("face", "ねじを付ける円筒の面の名前(省くと選んでいる面)"),
                    kmb_core::Arg::feature("feature", "面を持つ機能の番号"),
                    kmb_core::Arg::text("size", "ねじの呼び(M6・1/4-20 UNC・G1/4・Rp1/4 など。省くとメートルを優先して面の径から選ぶ)"),
                ].into_iter().chain(form_args()))
                .menu("作成")
                .icon("thread")
                .aliases("ねじ ネジ thread タップ おねじ めねじ")
                .hint("押してから円筒の面(ボスの外側か穴の内側)をクリックすると、面の径に近いねじの呼びとピッチが入る。呼び・長さ・向き・ねじ山は欄で直し、OK か Enter で決める。平らな面のねじ穴は、穴の機能で「ねじ穴のタイプ」をねじ穴にして作る")
                // 円筒の面を指定する操作はメニューから始める。
                .at(&[Place::Menu])
                .disabled_if(none.then_some("ボディがありません")),
        ]
    }

    fn run(&self, id: &str, cx: &Context<'_>) -> Option<Result<Outcome, kmb_core::Problem>> {
        (id == THREAD_ON_FACE).then(|| thread_on_face(cx))
    }

    fn handles(&self, id: &str, cx: &Context<'_>) -> Option<Vec<Handle>> {
        // 先に円筒の面を選んでいれば、その面に付ける(面をクリックする手順を飛ばす。穴・フィレットと同じ)
        let picked_cylinder = cx.arg("face").is_none()
            && cx.picked.is_some_and(|p| {
                matches!(cx.output(p.feature, "body"), Some(Value::Shape(b))
                    if cylinder_of(cx.kernel.as_ref(), *b, &p.face).is_ok())
            });
        (id == THREAD_ON_FACE && !picked_cylinder).then(|| {
            vec![Handle::new(
                "face",
                "ねじを付ける円筒の面(ボスの外側か穴の内側)をクリック",
                Gesture::AnyFace,
            )]
        })
    }

    fn summary(&self, cx: &Context<'_>, id: FeatureId) -> Option<String> {
        summary(cx, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_thread_families_parse_and_keep_their_designations() {
        for (name, major, tpi, canonical) in [
            (" 1/4 - 20 unc ", 6.35, 20.0, "1/4-20 UNC"),
            ("#10-32 unf", 4.826, 32.0, "#10-32 UNF"),
            ("1-1/2-6", 38.1, 6.0, "1-1/2-6 UNC"),
            ("g 1 / 8", 9.728, 28.0, "G1/8"),
            ("Rp 1 1/4", 41.91, 11.0, "Rp1 1/4"),
        ] {
            let size = parse_size(name).unwrap_or_else(|| panic!("{name} が読める"));
            assert!((size.major - major).abs() < 1e-9, "{name}");
            assert!((size.pitch - 25.4 / tpi).abs() < 1e-9, "{name}");
            assert_eq!(size.name(), canonical);
            assert_eq!(parse_size(&size.name()), Some(size));
        }
        assert!(
            parse_size("#10-24 UNF").is_none(),
            "並目と細目を取り違えない"
        );
    }

    #[test]
    fn expanded_thread_spellings_and_invalid_series_are_unambiguous() {
        for (name, canonical) in [
            ("1/4-20", "1/4-20 UNC"),
            (" 1 / 4 in - 28 unf ", "1/4-28 UNF"),
            ("1/4\"-20 UNC", "1/4-20 UNC"),
            ("1/4″-20 unc", "1/4-20 UNC"),
            ("1 1/2-12 UNF", "1-1/2-12 UNF"),
            ("1.5-6", "1-1/2-6 UNC"),
            ("g 1-1/4", "G1 1/4"),
            ("rP 1 / 4", "Rp1/4"),
            (" m 6 × 0.75 ", "M6x0.75"),
        ] {
            assert_eq!(parse_size(name).unwrap().name(), canonical, "{name}");
        }
        for name in [
            "1/4-0",
            "1/4-20 UNF",
            "#10-24 UNF",
            "G0",
            "Rp-1/4",
            "-1/4-20",
            "1/0-20",
            "GNaN",
            "R1/4",
            "Rc1/4",
        ] {
            assert!(parse_size(name).is_none(), "{name}");
        }
    }

    #[test]
    fn modeled_new_families_use_sixty_degree_grooves_or_explain_pipe_rejection() {
        // 確かめること: 新しい呼びの 60 度の溝と、55 度の管用ねじの明示的な拒否。
        for name in ["M24", "1/4-20 UNC"] {
            let size = parse_size(name).unwrap();
            let cylinder = Cylinder {
                diameter: size.major,
                center: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                length: 10.0,
                internal: false,
            };
            let (vertices, _, _) = groove(&cylinder, size, 0.0).unwrap();
            let radial = (vertices[1][0] - vertices[0][0]).abs();
            let axial = (vertices[1][1] - vertices[0][1]).abs();
            assert!((axial / radial - 1.0 / 3f64.sqrt()).abs() < 1e-12, "{name}");
        }
        for (name, internal) in [("G1/4", false), ("G1/4", true), ("Rp1/4", true)] {
            let size = parse_size(name).unwrap();
            let cylinder = Cylinder {
                diameter: if internal {
                    size.tap_drill()
                } else {
                    size.major
                },
                center: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                length: 10.0,
                internal,
            };
            let thread: Thread = serde_json::from_value(serde_json::json!({
                "target": 1, "face": "f1:side", "size": name, "form": "modeled"
            }))
            .unwrap();
            let error = resolve(&thread, &cylinder).unwrap_err();
            assert!(
                error.contains("55 度") && error.contains("属性のみ"),
                "{error}"
            );
            let error = groove(&cylinder, size, 0.0).unwrap_err().to_string();
            assert!(error.contains("55 度"), "{error}");
            let hole: crate::Hole = serde_json::from_value(serde_json::json!({
                "target": 1, "sketch": 2, "tap": "tapped", "size": name, "form": "modeled"
            }))
            .unwrap();
            let error = hole.thread().unwrap_err().to_string();
            assert!(error.contains("55 度"), "{error}");
            let cosmetic = Thread {
                form: Form::Cosmetic,
                ..thread
            };
            assert_eq!(resolve(&cosmetic, &cylinder).unwrap().0, size);
        }
    }

    #[test]
    fn expanded_thread_tables_use_basic_dimensions_and_separate_tap_drills() {
        for size in sizes() {
            assert_eq!(parse_size(&size.name()), Some(size));
            assert!(
                size.tap_drill() > 0.0 && size.tap_drill() < size.major,
                "{}",
                size.name()
            );
            if size.family == Family::Unified {
                let minor = size.major - 1.08253175 * size.pitch;
                assert!(size.tap_drill() > minor, "{}", size.name());
            }
        }
        for (nominal, minor) in [("G1/8", 8.566), ("G1/4", 11.445), ("G1 1/4", 38.952)] {
            let size = parse_size(nominal).unwrap();
            assert!((size.major - 1.280654 * size.pitch - minor).abs() < 0.002);
        }
        let inch = parse_size("1/4-20 UNC").unwrap();
        assert_eq!(inch.family, Family::Unified);
        assert!((inch.major - 0.25 * 25.4).abs() < 1e-12);
        assert!((inch.tap_drill() - 0.201 * 25.4).abs() < 1e-12);
        assert_eq!(parse_size("G1/4").unwrap().family, Family::Pipe);
        assert_eq!(parse_size("M6").unwrap().family, Family::Metric);
    }

    #[test]
    fn expanded_thread_unknown_names_point_to_sizes_in_the_same_family() {
        let m = unknown_size("#10-24 UNF");
        assert!(m.contains("#10-24 UNC") && m.contains("#10-32 UNF"), "{m}");
        let m = unknown_size("1/3-20 UNC");
        assert!(m.contains("5/16-18 UNC") && m.contains("3/8-16 UNC"), "{m}");
        let m = unknown_size("G1/3");
        assert!(m.contains("G1/4") && m.contains("G3/8"), "{m}");
        let m = unknown_size("Rp1/3");
        assert!(m.contains("Rp1/4") && m.contains("Rp3/8"), "{m}");
    }

    #[test]
    fn expanded_thread_choices_and_saved_metric_data_keep_their_contract() {
        let field = crate::hole_fields()
            .into_iter()
            .find(|f| f.key == "size")
            .unwrap();
        let Some(kmb_core::Suggest::Values { values }) = field.suggest else {
            panic!()
        };
        assert!(values.iter().any(|v| v.value == crate::DEFAULT_SIZE));
        for name in [
            "M14",
            "M16",
            "M20",
            "M24",
            "M30",
            "1/4-20 UNC",
            "#10-32 UNF",
            "G1/4",
            "Rp1/4",
        ] {
            assert!(values.iter().any(|v| v.value == name), "{name}");
        }
        let old = serde_json::json!({"target":1,"face":"f1:side","size":"M6x1"});
        let thread: Thread = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(thread).unwrap(), old);
    }

    #[test]
    fn expanded_thread_rp_is_only_an_internal_parallel_thread() {
        let cylinder = Cylinder {
            diameter: 13.157,
            center: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            length: 10.0,
            internal: false,
        };
        let thread = Thread {
            target: FeatureId(1),
            face: "f1:side".into(),
            size: "Rp1/4".into(),
            length: None,
            hand: Hand::Right,
            form: Form::Cosmetic,
            clearance: None,
            end: End::RunOut,
            flip: false,
        };
        assert!(
            resolve(&thread, &cylinder)
                .unwrap_err()
                .contains("穴の円筒")
        );
        assert!(
            resolve(
                &thread,
                &Cylinder {
                    internal: true,
                    ..cylinder
                }
            )
            .is_ok()
        );
        assert!(
            resolve(
                &Thread {
                    size: "G1/4".into(),
                    ..thread
                },
                &cylinder
            )
            .is_ok()
        );
        assert!(unknown_size("MNaN").contains("M6x0.75"));
    }

    #[test]
    fn legacy_thread_without_a_size_keeps_its_metric_default() {
        let mut actual = Vec::new();
        for (diameter, internal) in [(7.9, false), (21.0, true), (17.5, true)] {
            let cylinder = Cylinder {
                diameter,
                center: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                length: 10.0,
                internal,
            };
            let old: Thread =
                serde_json::from_value(serde_json::json!({"target":1,"face":"f1:side"})).unwrap();
            actual.push(resolve(&old, &cylinder).unwrap().0.name());
        }
        assert_eq!(actual, ["M8x1.25", "M20x2.5", "M18x2.5"]);
    }

    #[test]
    fn legacy_thread_tap_drill_fits_the_internal_minor_diameter_limit() {
        // ASME B1.1 の内ねじ 2B の谷の径の上限(mm)。下穴をこの径より大きくしない。
        let limits = [
            ("#4", [2.3851, 2.4587]),
            ("#5", [2.6975, 2.7407]),
            ("#6", [2.8956, 3.0226]),
            ("#8", [3.5306, 3.6068]),
            ("#10", [3.9370, 4.1656]),
            ("#12", [4.5974, 4.7244]),
            ("1/4", [5.2578, 5.5880]),
            ("5/16", [6.7310, 7.0358]),
            ("3/8", [8.1534, 8.6360]),
            ("7/16", [9.5504, 10.0330]),
            ("1/2", [11.0236, 11.6078]),
            ("9/16", [12.4460, 13.0810]),
            ("5/8", [13.8684, 14.6812]),
            ("3/4", [16.8402, 17.6784]),
            ("7/8", [19.7612, 20.6502]),
            ("1", [22.6060, 23.5712]),
            ("1-1/8", [25.3492, 26.7462]),
            ("1-1/4", [28.5242, 29.9212]),
            ("1-3/8", [31.1150, 33.0962]),
            ("1-1/2", [34.2900, 36.2712]),
        ];
        let mut outside = Vec::new();
        for (nominal, maximum) in limits {
            let row = UNIFIED.iter().find(|r| r.nominal == nominal).unwrap();
            for (i, max) in maximum.into_iter().enumerate() {
                let name = format!(
                    "{nominal}-{} {}",
                    row.tpi[i],
                    if i == 0 { "UNC" } else { "UNF" }
                );
                let size = parse_size(&name).unwrap();
                if size.tap_drill() > max {
                    outside.push((name, size.tap_drill(), max));
                }
            }
        }
        assert!(outside.is_empty(), "{outside:?}");
    }

    #[test]
    fn expanded_thread_new_creation_uses_the_table_but_saved_omissions_do_not() {
        let mut reg = Registry::new();
        crate::register(&mut reg);
        let desc = reg.descriptor(crate::HOLE).unwrap();
        assert_eq!(desc.template.as_ref().unwrap()["standard_recesses"], true);
        assert!(crate::Hole::new(FeatureId(1), FeatureId(2)).standard_recesses);
        for name in ["M14", "M16", "M20", "M24", "M30"] {
            let old = serde_json::json!({"target":1,"sketch":2,"kind":"counterbore","tap":"tapped","size":name,"depth":"40 mm"});
            assert_eq!(desc.upgraded(&old), old);
            let hole: crate::Hole = serde_json::from_value(old.clone()).unwrap();
            assert!(!hole.standard_recesses);
            assert!(hole.thread().unwrap().unwrap().1.is_none());
            assert_eq!(serde_json::to_value(&hole).unwrap(), old);
            let mut current = old;
            desc.fill_create_defaults(&mut current);
            let hole: crate::Hole = serde_json::from_value(current).unwrap();
            assert!(hole.standard_recesses);
            assert_eq!(hole.thread().unwrap().unwrap().1.unwrap().name, name);
        }
        let mut old: crate::Hole = serde_json::from_value(serde_json::json!({"target":1,"sketch":2,"kind":"counterbore","tap":"tapped","size":"M16"})).unwrap();
        old.size = Some("M24".into());
        assert_eq!(old.thread().unwrap().unwrap().0.tap_drill(), 21.0);
        assert!(old.thread().unwrap().unwrap().1.is_none());
        assert!(old.counterbore_diameter.is_none() && old.counterbore_depth.is_none());
    }

    #[test]
    fn names_parse_with_or_without_the_pitch() {
        let m6 = parse_size("M6").unwrap();
        assert_eq!((m6.major, m6.pitch, m6.coarse), (6.0, 1.0, true));
        let fine = parse_size(" m6 × 0.75 ").unwrap();
        assert_eq!((fine.pitch, fine.coarse), (0.75, false));
        assert_eq!(fine.name(), "M6x0.75");
        assert_eq!(parse_size("M8x1").unwrap().label(), "M8×1");
        assert!(parse_size("M7").is_none(), "表にない径");
        assert!(parse_size("M6x2").is_none(), "表にないピッチ");
        assert!(parse_size("6").is_none());
    }

    #[test]
    fn an_unknown_size_names_the_nearest_sizes_and_a_fine_pitch() {
        // 確かめること: 表に無い呼びに、近い呼びと細目の書き方の例を示す。
        let m = unknown_size("M28");
        assert!(m.contains("M27(並目 3・細目 2) と M30"), "{m}");
        assert!(m.contains("M27x2"), "細目の例: {m}");
        // 径は表にあってピッチだけ違う時は、その径のピッチを並べる
        let m = unknown_size("M6x0.8");
        assert!(m.contains("M6 のピッチは 1(並目)・0.75(細目)"), "{m}");
        // 読めない書き方は書き方の例
        assert!(
            unknown_size("6mm").contains("M6"),
            "{}",
            unknown_size("6mm")
        );
    }

    #[test]
    fn the_nearest_size_is_by_the_major_diameter() {
        // ボスの径 5.9 → M6×1(並目が先)
        let s = suggest(5.9);
        assert_eq!(s[0].name(), "M6x1");
        assert_eq!(s[1].name(), "M6x0.75");
        // 6 mm の穴も M6(穴は呼び径の概形で作る)。5 mm なら M5
        assert_eq!(suggest(6.0)[0].name(), "M6x1");
        assert_eq!(suggest(5.0)[0].name(), "M5x0.8");
        assert_eq!(suggest(8.0)[0].name(), "M8x1.25");
    }

    #[test]
    fn an_omitted_thread_size_prefers_metric_for_rounded_diameters() {
        let names: Vec<String> = [9.7, 7.9]
            .into_iter()
            .map(|diameter| {
                automatic_size(&Cylinder {
                    diameter,
                    center: [0.0; 3],
                    axis: [0.0, 0.0, 1.0],
                    length: 10.0,
                    internal: false,
                })
                .name()
            })
            .collect();
        assert_eq!(names, ["M10x1.5", "M8x1.25"]);
    }

    #[test]
    fn an_omitted_thread_size_accepts_other_families_only_at_matching_diameters() {
        for (name, metric) in [
            ("G1/8", "M10x1.5"),
            ("5/16-18 UNC", "M8x1.25"),
            ("1/4-20 UNC", "M6x1"),
        ] {
            let major = parse_size(name).unwrap().major;
            for (delta, expected) in [(0.0, name), (0.0005, name), (0.002, metric)] {
                let c = Cylinder {
                    diameter: major + delta,
                    center: [0.0; 3],
                    axis: [0.0, 0.0, 1.0],
                    length: 10.0,
                    internal: false,
                };
                assert_eq!(automatic_size(&c).name(), expected, "{name}, {delta}");
            }
        }
        let c = Cylinder {
            diameter: 5.0,
            center: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            length: 10.0,
            internal: true,
        };
        assert_eq!(automatic_size(&c).name(), "M6x1");
        let unf = parse_size("5/16-24 UNF").unwrap();
        let tapped = Cylinder {
            diameter: unf.tap_drill(),
            ..c
        };
        assert_eq!(automatic_size(&tapped).name(), unf.name());
        let old = Thread {
            target: FeatureId(1),
            face: "f1:side".into(),
            size: String::new(),
            length: None,
            hand: Hand::Right,
            form: Form::Cosmetic,
            clearance: None,
            end: End::RunOut,
            flip: false,
        };
        let c = Cylinder {
            diameter: 9.728,
            internal: false,
            ..c
        };
        assert_eq!(resolve(&old, &c).unwrap().0.name(), "M10x1.5");
        assert_eq!(automatic_size(&c).name(), "G1/8");
    }

    #[test]
    fn hole_thread_choices_follow_metric_diameter_then_family_order() {
        let field = crate::hole_fields()
            .into_iter()
            .find(|f| f.key == "size")
            .unwrap();
        let Some(kmb_core::Suggest::Values { values }) = field.suggest else {
            panic!("呼びの候補")
        };
        let metric: Vec<&str> = crate::THREADS.iter().map(|t| t.name).collect();
        assert_eq!(
            values[..metric.len()]
                .iter()
                .map(|v| v.value.as_str())
                .collect::<Vec<_>>(),
            metric
        );
        let families: Vec<Family> = values[metric.len()..]
            .iter()
            .map(|v| parse_size(&v.value).unwrap().family)
            .collect();
        let pipe = families.iter().position(|f| *f == Family::Pipe).unwrap();
        assert!(families[..pipe].iter().all(|f| *f == Family::Unified));
        assert!(families[pipe..].iter().all(|f| *f == Family::Pipe));
        assert_eq!(crate::DEFAULT_SIZE, "M3");
        assert_eq!(crate::Hole::new(FeatureId(1), FeatureId(2)).size, None);
    }

    #[test]
    fn a_tapped_hole_suggests_its_size_and_the_tap_drill() {
        // JC のネジ穴の径(表の下穴)は、その呼びを薦める(M6 の 5 mm は M5 でなく M6)
        let hole = |d: f64| Cylinder {
            diameter: d,
            center: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            length: 10.0,
            internal: true,
        };
        for t in crate::THREADS {
            let s = suggest_for(&hole(t.tap_drill))[0];
            assert_eq!((s.major, s.coarse), (t.major, true), "{}", t.name);
            assert_eq!(s.tap_drill(), t.tap_drill, "{}", t.name);
        }
        // 概形の穴(呼び径で開けた穴)は前と同じく呼び径で
        assert_eq!(suggest_for(&hole(6.0))[0].name(), "M6x1");
        // おねじは呼び径だけで比べる
        let boss = Cylinder {
            internal: false,
            ..hole(5.0)
        };
        assert_eq!(suggest_for(&boss)[0].name(), "M5x0.8");
        // 合わない時は下穴の径を添える
        let t = Thread {
            target: FeatureId(1),
            face: "f1:side".into(),
            size: "M6".into(),
            length: None,
            hand: Hand::Right,
            form: Form::Cosmetic,
            clearance: None,
            end: End::RunOut,
            flip: false,
        };
        let (_, w) = resolve(&t, &hole(5.0)).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let (_, w) = resolve(&t, &hole(4.2)).unwrap();
        assert!(w[0].contains("M6×1 なら下穴は 5 mm"), "{w:?}");
        assert!(w[0].contains("M5×0.8"), "{w:?}");
    }

    #[test]
    fn a_far_size_gives_a_warning_with_the_nearest() {
        let c = Cylinder {
            diameter: 5.2,
            center: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            length: 10.0,
            internal: false,
        };
        let t = Thread {
            target: FeatureId(1),
            face: "f1:side".into(),
            size: "M6".into(),
            length: None,
            hand: Hand::Right,
            form: Form::Cosmetic,
            clearance: None,
            end: End::RunOut,
            flip: false,
        };
        let (s, w) = resolve(&t, &c).unwrap();
        assert_eq!(s.name(), "M6x1");
        assert!(w[0].contains("M5×0.8"), "{w:?}");
        let near = Thread {
            size: String::new(),
            ..t
        };
        let (s, w) = resolve(&near, &c).unwrap();
        assert_eq!(s.name(), "M5x0.8");
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn cosmetic_thread_and_hole_defaults_preserve_their_saved_bytes() {
        for bytes in [
            r#"{"target":1,"face":"f1:side"}"#,
            r#"{"target":1,"face":"f1:side","size":"M8x1.25","length":"10 mm","hand":"left"}"#,
        ] {
            let thread: Thread = serde_json::from_str(bytes).unwrap();
            assert_eq!(thread.form, Form::Cosmetic);
            assert_eq!(serde_json::to_string(&thread).unwrap(), bytes);
        }
        let bytes = r#"{"target":1,"sketch":2,"tap":"tapped","size":"M6"}"#;
        let hole: crate::Hole = serde_json::from_str(bytes).unwrap();
        assert_eq!(hole.form, Form::Cosmetic);
        assert_eq!(serde_json::to_string(&hole).unwrap(), bytes);
    }

    #[test]
    fn thread_grooves_reject_missing_crests_and_accept_print_clearance() {
        let c = Cylinder {
            diameter: 7.8,
            center: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            length: 20.0,
            internal: false,
        };
        let size = parse_size("M8").unwrap();
        let (vertices, half, _) = groove(&c, size, 0.2).unwrap();
        assert!(half * 2.0 < 0.98 * size.pitch);
        assert!(vertices[0][0] < 3.9);
        for (diameter, internal, message) in [
            (10.0, false, "太すぎ"),
            (6.0, false, "細すぎ"),
            (5.0, true, "小さすぎ"),
            (8.0, true, "大きすぎ"),
        ] {
            let error = groove(
                &Cylinder {
                    diameter,
                    internal,
                    ..c
                },
                size,
                0.0,
            )
            .unwrap_err()
            .to_string();
            assert!(error.contains(message), "{error}");
        }
        assert!(
            groove(&c, size, -0.1)
                .unwrap_err()
                .to_string()
                .contains("すき間")
        );
        assert!(groove(&c, size, f64::NAN).is_err());
    }
}
