//! サイクロイドの歯形(外歯)。歯末はピッチ円の外を転がる円のエピサイクロイド、歯元はピッチ円の内を
//! 転がる円のハイポサイクロイド。転がる円の半径は、歯末が相手のピッチ円の半径の半分、歯元が自分の
//! ピッチ円の半径の半分(ハイポサイクロイドは中心を通るまっすぐな半径の線になる。相手の歯末は同じ円で
//! 作るので、2 つの歯形がかみ合う)。歯末のたけは m、歯元のたけは 1.25m。
//!
//! 相手がピン車の時は、ピンの中心がこの歯車に対して描く線(ピン車のピッチ円が転がるエピサイクロイド)を
//! ピンの半径だけ歯の側へずらした線を歯面にし、歯溝の底をピンの半径の半円にする(ピンの中心は
//! ピッチ円より内へ入らない)。曲線はどれも土台の二円弧の近似([`super::fit_biarcs`])で区間にする。

use super::{HalfTooth, P2, arc, edge, fit_biarcs, polar, round_between, tolerance};
use kmb_core::{ProfileEdge, Segment};
use std::f64::consts::PI;

/// 半径 `r` の円の外を半径 `rho` の円が転がるエピサイクロイドの、転がった角 `t`(円の中心から見た角)
/// での点と進む向き(単位ベクトル)。t = 0 で (r, 0) から半径の向きに出て、反時計回りに進む。
pub fn epicycloid(r: f64, rho: f64, t: f64) -> (P2, P2) {
    let k = (r + rho) / rho;
    let p = [
        (r + rho) * t.cos() - rho * (k * t).cos(),
        (r + rho) * t.sin() - rho * (k * t).sin(),
    ];
    // dP/dt = 2(r+ρ) sin((k−1)t/2) (cos((k+1)t/2), sin((k+1)t/2))。t = 0 でも向きは半径の向き
    let a = (k + 1.0) * t / 2.0;
    (p, [a.cos(), a.sin()])
}

/// エピサイクロイドが中心から `radius` の所に来る転がった角(届かなければ `None`)。
pub fn epicycloid_roll_at(r: f64, rho: f64, radius: f64) -> Option<f64> {
    // |P|² = (r+ρ)² + ρ² − 2ρ(r+ρ) cos(r t / ρ)
    let c = ((r + rho).powi(2) + rho * rho - radius * radius) / (2.0 * rho * (r + rho));
    (-1.0..=1.0)
        .contains(&c)
        .then(|| c.clamp(-1.0, 1.0).acos() * rho / r)
}

/// 歯形の欄で決める相手: 相手の歯数(ピン車ならピンの数)と、相手がピン車ならそのピンの径。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mate {
    pub mate_teeth: u32,
    pub pin_diameter: Option<f64>,
}

/// サイクロイドの歯の値(長さは mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cycloid {
    pub module: f64,
    pub teeth: u32,
    /// 相手の歯数(相手がピン車ならピンの数)
    pub mate_teeth: u32,
    /// 相手がピン車なら、そのピンの径
    pub pin_diameter: Option<f64>,
    /// 歯底の丸みの半径の係数(相手がピン車の時は使わない)
    pub root_round: f64,
}

/// 歯の右半分(X 軸の向きに立てた歯の、角の負の側の歯面を歯底から歯先へ)と、ピッチ円の半径、注意。
pub fn half(c: &Cycloid) -> Result<(HalfTooth, f64, Vec<String>), String> {
    let m = c.module;
    if m.is_nan() || m <= 0.0 {
        return Err("モジュールは 0 より大きくしてください".into());
    }
    if c.teeth < 3 {
        return Err("歯数は 3 以上にしてください".into());
    }
    if c.mate_teeth < 3 {
        return Err("相手の歯数は 3 以上にしてください".into());
    }
    let z = c.teeth as f64;
    let r = m * z / 2.0;
    let ra = r + m;
    match c.pin_diameter {
        Some(d) => pin_half(c, r, ra, d),
        None => plain_half(c, r, ra),
    }
}

fn plain_half(c: &Cycloid, r: f64, ra: f64) -> Result<(HalfTooth, f64, Vec<String>), String> {
    let m = c.module;
    let z = c.teeth as f64;
    let rf = r - 1.25 * m;
    if rf <= 0.0 {
        return Err(format!(
            "歯底円の半径が 0 以下になります(歯底円の径 {:.3} mm)。歯数を増やしてください",
            2.0 * rf
        ));
    }
    // ピッチ円の上の歯の厚さは円ピッチの半分
    let psi = PI / (2.0 * z);
    let rho = m * c.mate_teeth as f64 / 4.0;
    let (s, co) = (-psi).sin_cos();
    let turn = move |q: P2| [co * q[0] - s * q[1], s * q[0] + co * q[1]];
    let t_tip = epicycloid_roll_at(r, rho, ra)
        .ok_or_else(|| "相手の歯数が少なすぎて歯末を作れません".to_string())?;
    let tip = turn(epicycloid(r, rho, t_tip).0);
    if tip[1] >= -1e-9 {
        return Err(format!(
            "歯先がとがります(相手の歯数 {} では、この歯数の歯末が歯先円まで届く前に左右の歯面が交わります)。相手の歯数を変えてください",
            c.mate_teeth
        ));
    }
    let mut warnings = Vec::new();
    // 歯元: 半径の向きの線(ハイポサイクロイド)と歯底の丸み
    let flank = move |rr: f64| -> (P2, P2) { (polar(rr, -psi), polar(1.0, -psi)) };
    let gap_mid = -PI / z;
    let mut root = None;
    let mut rho_f = c.root_round * m;
    let wanted = rho_f;
    while rho_f > 1e-6 {
        if let Some((rs, cc)) = round_between(&flank, rf, r, rf, rho_f, -1.0, true)
            && cc[1].atan2(cc[0]) > gap_mid
        {
            root = Some((rs, cc, rho_f));
            break;
        }
        rho_f *= 0.8;
    }
    if wanted > 1e-6 && root.is_none_or(|(_, _, got)| got < wanted - 1e-9) {
        warnings.push(format!(
            "歯底の丸みは歯溝に入らないので、半径 {:.3} mm にしました",
            root.map_or(0.0, |(_, _, got)| got)
        ));
    }
    let start = root.map_or(rf, |(rs, _, _)| rs);
    let mut out: Vec<(String, ProfileEdge)> = Vec::new();
    if let Some((rs, cc, rho_f)) = root {
        let a = cc[1].atan2(cc[0]);
        out.push((
            "fillet".into(),
            arc("", cc, rho_f, polar(rf, a), flank(rs).0, false),
        ));
    }
    let (a, b) = (flank(start).0, flank(r).0);
    out.push(("neck".into(), edge("", Segment::Line { a, b }, a)));
    let along = move |t: f64| {
        let (q, d) = epicycloid(r, rho, t);
        (turn(q), turn(d))
    };
    push_fit(&mut out, &along, 0.0, t_tip, tolerance(m), b);
    Ok((
        HalfTooth {
            flank: out,
            tip_radius: ra,
            root_radius: rf,
        },
        r,
        warnings,
    ))
}

fn pin_half(c: &Cycloid, r: f64, ra: f64, d: f64) -> Result<(HalfTooth, f64, Vec<String>), String> {
    let m = c.module;
    let z = c.teeth as f64;
    let rp = d / 2.0;
    let gap = PI / z;
    if rp.is_nan() || rp <= 0.0 || rp >= r * gap.sin() {
        return Err(format!(
            "ピンの径 {d:.3} mm が歯溝に入りません(円ピッチ {:.3} mm より小さくしてください)",
            PI * m
        ));
    }
    let big = m * c.mate_teeth as f64 / 2.0;
    let (s, co) = (-gap).sin_cos();
    let turn = move |q: P2| [co * q[0] - s * q[1], s * q[0] + co * q[1]];
    // ピンの中心の線を、ピンの半径だけ歯の側(進む向きの左)へずらした線
    let offset = move |t: f64| -> (P2, P2) {
        let (q, dir) = epicycloid(r, big, t);
        let (q, dir) = (turn(q), turn(dir));
        ([q[0] - rp * dir[1], q[1] + rp * dir[0]], dir)
    };
    let center = polar(r, -gap);
    let off = |t: f64| {
        let p = offset(t).0;
        (p[0] - center[0]).hypot(p[1] - center[1]) - rp
    };
    // 歯先: ずらした線が歯先円に届く所(届かなければ誤り)
    let t_max = PI * big / r;
    let reach = |t: f64| {
        let p = offset(t).0;
        p[0].hypot(p[1]) - ra
    };
    let n = 2000;
    let t_tip = (1..=n)
        .map(|i| t_max * i as f64 / n as f64)
        .find(|&t| reach(t) >= 0.0)
        .ok_or_else(|| "ピンの径が大きすぎて歯末を作れません".to_string())?;
    let t_tip = bisect(&reach, t_tip - t_max / n as f64, t_tip);
    // 歯溝の底の半円とずらした線の交わる所(ずらした線は曲がりの強いピッチ円のそばで半円の内へ戻る)
    let samples: Vec<f64> = (0..=n).map(|i| t_tip * i as f64 / n as f64).collect();
    let last_inside = samples.iter().rposition(|&t| t > 0.0 && off(t) < -1e-12);
    let t_from = match last_inside {
        Some(i) if i + 1 < samples.len() => bisect(&off, samples[i], samples[i + 1]),
        Some(_) => return Err("ピンの径が大きすぎて歯面を作れません".into()),
        None => 0.0,
    };
    let tip = offset(t_tip).0;
    if tip[1] >= -1e-9 {
        return Err("歯先がとがります。ピンの径を小さくするか、相手の歯数を変えてください".into());
    }
    let rf = r - rp;
    let from = offset(t_from).0;
    let mut out: Vec<(String, ProfileEdge)> = vec![(
        "fillet".into(),
        arc("", center, rp, polar(rf, -gap), from, false),
    )];
    push_fit(&mut out, &offset, t_from, t_tip, tolerance(m), from);
    Ok((
        HalfTooth {
            flank: out,
            tip_radius: ra,
            root_radius: rf,
        },
        r,
        Vec::new(),
    ))
}

/// 曲線 `f` の `t0`〜`t1` を二円弧で近似して、`from` から続く区間として足す。
fn push_fit(
    out: &mut Vec<(String, ProfileEdge)>,
    f: &dyn Fn(f64) -> (P2, P2),
    t0: f64,
    t1: f64,
    tol: f64,
    from: P2,
) {
    for (k, seg) in fit_biarcs(f, t0, t1, tol).into_iter().enumerate() {
        let at = if k == 0 {
            from
        } else {
            out.last().map(|(_, e)| e.to_point()).unwrap_or(from)
        };
        out.push((k.to_string(), edge("", seg, at)));
    }
}

/// `g(lo)` と `g(hi)` の符号が違う所の根。
fn bisect(g: &dyn Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let s = g(lo).signum();
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if g(mid).signum() == s {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

#[cfg(test)]
#[path = "cycloid_tests.rs"]
mod tests;
