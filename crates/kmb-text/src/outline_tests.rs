//! 輪郭のフォントの文字(K31)の試験。フォントは tests/fonts の小さな物(OFL のフォントから数字ほどの
//! 字だけを抜いた。tests/fonts/README.md)。

use super::*;
use crate::fonts::FontIndex;
use kmb_sketch::Sketch;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
}

fn jp() -> Vec<u8> {
    std::fs::read(dir().join("kmb-test-jp.ttf")).unwrap()
}

fn cff() -> Vec<u8> {
    std::fs::read(dir().join("kmb-test-cff.otf")).unwrap()
}

/// フォント `bytes` で `text` の字を入れた物。
fn font(bytes: &[u8], text: &str) -> OutlineFont {
    let mut f = OutlineFont::open(bytes, 0).unwrap();
    let absent = f.add_glyphs(bytes, 0, text).unwrap();
    assert!(absent.is_empty(), "フォントに無い字: {absent:?}");
    f
}

fn regions_of(text: &str, f: &OutlineFont, style: &Style) -> Vec<kmb_core::Region> {
    glyph::regions(lay_out_with(text, style, Some(f), [0.0, 0.0]).rings, None)
}

fn area(r: &kmb_core::Region) -> f64 {
    r.outer.signed_area() + r.holes.iter().map(|h| h.signed_area()).sum::<f64>()
}

fn bounds(segs: &[Segment]) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for s in segs {
        let mut pts = s.polyline(256);
        pts.push(s.end_point());
        for p in pts {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    (lo, hi)
}

#[test]
fn the_index_finds_the_test_fonts_by_name() {
    let mut idx = FontIndex::default();
    idx.add_dir(&dir());
    let jp = idx.find("JC Test JP", "").expect("試験のフォント");
    assert_eq!(jp.style, "Regular");
    assert!(jp.embeddable);
    assert!(idx.find("JC Test CFF", "Regular").is_some());
    assert!(idx.find("JC Test CFF", "Bold").is_none());
    assert!(idx.find("無いフォント", "").is_none());
}

#[test]
fn kanji_with_nested_rings_become_islands_and_holes() {
    let f = font(&jp(), "回口の");
    let style = Style::new(Font::Sans, 10.0);
    // 「回」は外・穴・中の島・中の穴の 4 重 → 穴の 1 つある領域が 2 つ
    let r = regions_of("回", &f, &style);
    assert_eq!(r.len(), 2, "{r:?}");
    assert!(r.iter().all(|x| x.holes.len() == 1));
    for x in &r {
        assert!(x.outer.signed_area() > 0.0, "外は反時計回り");
        assert!(x.holes[0].signed_area() < 0.0, "穴は時計回り");
        assert!(area(x) > 0.0);
    }
    // 「口」は穴が 1 つ
    let r = regions_of("口", &f, &style);
    assert_eq!((r.len(), r[0].holes.len()), (1, 1));
    // 「の」は 1 本の輪が自分と交わる(払いが輪の中を通る)。塗りでまとめ、内の空きが穴になる
    let r = regions_of("の", &f, &style);
    assert_eq!((r.len(), r[0].holes.len()), (1, 1));
    assert!(area(&r[0]) > 0.0);
}

#[test]
fn the_height_follows_the_capital_or_the_em_box() {
    let f = font(&cff(), "AO");
    let mut style = Style::new(Font::Sans, 10.0);
    let laid = lay_out_with("A", &style, Some(&f), [0.0, 0.0]);
    let (lo, hi) = bounds(&laid.segments);
    assert!(
        (lo[1]).abs() < 0.05 && (hi[1] - 10.0).abs() < 0.05,
        "A は基準線から大文字の高さまで: {lo:?} {hi:?}"
    );
    // 字の枠: 1 em を 10 mm にすると、大文字はそれより低い
    style.basis = HeightBasis::Em;
    let laid = lay_out_with("A", &style, Some(&f), [0.0, 0.0]);
    let (_, hi) = bounds(&laid.segments);
    let cap = f.cap_height / f.units_per_em * 10.0;
    assert!((hi[1] - cap).abs() < 0.05, "{hi:?} {cap}");
    // CFF の字は 3 次のベジエのまま入る
    assert!(f.glyph('O').unwrap().path.contains('C'));
    let r = regions_of("O", &f, &Style::new(Font::Sans, 10.0));
    assert_eq!((r.len(), r[0].holes.len()), (1, 1));
}

#[test]
fn the_glyphs_go_into_the_document_and_come_back_the_same() {
    let f = font(&jp(), "自作");
    let t = Text {
        text: "自作".into(),
        outline: Some(f),
        basis: HeightBasis::Em,
        ..Default::default()
    };
    let v = serde_json::to_value(&t).unwrap();
    let back: Text = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back, t);
    assert_eq!(v["basis"], "em");
    // 1 本線の文字は前と同じ形のまま(欄を足さない)
    let old = serde_json::to_value(Text::default()).unwrap();
    assert!(old.get("outline").is_none() && old.get("basis").is_none());
}

#[test]
fn characters_not_in_the_document_or_the_font_are_told() {
    let mut f = OutlineFont::open(&jp(), 0).unwrap();
    let absent = f.add_glyphs(&jp(), 0, "自作X").unwrap();
    assert_eq!(absent, vec!['X'], "試験のフォントに X は無い");
    assert_eq!(f.missing("自作名X"), vec!['X', '名']);
    let laid = lay_out_with("自X作", &Style::new(Font::Sans, 5.0), Some(&f), [0.0, 0.0]);
    assert_eq!(laid.missing, 1);
}

#[test]
fn a_font_that_forbids_embedding_is_refused() {
    let mut b = jp();
    // OS/2 の fsType(表の頭から 8 バイト目)を「制限つき」にする
    let n = u16::from_be_bytes([b[4], b[5]]) as usize;
    let rec = (0..n)
        .map(|i| 12 + 16 * i)
        .find(|&r| &b[r..r + 4] == b"OS/2")
        .unwrap();
    let at = u32::from_be_bytes(b[rec + 8..rec + 12].try_into().unwrap()) as usize;
    b[at + 8..at + 10].copy_from_slice(&0x0002u16.to_be_bytes());
    let e = OutlineFont::open(&b, 0).unwrap_err();
    assert!(e.contains("許していません"), "{e}");
}

#[test]
fn overlapping_rings_are_filled_into_one_region() {
    // 重なる 2 つの四角(可変フォントの字のよう): 1 つの領域になり、面積は和
    let mut f = OutlineFont::open(&jp(), 0).unwrap();
    f.glyphs.insert(
        "□".into(),
        OutlineGlyph {
            advance: 200.0,
            path: "M 0 0 L 100 0 L 100 100 L 0 100 Z M 50 50 L 150 50 L 150 150 L 50 150 Z".into(),
        },
    );
    let mut style = Style::new(Font::Sans, 1.0);
    style.basis = HeightBasis::Em;
    let r = regions_of("□", &f, &style);
    assert_eq!(r.len(), 1, "{r:?}");
    let k = 1.0 / f.units_per_em;
    let want = (2.0 * 100.0 * 100.0 - 50.0 * 50.0) * k * k;
    assert!(
        (area(&r[0]) - want).abs() < want * 1e-6,
        "{} {want}",
        area(&r[0])
    );
}

#[test]
fn outline_letters_follow_a_circle() {
    let f = font(&jp(), "回");
    let path = Path::new(
        Segment::Circle {
            center: [0.0, 0.0],
            radius: 20.0,
        },
        true,
    );
    let laid = lay_along_with(
        "回回",
        &Style::new(Font::Sans, 4.0),
        Some(&f),
        &path,
        [0.0, 0.0],
    )
    .unwrap();
    let r = glyph::regions(laid.rings, None);
    assert_eq!(r.len(), 4, "字ごとに 2 つ");
    // どの点も円のまわり(半径 20 mm から字の高さほど)
    let (lo, hi) = bounds(&laid.segments);
    assert!(hi[1] > 18.0 && lo[1] > 10.0, "{lo:?} {hi:?}");
}

#[test]
fn the_width_can_be_fitted_with_an_outline_font() {
    let f = font(&cff(), "AO");
    let style = Style::new(Font::Sans, 10.0);
    let fitted = style.fit_width_with("AO", 30.0, false, Some(&f)).unwrap();
    let laid = lay_out_with("AO", &fitted, Some(&f), [0.0, 0.0]);
    let w: f64 = "AO"
        .chars()
        .map(|c| f.glyph(c).unwrap().advance)
        .sum::<f64>()
        * fitted.width
        * fitted.height
        / f.cap_height;
    assert!((w - 30.0).abs() < 1e-9, "{w}");
    assert!(!laid.segments.is_empty());
}

/// 1 em = 1000 の書体の字 `path` の領域(1 em = 1 mm)。
fn drawn(path: &str) -> Vec<kmb_core::Region> {
    let mut f = OutlineFont::open(&jp(), 0).unwrap();
    f.units_per_em = 1000.0;
    let glyph = OutlineGlyph {
        advance: 700.0,
        path: path.into(),
    };
    f.glyphs.insert("□".into(), glyph);
    let mut style = Style::new(Font::Sans, 1.0);
    style.basis = HeightBasis::Em;
    regions_of("□", &f, &style)
}

#[test]
fn a_line_running_a_little_too_far_leaves_no_scrap_beside_the_letter() {
    // 右回り(TrueType)と左回り(CFF)のどちらの輪でも、切れ端だけを捨てる
    for path in [
        "M 0 0 L 601 0 L 600 -1 L 600 700 L 0 700 Z",
        "M 0 0 L 0 700 L 600 700 L 600 -1 L 601 0 Z",
        "M -5 0 L 600 0 L 600 700 L 0 700 L 0 -5 Z",
        "M 0 0 L 600 0 L 600 700 L 599 702 L 602 702 L 601 700 L 0 700 Z",
    ] {
        let r = drawn(path);
        assert_eq!((r.len(), r[0].holes.len()), (1, 0), "{path}: {r:?}");
        assert!((area(&r[0]) - 0.42).abs() < 1e-5, "{path}: {}", area(&r[0]));
    }
    // 穴の輪が外の縁をわずかに越える
    let r = drawn("M 0 0 L 600 0 L 600 700 L 0 700 Z M -2 100 L -2 600 L 500 600 L 500 100 Z");
    assert_eq!(r.len(), 1, "{r:?}");
    assert!((area(&r[0]) - 0.17).abs() < 1e-5, "{}", area(&r[0]));
}

#[test]
fn small_parts_and_large_crossings_of_a_letter_are_kept() {
    // 交わる 2 本の画と、離れた小さな点
    let bars = "M 0 300 L 600 300 L 600 400 L 0 400 Z M 250 0 L 350 0 L 350 700 L 250 700 Z";
    let r = drawn(&format!("{bars} M 500 600 L 504 600 L 504 604 L 500 604 Z"));
    assert_eq!(r.len(), 2, "{r:?}");
    // 8 の字に交わる輪は、逆に回る半分も字の一部
    let r = drawn("M 0 0 L 600 700 L 0 700 L 600 0 Z");
    let all: f64 = r.iter().map(area).sum();
    assert!((all - 0.21).abs() < 1e-5, "{all}");
    // 交わる細い画の先(同じ向きに回る)も残る
    let r = drawn("M 0 0 L 600 0 L 600 5 L 0 5 Z M 598 -300 L 602 -300 L 602 300 L 598 300 Z");
    assert_eq!(r.len(), 1, "{r:?}");
}

/// 字を線に分解したスケッチ(分解の操作と同じ線)。
fn exploded(text: &str, f: &OutlineFont) -> Sketch {
    let style = Style::new(Font::Sans, 10.0);
    let laid = lay_out_with(text, &style, Some(f), [0.0, 0.0]);
    let lines = crate::commands::outline_lines(&laid.segments, &regions_of(text, f, &style));
    let mut s = Sketch::default();
    s.insert_shapes(&crate::commands::shapes_of(&lines), Default::default());
    s
}

fn sketch_regions(s: &Sketch) -> Vec<kmb_core::Region> {
    let sol = kmb_sketch::solve(s, &Default::default()).unwrap();
    kmb_sketch::profile_of(s, &sol, kmb_core::Plane::XY)
        .0
        .regions
}

/// 輪の左下と右上。
fn ring_box(r: &kmb_core::ProfileLoop) -> ([f64; 2], [f64; 2]) {
    bounds(
        &r.edges
            .iter()
            .map(|e| e.segment.clone())
            .collect::<Vec<_>>(),
    )
}

fn inside(p: [f64; 2], (lo, hi): ([f64; 2], [f64; 2])) -> bool {
    (0..2).all(|i| p[i] > lo[i] - 1e-6 && p[i] < hi[i] + 1e-6)
}

/// どこも(両端と途中の点で見る)`within` に入る線。
fn lines_within(s: &Sketch, within: impl Fn([f64; 2]) -> bool) -> Vec<EntityId> {
    let sol = kmb_sketch::solve(s, &Default::default()).unwrap();
    kmb_sketch::entity_segments(s, &sol, false)
        .into_iter()
        .filter(|(_, g)| {
            g.polyline(8)
                .into_iter()
                .chain([g.end_point()])
                .all(&within)
        })
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn removing_a_part_of_exploded_letters_keeps_the_holes_of_the_rest() {
    let f = font(&jp(), "A8回");
    let whole = exploded("A8回", &f);
    let before = sketch_regions(&whole);
    let mut holes: Vec<_> = before.iter().map(|x| x.holes.len()).collect();
    holes.sort_unstable();
    assert_eq!(holes, [1, 1, 1, 2], "A・回の外・回の中・8");
    // 1 字(回は中の四角だけも)を消すと、残った字は穴ごと元のまま
    for gone in &before {
        let gone = ring_box(&gone.outer);
        let mut s = whole.clone();
        s.remove_entities(&lines_within(&s, |p| inside(p, gone)));
        let kept: Vec<_> = before
            .iter()
            .filter(|r| {
                let (lo, hi) = ring_box(&r.outer);
                !(inside(lo, gone) && inside(hi, gone))
            })
            .collect();
        let after = sketch_regions(&s);
        assert!(!kept.is_empty());
        assert_eq!(after.len(), kept.len(), "{gone:?}");
        for b in kept {
            let same = after
                .iter()
                .any(|a| a.holes.len() == b.holes.len() && (area(a) - area(b)).abs() < 1e-9);
            assert!(same, "{gone:?} を消すと {:?} が変わる", ring_box(&b.outer));
        }
    }
}

#[test]
fn cutting_off_the_lower_half_of_an_8_keeps_the_hole_of_the_upper_half() {
    let f = font(&jp(), "8");
    let mut s = exploded("8", &f);
    let before = sketch_regions(&s);
    assert_eq!((before.len(), before[0].holes.len()), (1, 2));
    // 2 つの穴の間を通る横線を引き、外の輪の下をトリムする
    let mut inner: Vec<_> = before[0].holes.iter().map(ring_box).collect();
    inner.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    let y = (inner[0].1[1] + inner[1].0[1]) / 2.0;
    let (lo, hi) = ring_box(&before[0].outer);
    let [a, b] = [lo[0] - 1.0, hi[0] + 1.0].map(|x| s.add_point(x, y));
    let bar = s.add_line(a, b);
    let sol = kmb_sketch::solve(&s, &Default::default()).unwrap();
    let crossing: Vec<_> = kmb_sketch::entity_segments(&s, &sol, false)
        .into_iter()
        .filter(|(id, g)| {
            let (p, q) = (g.start_point(), g.end_point());
            *id != bar && (p[1] - y) * (q[1] - y) < 0.0
        })
        .map(|(id, g)| (id, [g.start_point(), g.end_point()]))
        .collect();
    assert_eq!(crossing.len(), 2, "外の輪を左右で切る");
    for (id, ends) in crossing {
        let low = if ends[0][1] < y { ends[0] } else { ends[1] };
        assert!(s.trim(id, low));
    }
    let below = lines_within(&s, |p| p[1] < y - 1e-6);
    // 下の穴の輪を残しても消しても、上の穴は穴のまま
    let ring = lines_within(&s, |p| inside(p, inner[0]));
    for keep_ring in [true, false] {
        let mut t = s.clone();
        let gone: Vec<_> = below
            .iter()
            .copied()
            .filter(|id| !(keep_ring && ring.contains(id)))
            .collect();
        t.remove_entities(&gone);
        let after = sketch_regions(&t);
        assert_eq!(after.len(), 1 + usize::from(keep_ring), "{keep_ring}");
        let upper = after.iter().find(|r| !r.holes.is_empty()).expect("上の穴");
        assert_eq!(upper.holes.len(), 1);
        let (p, q) = ring_box(&upper.holes[0]);
        for i in 0..2 {
            assert!((p[i] - inner[1].0[i]).abs() < 1e-6, "{p:?}");
            assert!((q[i] - inner[1].1[i]).abs() < 1e-6, "{q:?}");
        }
    }
}

/// 重なる輪で描く字(「口」の枠と横棒、「A」の足と横棒、輪が自分と交わる「の」)も、線に分解した時に
/// 穴が埋まらず、文字のまま押し出した時と同じ領域になる。
#[test]
fn exploded_letters_have_the_same_regions_as_the_text() {
    for (bytes, text) in [(jp(), "A8回口のOg"), (cff(), "A8Og")] {
        for ch in text.chars().map(String::from) {
            let f = font(&bytes, &ch);
            let summary = |mut r: Vec<kmb_core::Region>| {
                r.sort_by(|a, b| area(a).total_cmp(&area(b)));
                r.iter()
                    .map(|x| (x.holes.len(), area(x)))
                    .collect::<Vec<_>>()
            };
            let as_text = summary(regions_of(&ch, &f, &Style::new(Font::Sans, 10.0)));
            let as_lines = summary(sketch_regions(&exploded(&ch, &f)));
            assert_eq!(as_lines.len(), as_text.len(), "{ch}");
            for (a, b) in as_lines.iter().zip(&as_text) {
                assert_eq!(a.0, b.0, "{ch} の穴");
                assert!((a.1 - b.1).abs() < 1e-2, "{ch}: {} ≠ {}", a.1, b.1);
            }
        }
    }
}

/// 点 `p` を輪が回る数(右回りは負)。
fn winding(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> i32 {
    let mut n = 0;
    for r in rings {
        for (i, a) in r.iter().enumerate() {
            let b = r[(i + 1) % r.len()];
            let side = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            if a[1] <= p[1] && b[1] > p[1] && side > 0.0 {
                n += 1;
            } else if a[1] > p[1] && b[1] <= p[1] && side < 0.0 {
                n -= 1;
            }
        }
    }
    n
}

/// 字の輪が囲む所は、どの字でも・どの大きさでも・字が重なっても塗られ、穴と字の外は塗られない。
/// 格子の点で、輪の回る数と領域を比べる。
#[test]
fn every_letter_is_filled_where_its_rings_wind() {
    let polygon = |segs: &mut dyn Iterator<Item = (&Segment, bool)>| {
        let mut out = vec![];
        for (s, back) in segs {
            let mut pts = s.polyline(256);
            pts.push(s.end_point());
            if back {
                pts.reverse();
            }
            pts.pop();
            out.extend(pts);
        }
        out
    };
    let mut cases = vec![];
    for (bytes, text) in [(jp(), "自作回の名入れ口AOgo8"), (cff(), "AOgo8")] {
        let f = font(&bytes, text);
        for height in [1.0, 10.0, 200.0] {
            cases.extend(
                text.chars()
                    .map(|c| (c.to_string(), f.clone(), height, 0.0)),
            );
            // 詰めて隣の字と重ねた文
            cases.push((text.to_string(), f.clone(), height, -0.35 * height));
        }
    }
    for (text, f, height, spacing) in cases {
        let mut style = Style::new(Font::Sans, height);
        style.spacing = spacing;
        let rings = lay_out_with(&text, &style, Some(&f), [0.0, 0.0]).rings;
        let drawn: Vec<Vec<[f64; 2]>> = rings
            .iter()
            .map(|r| polygon(&mut r.iter().map(|(s, back)| (s, *back))))
            .collect();
        let filled: Vec<Vec<[f64; 2]>> = glyph::regions(rings, None)
            .iter()
            .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
            .map(|l| polygon(&mut l.edges.iter().map(|e| (&e.segment, e.reversed))))
            .collect();
        let all = || drawn.iter().flatten();
        let lo = [0, 1].map(|i| all().map(|p| p[i]).fold(f64::MAX, f64::min));
        let hi = [0, 1].map(|i| all().map(|p| p[i]).fold(f64::MIN, f64::max));
        let n = 80;
        // 縁のすぐ近くは、重なる輪をまとめる時に曲線を折れ線にした分だけ違ってよい
        let near_edge = |p: [f64; 2]| {
            drawn.iter().any(|r| {
                r.iter().enumerate().any(|(i, a)| {
                    let b = r[(i + 1) % r.len()];
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let w = [p[0] - a[0], p[1] - a[1]];
                    let dd = (d[0] * d[0] + d[1] * d[1]).max(1e-18);
                    let t = ((w[0] * d[0] + w[1] * d[1]) / dd).clamp(0.0, 1.0);
                    (w[0] - d[0] * t).hypot(w[1] - d[1] * t) < 2e-3 * height
                })
            })
        };
        for k in 0..n * n {
            let p = [k % n, k / n];
            let p = [0, 1].map(|i| lo[i] + (hi[i] - lo[i]) * (p[i] as f64 + 0.437) / n as f64);
            let same = (winding(&drawn, p) != 0) == (winding(&filled, p) != 0);
            assert!(
                same || near_edge(p),
                "{text} {height} mm: {p:?} の塗りが違う"
            );
        }
    }
}
