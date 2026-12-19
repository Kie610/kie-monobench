//! 編集パネルで機能を直し終える時の、履歴の印と取り消しの段の始末。

use super::Headless;
use kmb_core::FeatureId;

impl Headless {
    /// 機能 `id` を直し終える(直した所は残す)。`start` は直し始めた時の取り消しの深さ([`Headless::mark`])、
    /// `marker` は直し始めに履歴の印をその機能の後ろへ進めた時の、進める前の印の位置(計算する機能の数)。
    ///
    /// 印を進めていたら直す前の所へ戻し、直し始めからの変更(進めた印と戻した印を含む)を 1 回の
    /// 取り消しにまとめる。取り消すと形も印も直す前へ戻る。段の名前は最後に直した変更の名前。
    /// 何も直していなければ、進めた印だけを捨てる(やり直しにも残さない)。直している間に印を
    /// 動かしていたらその位置のまま、直し始めより前まで取り消していたら何もしない。
    /// 文書を変えたら(印を戻した・捨てた)真。
    pub fn finish_editing(&mut self, id: FeatureId, start: usize, marker: Option<usize>) -> bool {
        // 印を進めた変更の後(直した変更はここから)
        let first = start + usize::from(marker.is_some());
        let now = self.doc.undo_depth();
        if now < first {
            return false;
        }
        if now == first {
            if marker.is_some() && self.rollback_to(start) > 0 {
                log::info!("{id:?} は直さずに終えたので、進めた履歴の印を戻す");
                return true;
            }
            return false;
        }
        let label = self
            .doc
            .undo_labels()
            .last()
            .map(|l| l.to_string())
            .unwrap_or_default();
        let mut changed = false;
        if let Some(k) = marker {
            let data = self.doc.data();
            let here = data.features.iter().position(|f| f.id == id);
            if here.is_some_and(|i| i + 1 == data.active_len())
                && let Some(tx) =
                    crate::edit::step_rollback(data, k as i32 - data.active_len() as i32)
            {
                log::info!("{id:?} を直し終えたので、履歴の印を直す前の所へ戻す");
                match self.apply(tx) {
                    Ok(()) => changed = true,
                    Err(e) => log::warn!("履歴の印を戻せない: {e}"),
                }
            }
        }
        let n = self.doc.squash_since(start, &label);
        if n > 1 {
            log::info!("{id:?} を直した {n} 手を 1 回の取り消し「{label}」にまとめた");
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 確かめること: 印より後の機能を直し終えると印が戻り、直した分が 1 段にまとまる。
    #[test]
    fn finishing_an_edit_puts_the_marker_back_and_makes_one_undo_step() {
        let mut h = Headless::new(kmb_bundle::modules());
        let empty = json!({ "entities": [], "constraints": [] });
        let ids: Vec<FeatureId> = ["前", "後"]
            .into_iter()
            .map(|name| {
                h.add_feature("cad.sketch@1", Some(name), empty.clone())
                    .unwrap()
            })
            .collect();
        let edit = crate::edit::roll_back_after;
        h.apply(edit(h.doc().data(), Some(ids[0])).unwrap())
            .unwrap();
        let marker = h.doc().data().active_len();
        let start = h.mark();
        // 画面が直し始めに印を進め、2 回直す
        h.apply(edit(h.doc().data(), Some(ids[1])).unwrap())
            .unwrap();
        for hidden in [true, false] {
            h.apply(crate::edit::set_suppressed(&[ids[1]], hidden))
                .unwrap();
        }
        assert!(h.finish_editing(ids[1], start, Some(marker)));
        assert_eq!(h.doc().data().active_len(), marker, "印が直す前の所");
        assert_eq!(h.mark(), start + 1, "直した分は 1 段");
        h.undo().unwrap();
        assert_eq!(h.mark(), start);
        assert_eq!(h.doc().data().active_len(), marker);
        // 何も直さずに終えると、進めた印だけを捨てる
        h.apply(edit(h.doc().data(), Some(ids[1])).unwrap())
            .unwrap();
        assert!(h.finish_editing(ids[1], start, Some(marker)));
        assert_eq!((h.mark(), h.doc().data().active_len()), (start, marker));
    }
}
