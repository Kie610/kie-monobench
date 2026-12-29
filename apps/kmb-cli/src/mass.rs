//! `mass` の人が読む出力。

use crate::out::{Out, outln};
use kmb_core::Problem;
use kmb_session::BodyMass;

/// ボディごとの体積・表面積・外形・重心・質量。測れないボディは理由を書いて次へ進む。
pub(crate) fn write(out: &mut Out, all: &[BodyMass]) -> Result<(), Problem> {
    let r3 = |p: [f64; 3]| p.map(|v| (v * 1e3).round() / 1e3 + 0.0);
    for b in all {
        outln!(out, "{}:", b.name)?;
        let Some(m) = &b.props else {
            if let Some(why) = &b.error {
                outln!(out, "  測れませんでした({why})")?;
            }
            if let Some(sheet) = &b.sheet {
                outln!(out, "  {}", sheet.description)?;
                outln!(out, "  面積 {:.3} mm²", sheet.area)?;
                outln!(
                    out,
                    "  外形 最小 {:?}、最大 {:?} mm",
                    r3(sheet.min),
                    r3(sheet.max)
                )?;
            }
            continue;
        };
        outln!(out, "  体積   {:.3} mm³", m.volume)?;
        outln!(out, "  表面積 {:.3} mm²", m.area)?;
        outln!(
            out,
            "  外形   {:.3} × {:.3} × {:.3} mm(最小 {:?}、最大 {:?})",
            m.max[0] - m.min[0],
            m.max[1] - m.min[1],
            m.max[2] - m.min[2],
            r3(m.min),
            r3(m.max)
        )?;
        if let Some(c) = m.centroid {
            outln!(out, "  重心   {:?} mm", r3(c))?;
        }
        if let (Some(name), Some(d), Some(g)) = (&b.material, b.density, b.mass) {
            outln!(out, "  材料   {name}({d} g/cm³)")?;
            outln!(out, "  質量   {g:.3} g")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, io, rc::Rc};

    struct Shared(Rc<RefCell<Vec<u8>>>);
    impl io::Write for Shared {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// 確かめること: 測れないボディは名前と理由を書き、その後のボディの値も書く。
    #[test]
    fn a_body_that_cannot_be_measured_shows_why_and_the_rest_follow() {
        let row = |name: &str, props, error: Option<&str>| BodyMass {
            name: name.into(),
            root: kmb_core::FeatureId(1),
            props,
            sheet: None,
            error: error.map(str::to_string),
            material: Some("鋼".into()),
            density: Some(7.85),
            mass: props.map(|p: kmb_core::MassProps| p.volume * 7.85e-3),
            mass_inertia: None,
            principal_moments: None,
            principal_axes: None,
        };
        let cube = kmb_core::MassProps {
            volume: 1000.0,
            area: 600.0,
            min: [0.0; 3],
            max: [10.0; 3],
            centroid: Some([5.0; 3]),
            inertia: None,
        };
        let text = Rc::new(RefCell::new(Vec::new()));
        write(
            &mut Out::new(Box::new(Shared(text.clone()))),
            &[
                row("壊れた板", None, Some("体積を積分できません")),
                row("台", Some(cube), None),
            ],
        )
        .unwrap();
        let text = String::from_utf8(text.borrow().clone()).unwrap();
        assert!(
            text.contains("壊れた板:\n  測れませんでした(体積を積分できません)\n台:\n"),
            "{text}"
        );
        assert!(text.contains("質量   7.850 g"), "{text}");
    }
}
