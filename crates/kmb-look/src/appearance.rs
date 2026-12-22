//! 文書の外観(面ごとの外観)。
//!
//! 外観は名前で指す。名前はまず文書の「このデザイン内」の外観([`AppearanceDef`]。色・粗さを
//! 直した物や複製した物)を引き、無ければ JC のライブラリ([`crate::material::LIBRARY`])を引く。
//! ボディ・部品・面に付けた外観と「このデザイン内」の外観は、文書の区画 [`Appearances`]
//! (`render.appearances`。レンダリングのモジュール kmb-io-render が名乗る)に入る。
//! 面の外観は、ボディ(最初に作った機能)と面の名前の組に付ける。面の名前は形を作り直しても
//! 同じなので、寸法を変えても付いたまま。面が無くなっても別の面に付け替えない(見つからない面として残す)。
//! 割れた面の切れ端(`元#番号`)の番号は割れ方で振り直されるので、切れ端には割った機能も覚え
//! ([`Appearances::split_by`])、その機能を消す・止めた間は同じ名前の別の切れ端を塗らない。
//! 塗る順は、面の外観、ボディの外観、部品の外観、物理材料の色。

use crate::material::{self, Finish, Grain};
use kmb_core::{DocumentData, FeatureId, Registry, SectionType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 1 つの文書に持てる「このデザイン内」の外観の数の上限。
const MAX_DEFS: usize = 500;

/// 「このデザイン内」の外観(ライブラリの外観の色・粗さを直した物か、複製した物)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppearanceDef {
    pub name: String,
    /// 分類([`crate::material::CATEGORIES`] のどれか。知らない分類は「その他」に並べる)
    #[serde(default = "other")]
    pub category: String,
    /// 色(sRGB。木目なら早材の色)
    pub color: [u8; 3],
    /// 金属か(0 か 1。間は金属と塗装の混ざった見た目)
    #[serde(default)]
    pub metallic: f32,
    /// 面の粗さ(0 は鏡、1 はつやなし)
    pub roughness: f32,
    /// 元にしたライブラリの外観(木目はこの外観のを使う)。無ければ同じ名前のライブラリの外観
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

fn other() -> String {
    "その他".into()
}

/// 文書の区画 `render.appearances`: 文書の外観の一式。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Appearances {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defs: Vec<AppearanceDef>,
    /// 面の外観。鍵はボディ(最初に作った機能)、その中は面の名前 → 外観の名前
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub faces: BTreeMap<FeatureId, BTreeMap<String, String>>,
    /// 面の切れ端に外観を付けた時の、その切れ端を割った機能。鍵はボディ(最初に作った機能)、その中は
    /// 面の名前 → 機能。切れ端の名前(`元#番号`)は割れ方で振り直されるので、割った機能を消す・止めると
    /// 同じ名前が別の切れ端に付く。その間は色を描かない(文書には残し、機能を戻せば色も戻る)。
    /// 前の版の文書の面には無い(前と同じく名前だけで引く)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub split_by: BTreeMap<FeatureId, BTreeMap<String, FeatureId>>,
    /// ボディの外観。鍵はボディ(最初に作った機能)。無いボディは部品の外観、無ければ材料の色
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bodies: BTreeMap<FeatureId, String>,
    /// 部品の外観。鍵は部品の番号。外観を付けていない中のボディをこの色で塗る
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<u64, String>,
    /// このアプリの知らない項目(新しいアプリが足した物)。読んだまま書き戻す
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

impl SectionType for Appearances {
    const KEY: &'static str = "render.appearances";
    const VERSION: u32 = 1;
    const LABEL: &'static str = "外観";

    fn check(&self) -> Result<(), String> {
        check_appearances(self)
    }

    fn is_empty(&self) -> bool {
        self.defs.is_empty()
            && self.faces.is_empty()
            && self.split_by.is_empty()
            && self.bodies.is_empty()
            && self.components.is_empty()
            && self.rest.is_empty()
    }
}

/// 文書の外観。区画を読めなければログに残して空(どのボディも材料の色)。
pub fn of(data: &DocumentData) -> Appearances {
    data.section().unwrap_or_else(|e| {
        log::warn!("{e}");
        Appearances::default()
    })
}

/// 文書の外観に、別のボディから作ったボディが元のボディから受け継ぐボディの外観を足した物
/// ([`crate::material::resolved`] と同じ決まり)。同じ部品を置いた場所のボディ([`placed_bodies`])は、
/// 面の外観と、元の部品に付けた外観も受け継ぐ(面の名前が元と同じなので、同じ面に出る)。面の名前の
/// 変わる写し(パターン)と割った残りは、面の外観を受け継がない。
pub fn resolved(data: &DocumentData, registry: &Registry) -> Appearances {
    let mut a = of(data);
    crate::material::inherit(&mut a.bodies, &kmb_core::body_sources(data, registry));
    if !a.faces.is_empty() || !a.components.is_empty() {
        for (new, src) in placed_bodies(data, registry) {
            a.follow(data, new, src);
        }
    }
    a
}

/// 形を写さずに置き直したボディ(同じ部品をいくつも置いた物)と、その元のボディ。どちらもボディを
/// 最初に作った機能で、置いた機能の番号の順。
pub fn placed_bodies(data: &DocumentData, registry: &Registry) -> Vec<(FeatureId, FeatureId)> {
    kmb_core::BodyTable::build(data, registry)
        .occurrences()
        .filter_map(|l| {
            let of = l.of?;
            (l.id.part == 0 && of.part == 0).then_some((l.id.root, of.root))
        })
        .collect()
}

/// 文書のボディ `root` の外観の名前([`Appearances::appearance_of`]。元のボディから受け継ぐ外観も)。
pub fn appearance_of(data: &DocumentData, registry: &Registry, root: FeatureId) -> Option<String> {
    resolved(data, registry)
        .appearance_of(data, root)
        .map(str::to_string)
}

/// ボディ `root` の入っている部品(近い方から外側へ)。
fn parts_around(data: &DocumentData, root: FeatureId) -> Vec<u64> {
    let first = data.component_of(root);
    std::iter::successors(first, |c| c.parent.and_then(|p| data.component(p)))
        .take(data.components.len() + 1)
        .map(|c| c.id)
        .collect()
}

/// 名前から引いた外観の値。
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub name: String,
    pub category: String,
    pub color: [u8; 3],
    pub finish: Finish,
    /// 「このデザイン内」で直した外観か(偽ならライブラリのまま)
    pub custom: bool,
}

impl Appearances {
    /// ボディ `root` の外観: ボディに付けた外観、なければ入っている部品(近い方から)の外観。
    pub fn appearance_of(&self, data: &DocumentData, root: FeatureId) -> Option<&str> {
        if let Some(a) = self.bodies.get(&root) {
            return Some(a);
        }
        parts_around(data, root)
            .iter()
            .find_map(|c| self.components.get(c))
            .map(String::as_str)
    }

    /// 元のボディ `src` を置き直したボディ `new` に、自分に付けた物が無い所だけ、元の外観を写す。
    /// 部品の外観は近い部品から順に、置いた側の部品、元の側の部品の順で引く。
    fn follow(&mut self, data: &DocumentData, new: FeatureId, src: FeatureId) {
        if !self.bodies.contains_key(&new) {
            let (own, theirs) = (parts_around(data, new), parts_around(data, src));
            let look = |c: Option<&u64>| c.and_then(|c| self.components.get(c)).cloned();
            let from_src = (0..own.len().max(theirs.len()))
                .map(|i| (look(own.get(i)), look(theirs.get(i))))
                .find(|(o, t)| o.is_some() || t.is_some())
                .and_then(|(o, t)| if o.is_none() { t } else { None });
            if let Some(n) = from_src {
                self.bodies.insert(new, n);
            }
        }
        for (face, name) in self.faces.get(&src).cloned().unwrap_or_default() {
            if self.face(new, &face).is_none() {
                let by = self.split_by.get(&src).and_then(|m| m.get(&face)).copied();
                self.set_face(new, &face, Some(&name), by);
            }
        }
    }

    /// ボディ `root` の外観を `name` にする。空か `None` なら外す(部品か材料の色に戻る)。
    pub fn set_body(&mut self, root: FeatureId, name: Option<&str>) {
        match name.map(str::trim) {
            Some(n) if !n.is_empty() => {
                self.bodies.insert(root, n.to_string());
            }
            _ => {
                self.bodies.remove(&root);
            }
        }
    }

    /// 部品 `id` の外観を `name` にする。空か `None` なら外す。
    pub fn set_component(&mut self, id: u64, name: Option<&str>) {
        match name.map(str::trim) {
            Some(n) if !n.is_empty() => {
                self.components.insert(id, n.to_string());
            }
            _ => {
                self.components.remove(&id);
            }
        }
    }

    /// 部品の外観のうち、文書 `data` に今ある部品の物(消した部品の外観は取り消しで戻るまで残る)。
    fn live_components<'a>(
        &'a self,
        data: &'a DocumentData,
    ) -> impl Iterator<Item = (u64, &'a String)> + 'a {
        self.components
            .iter()
            .filter(|(id, _)| data.component(**id).is_some())
            .map(|(id, a)| (*id, a))
    }

    /// 外観 `name` を使っている所: ボディ(最初の機能)、部品(文書に今ある物)、面(ボディと面の名前)。
    pub fn users(
        &self,
        data: &DocumentData,
        name: &str,
    ) -> (Vec<FeatureId>, Vec<u64>, Vec<(FeatureId, String)>) {
        let bodies = self
            .bodies
            .iter()
            .filter(|(_, a)| a.as_str() == name)
            .map(|(r, _)| *r)
            .collect();
        let comps = self
            .live_components(data)
            .filter(|(_, a)| a.as_str() == name)
            .map(|(c, _)| c)
            .collect();
        let faces = self
            .faces
            .iter()
            .flat_map(|(r, m)| {
                m.iter()
                    .filter(|(_, a)| a.as_str() == name)
                    .map(|(f, _)| (*r, f.clone()))
            })
            .collect();
        (bodies, comps, faces)
    }

    /// 「このデザイン内」の外観の名前: 直した・複製した外観、次にボディ・部品・面で使っている
    /// ライブラリの外観(出てきた順。重ねない)。
    pub fn design_names(&self, data: &DocumentData) -> Vec<String> {
        let mut out: Vec<String> = self.defs.iter().map(|d| d.name.clone()).collect();
        let used = self
            .bodies
            .values()
            .chain(self.live_components(data).map(|(_, a)| a))
            .chain(self.faces.values().flat_map(|m| m.values()));
        for n in used {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    /// 名前 `name` の「このデザイン内」の外観。
    pub fn def(&self, name: &str) -> Option<&AppearanceDef> {
        let name = name.trim();
        self.defs.iter().find(|d| d.name == name)
    }

    /// 名前の外観(「このデザイン内」の外観、無ければライブラリ)。知らない名前は `None`。
    pub fn resolve(&self, name: &str) -> Option<Resolved> {
        if let Some(d) = self.def(name) {
            let grain: Option<Grain> = d
                .base
                .as_deref()
                .and_then(material::library_look)
                .or_else(|| material::library_look(&d.name))
                .and_then(|l| l.finish.grain);
            return Some(Resolved {
                name: d.name.clone(),
                category: d.category.clone(),
                color: d.color,
                finish: Finish {
                    metallic: d.metallic,
                    roughness: d.roughness,
                    grain,
                },
                custom: true,
            });
        }
        material::library_look(name).map(|l| Resolved {
            name: l.name.to_string(),
            category: l.category.to_string(),
            color: l.color,
            finish: l.finish,
            custom: false,
        })
    }

    /// ボディ `root` の面 `face` の外観の名前。
    pub fn face(&self, root: FeatureId, face: &str) -> Option<&str> {
        self.faces.get(&root)?.get(face).map(String::as_str)
    }

    /// ボディ `root` の面 `face` の外観を今描くか。切れ端を割った機能([`Self::split_by`])が文書から
    /// 消えたか止めてあれば描かない(同じ名前の切れ端は別の機能が割った別の面)。
    pub fn face_live(&self, data: &DocumentData, root: FeatureId, face: &str) -> bool {
        match self.split_by.get(&root).and_then(|m| m.get(face)) {
            Some(by) => data.feature(*by).is_some_and(|f| !f.suppressed),
            None => true,
        }
    }

    /// ボディ `root` の面の外観のうち、今描く物(面の名前、外観の名前。[`Self::face_live`])。
    pub fn live_faces<'a>(
        &'a self,
        data: &'a DocumentData,
        root: FeatureId,
    ) -> impl Iterator<Item = (&'a String, &'a String)> + 'a {
        self.faces
            .get(&root)
            .into_iter()
            .flatten()
            .filter(move |(f, _)| self.face_live(data, root, f))
    }

    /// ボディ `root` の面 `face` の外観を `name` にする。`None` なら外す。`by` は面が切れ端の時に
    /// それを割った機能([`Self::split_by`])。
    pub fn set_face(
        &mut self,
        root: FeatureId,
        face: &str,
        name: Option<&str>,
        by: Option<FeatureId>,
    ) {
        match name {
            Some(n) => {
                self.faces
                    .entry(root)
                    .or_default()
                    .insert(face.to_string(), n.to_string());
                match by {
                    Some(by) => {
                        self.split_by
                            .entry(root)
                            .or_default()
                            .insert(face.to_string(), by);
                    }
                    None => self.forget_split(root, face),
                }
            }
            None => {
                if let Some(m) = self.faces.get_mut(&root) {
                    m.remove(face);
                    if m.is_empty() {
                        self.faces.remove(&root);
                    }
                }
                self.forget_split(root, face);
            }
        }
    }

    fn forget_split(&mut self, root: FeatureId, face: &str) {
        if let Some(m) = self.split_by.get_mut(&root) {
            m.remove(face);
            if m.is_empty() {
                self.split_by.remove(&root);
            }
        }
    }

    /// 面の外観の無くなった面の [`Self::split_by`] を捨てる(外観を消した後に呼ぶ)。
    pub fn tidy_split_by(&mut self) {
        let faces = &self.faces;
        self.split_by.retain(|root, m| {
            m.retain(|f, _| faces.get(root).is_some_and(|n| n.contains_key(f)));
            !m.is_empty()
        });
    }

    /// `base` を元にした、まだ使われていない名前(「アルミ (2)」のように番号を付ける。決まりは [`kmb_core::unique_name`])。
    pub fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.def(n).is_some() || material::library_look(n).is_some();
        kmb_core::unique_name(base, |n| n == base || taken(n))
    }
}

/// 外観の一式が使える値か(名前が空でなく重ならない、値が 0〜1、面の名前と外観の名前が空でない)。
/// 面やボディが今あるかは問わない(取り消しで戻るため。無い面は窓が「見つからない面」と出す)。
fn check_appearances(a: &Appearances) -> Result<(), String> {
    if a.defs.len() > MAX_DEFS {
        return Err(format!("外観は {MAX_DEFS} 個までです"));
    }
    for (i, d) in a.defs.iter().enumerate() {
        if d.name.trim().is_empty() || d.name.trim() != d.name {
            return Err("外観の名前が空か、前後に空白があります".into());
        }
        if a.defs[..i].iter().any(|o| o.name == d.name) {
            return Err(format!("外観の名前 {} が重なっています", d.name));
        }
        let ok = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        if !ok(d.metallic) || !ok(d.roughness) {
            return Err(format!("外観 {} の金属・粗さは 0〜1 です", d.name));
        }
    }
    if a.bodies
        .values()
        .chain(a.components.values())
        .any(|n| n.trim().is_empty() || n.trim() != n)
    {
        return Err("ボディか部品の外観の名前が空か、前後に空白があります".into());
    }
    for faces in a.faces.values() {
        if faces.is_empty() {
            return Err("面の外観の空の組があります".into());
        }
        if faces
            .iter()
            .any(|(f, n)| f.trim().is_empty() || n.trim().is_empty())
        {
            return Err("面の名前か外観の名前が空です".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str) -> AppearanceDef {
        AppearanceDef {
            name: name.into(),
            category: "金属".into(),
            color: [10, 20, 30],
            metallic: 1.0,
            roughness: 0.4,
            base: None,
        }
    }

    #[test]
    fn a_design_appearance_overrides_the_library_of_the_same_name() {
        let mut a = Appearances::default();
        assert_eq!(a.resolve("アルミ").map(|r| r.custom), Some(false));
        a.defs.push(def("アルミ"));
        let r = a.resolve("アルミ").unwrap();
        assert!(r.custom);
        assert_eq!(r.color, [10, 20, 30]);
        assert_eq!(r.finish.roughness, 0.4);
        assert!(a.resolve("知らない外観").is_none());
    }

    #[test]
    fn a_copy_of_a_wood_keeps_the_grain() {
        let mut a = Appearances::default();
        let mut d = def("板 (2)");
        d.base = Some("ウォルナット".into());
        a.defs.push(d);
        assert!(a.resolve("板 (2)").unwrap().finish.grain.is_some());
        assert_eq!(a.free_name("板"), "板 (3)");
    }

    #[test]
    fn a_piece_is_kept_but_not_drawn_while_its_splitter_is_gone() {
        let mut data = DocumentData::default();
        let mut a = Appearances::default();
        let (root, by) = (FeatureId(1), FeatureId(5));
        a.set_face(root, "f1:start#1", Some("赤"), Some(by));
        a.set_face(root, "f1:end", Some("青"), None);
        // 割った機能 5 が文書に無い: 切れ端は描かず、ほかの面は描く
        assert!(!a.face_live(&data, root, "f1:start#1"));
        let live: Vec<_> = a.live_faces(&data, root).map(|(f, _)| f.as_str()).collect();
        assert_eq!(live, vec!["f1:end"]);
        // 割った機能がある間は描く。止めると描かない
        data.features.push(
            serde_json::from_value(
                serde_json::json!({"id": by.0, "type_id": "x", "name": "溝", "data": null}),
            )
            .unwrap(),
        );
        assert!(a.face_live(&data, root, "f1:start#1"));
        data.features[0].suppressed = true;
        assert!(!a.face_live(&data, root, "f1:start#1"));
        // 外すと覚えた機能も捨てる。外観を消した後の片付けも同じ
        a.set_face(root, "f1:start#1", None, None);
        assert!(a.split_by.is_empty());
        a.set_face(root, "f1:start#1", Some("赤"), Some(by));
        a.faces.get_mut(&root).unwrap().remove("f1:start#1");
        a.tidy_split_by();
        assert!(a.split_by.is_empty());
    }

    #[test]
    fn bad_values_are_refused() {
        let mut a = Appearances::default();
        a.defs.push(def("x"));
        assert!(check_appearances(&a).is_ok());
        a.defs.push(def("x"));
        assert!(check_appearances(&a).is_err());
        a.defs.pop();
        a.defs[0].roughness = 1.5;
        assert!(check_appearances(&a).is_err());
        a.defs[0].roughness = 0.5;
        a.faces.insert(FeatureId(1), BTreeMap::new());
        assert!(check_appearances(&a).is_err());
        a.faces.insert(
            FeatureId(1),
            BTreeMap::from([("f1:end".into(), "赤".into())]),
        );
        assert!(check_appearances(&a).is_ok());
        assert_eq!(a.face(FeatureId(1), "f1:end"), Some("赤"));
    }
}
