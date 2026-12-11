//! カム・自在継手・クラッチ・巻き掛けの機能の登録。

pub mod cam;
pub mod clutch;
pub mod universal;
pub mod wrap;

pub fn register(reg: &mut kmb_core::Registry) {
    cam::register(reg);
    clutch::register(reg);
    universal::register(reg);
    wrap::register(reg);
}
