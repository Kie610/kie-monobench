//! 動いている間の描画の誤りで落ちず、次の瞬間に描き直すための扱い。
//!
//! 窓の大きさを変えた時やスリープの後には、描く先の面が古くなったり失われたりする。また
//! wgpu は誰も受け取らない誤りを既定ではパニックにするので、egui の描画の 1 回の失敗で
//! アプリごと落ちて作業が消えていた。ここでは誤りをログに出してその回だけ描かずに続け、
//! 次の回に描き直す(3D のビューが自分で受ける誤りは gpu3d の誤りの範囲が先に受ける)。
//!
//! 描画の装置そのものを失った時(ドライバのリセット・入れ替え、外付けの GPU が外れた)は、
//! 同じ装置では二度と描けない。窓の描き手(eframe)は装置を作り直す口を持たないので、
//! 失ったことを印で画面の回へ渡し、画面の回が変更を写しに残してから開き直す(main.rs)。

use eframe::egui;
use eframe::egui_wgpu::SurfaceErrorAction;
use eframe::wgpu;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// 描く先の面が使えない時の扱い。面を作り直すか設定し直し、どちらも次の回の描画を頼むので、
/// 待ちの切れや確かめの誤りでも画面が止まったままにならない。隠れている間だけは描かずに待つ
/// (窓が見えれば描き直しが来る)。
pub fn surface_action(status: &wgpu::CurrentSurfaceTexture) -> SurfaceErrorAction {
    match status {
        wgpu::CurrentSurfaceTexture::Occluded => SurfaceErrorAction::SkipFrame,
        wgpu::CurrentSurfaceTexture::Lost => {
            log::info!("描く先の面を失ったので作り直す");
            SurfaceErrorAction::RecreateSurface
        }
        wgpu::CurrentSurfaceTexture::Outdated => SurfaceErrorAction::Reconfigure,
        other => {
            log::warn!("描く先の面を取れなかったので、設定し直して次の回に描く: {other:?}");
            SurfaceErrorAction::Reconfigure
        }
    }
}

/// 誤りを n 回目にログへ出すか。毎回の描画で同じ誤りが続いてもログを埋めないよう、
/// 1・2・4・8… 回目だけ出す。
fn should_log(n: u64) -> bool {
    n.is_power_of_two()
}

/// 描画の装置を失ったことを、装置の知らせ(どのスレッドから来るかは決まっていない)から
/// 画面の回へ渡す印。
#[derive(Clone, Default)]
pub struct DeviceLoss(Arc<AtomicBool>);

impl DeviceLoss {
    /// 失ったか。1 度だけ真を返す(開き直しを 2 度始めない)。
    pub fn take(&self) -> bool {
        self.0.swap(false, Ordering::SeqCst)
    }
}

/// 装置を失った知らせを受けた。終わる時の片付け(`Destroyed`)は失ったうちに数えない。
/// 失ったなら印を付け、画面の回を呼ぶ(止まった画面のままにしない)。
fn on_device_lost(
    reason: wgpu::DeviceLostReason,
    message: &str,
    loss: &DeviceLoss,
    ctx: &egui::Context,
) {
    if reason == wgpu::DeviceLostReason::Destroyed {
        log::debug!("描画装置を片付けた: {message}");
        return;
    }
    log::error!("描画装置を失った({reason:?}): {message}");
    loss.0.store(true, Ordering::SeqCst);
    ctx.request_repaint();
}

/// 装置を失った後の開き直し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// GPU で開き直す(ドライバのリセットや入れ替えの後は、作り直した装置で描ける)
    Gpu,
    /// ソフトウェア描画で開き直す(GPU で開き直してもまた失った、GPU が外れた)
    Software,
    /// 開き直さず、写しを残したことを知らせて終える(ソフトウェア描画でも失った)
    Stop,
}

/// 装置を失って開き直した回数を、開き直した起動に渡す環境変数。
pub const LOST_ENV: &str = "JC_DEVICE_LOST";

/// `cpu` はソフトウェア描画で動いているか、`before` はこの起動までに装置を失って開き直した回数。
/// 最初は GPU で、2 度目はソフトウェア描画で開き直し、それでも失えば止める(開き直しを繰り返さない)。
pub fn restart_plan(cpu: bool, before: u32) -> Restart {
    match before {
        0 if !cpu => Restart::Gpu,
        0 | 1 => Restart::Software,
        _ => Restart::Stop,
    }
}

/// 環境変数 `LOST_ENV` の値から、開き直した回数を読む(無い・読めなければ 0)。
pub fn lost_before(v: Option<&str>) -> u32 {
    v.and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// 描画装置に、受け手の無い誤りと装置を失った時の扱いを付ける。誤りはパニックにせずログに出し、
/// 次の回の描画を頼む。装置を失えば `loss` に印を付ける。
pub fn install_device_handlers(ctx: &egui::Context, device: &wgpu::Device, loss: &DeviceLoss) {
    let count = Arc::new(AtomicU64::new(0));
    let repaint = ctx.clone();
    device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
        let n = count.fetch_add(1, Ordering::Relaxed) + 1;
        if should_log(n) {
            log::error!("描画の誤り({n} 回目。この回は描かずに続ける): {e}");
        }
        repaint.request_repaint();
    }));
    // 終わる時の装置の片付けでも呼ばれる
    let (loss, ctx) = (loss.clone(), ctx.clone());
    device.set_device_lost_callback(move |reason, message| {
        on_device_lost(reason, &message, &loss, &ctx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_errors_retry_next_frame() {
        use wgpu::CurrentSurfaceTexture as S;
        assert!(matches!(
            surface_action(&S::Occluded),
            SurfaceErrorAction::SkipFrame
        ));
        assert!(matches!(
            surface_action(&S::Lost),
            SurfaceErrorAction::RecreateSurface
        ));
        // 待ちの切れ・確かめの誤りも描かずに捨てたままにせず、設定し直して次の回を頼む
        for s in [S::Outdated, S::Timeout, S::Validation] {
            assert!(matches!(
                surface_action(&s),
                SurfaceErrorAction::Reconfigure
            ));
        }
    }

    /// 装置を失った知らせで印が付き、画面の回が 1 度だけ開き直しを始める。終わる時の
    /// 片付けでは付かない(閉じるたびに開き直さない)。
    #[test]
    fn a_lost_device_is_marked_once_but_a_closing_one_is_not() {
        let ctx = egui::Context::default();
        let loss = DeviceLoss::default();
        on_device_lost(wgpu::DeviceLostReason::Destroyed, "閉じた", &loss, &ctx);
        assert!(!loss.take());
        on_device_lost(
            wgpu::DeviceLostReason::Unknown,
            "ドライバのリセット",
            &loss,
            &ctx,
        );
        assert!(loss.take());
        assert!(!loss.take(), "開き直しは 1 度だけ");
    }

    /// GPU → ソフトウェア描画 → 止める、の順で、開き直しを繰り返さない。
    #[test]
    fn restarts_fall_back_to_software_then_stop() {
        assert_eq!(restart_plan(false, 0), Restart::Gpu);
        assert_eq!(restart_plan(false, 1), Restart::Software);
        assert_eq!(restart_plan(true, 0), Restart::Software);
        assert_eq!(restart_plan(true, 1), Restart::Software);
        assert_eq!(restart_plan(false, 2), Restart::Stop);
        assert_eq!(lost_before(None), 0);
        assert_eq!(lost_before(Some("1")), 1);
        assert_eq!(lost_before(Some("x")), 0);
    }

    #[test]
    fn repeated_errors_log_sparsely() {
        let logged: Vec<u64> = (1..=20).filter(|&n| should_log(n)).collect();
        assert_eq!(logged, vec![1, 2, 4, 8, 16]);
    }
}
