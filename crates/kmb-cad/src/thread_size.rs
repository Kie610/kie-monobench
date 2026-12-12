//! メートル並目ネジの寸法の表(下穴・通し穴・ザグリ・皿)。穴の機能と、ボルトの通し穴を開ける
//! ほかのソリッドの機能(歯車の割り面の耳など)が同じ表を読む。

/// メートル並目ネジ 1 サイズの寸法(mm)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreadSize {
    pub name: &'static str,
    /// 呼び径
    pub major: f64,
    /// 並目のピッチ
    pub pitch: f64,
    /// 下穴の径
    pub tap_drill: f64,
    /// 通し穴の径(精・中・粗、ISO 273)
    pub clearance: [f64; 3],
    /// 六角穴付きボルト(ISO 4762・JIS B 1176)のザグリの径と深さ。深さは頭が面より沈む値
    pub counterbore: (f64, f64),
    /// 皿ネジの皿の径(90°)。理論の最大の頭の径では沈みすぎるので、実際の頭の径に寄せた値
    pub countersink: f64,
}

/// メートル並目ネジの表。下穴と通し穴は ISO 273・JIS B 1001、ザグリは六角穴付き
/// ボルト用の余裕を持つ寸法。M14 以上のザグリは頭径に 2〜3 mm、頭高に 1 mm の逃げを足す。
/// 皿は頭の径に寄せた参考値で、M14 以上は呼び径の 2 倍。
pub const THREADS: &[ThreadSize] = &[
    ThreadSize {
        name: "M2",
        major: 2.0,
        pitch: 0.4,
        tap_drill: 1.6,
        clearance: [2.2, 2.4, 2.6],
        counterbore: (4.3, 2.2),
        countersink: 4.2,
    },
    ThreadSize {
        name: "M2.5",
        major: 2.5,
        pitch: 0.45,
        tap_drill: 2.05,
        clearance: [2.7, 2.9, 3.1],
        counterbore: (5.0, 2.7),
        countersink: 5.1,
    },
    ThreadSize {
        name: "M3",
        major: 3.0,
        pitch: 0.5,
        tap_drill: 2.5,
        clearance: [3.2, 3.4, 3.6],
        counterbore: (6.5, 3.3),
        countersink: 6.3,
    },
    ThreadSize {
        name: "M4",
        major: 4.0,
        pitch: 0.7,
        tap_drill: 3.3,
        clearance: [4.3, 4.5, 4.8],
        counterbore: (8.0, 4.4),
        countersink: 8.8,
    },
    ThreadSize {
        name: "M5",
        major: 5.0,
        pitch: 0.8,
        tap_drill: 4.2,
        clearance: [5.3, 5.5, 5.8],
        counterbore: (9.5, 5.4),
        countersink: 10.4,
    },
    ThreadSize {
        name: "M6",
        major: 6.0,
        pitch: 1.0,
        tap_drill: 5.0,
        clearance: [6.4, 6.6, 7.0],
        counterbore: (11.0, 6.5),
        countersink: 12.6,
    },
    ThreadSize {
        name: "M8",
        major: 8.0,
        pitch: 1.25,
        tap_drill: 6.8,
        clearance: [8.4, 9.0, 10.0],
        counterbore: (14.0, 8.6),
        countersink: 17.3,
    },
    ThreadSize {
        name: "M10",
        major: 10.0,
        pitch: 1.5,
        tap_drill: 8.5,
        clearance: [10.5, 11.0, 12.0],
        counterbore: (17.5, 10.8),
        countersink: 20.0,
    },
    ThreadSize {
        name: "M12",
        major: 12.0,
        pitch: 1.75,
        tap_drill: 10.2,
        clearance: [13.0, 13.5, 14.5],
        counterbore: (20.0, 13.0),
        countersink: 24.5,
    },
    ThreadSize {
        name: "M14",
        major: 14.0,
        pitch: 2.0,
        tap_drill: 12.0,
        clearance: [15.0, 15.5, 16.5],
        counterbore: (23.0, 15.0),
        countersink: 28.0,
    },
    ThreadSize {
        name: "M16",
        major: 16.0,
        pitch: 2.0,
        tap_drill: 14.0,
        clearance: [17.0, 17.5, 18.5],
        counterbore: (26.0, 17.0),
        countersink: 32.0,
    },
    ThreadSize {
        name: "M20",
        major: 20.0,
        pitch: 2.5,
        tap_drill: 17.5,
        clearance: [21.0, 22.0, 24.0],
        counterbore: (33.0, 21.0),
        countersink: 40.0,
    },
    ThreadSize {
        name: "M24",
        major: 24.0,
        pitch: 3.0,
        tap_drill: 21.0,
        clearance: [25.0, 26.0, 28.0],
        counterbore: (39.0, 25.0),
        countersink: 48.0,
    },
    ThreadSize {
        name: "M30",
        major: 30.0,
        pitch: 3.5,
        tap_drill: 26.5,
        clearance: [31.0, 33.0, 35.0],
        counterbore: (48.0, 31.0),
        countersink: 60.0,
    },
];

/// 名前(例: `M3`)からネジのサイズを探す。
pub fn thread(name: &str) -> Option<&'static ThreadSize> {
    THREADS
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name.trim()))
}
