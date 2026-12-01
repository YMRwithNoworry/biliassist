mod app;
mod auth;
mod cloud;
mod platform;
mod tray;

use crate::{auto_reply, runtime, storage};
use app::{AppView, Bootstrap};
use ely_core::{
    theme::{Mode, Palette, Theme},
    Assets,
};
use gpui::{px, rgb, size, AppContext, Bounds, WindowBounds, WindowOptions};

pub fn run() {
    let bootstrap = runtime().block_on(async {
        let auth = auth::restore_session().await;
        let licensed =
            platform::is_licensed() || auth.as_ref().is_some_and(|session| session.tier == "plus");
        Bootstrap {
            accounts: storage::get_accounts().await.unwrap_or_default(),
            settings: auto_reply::get_settings().await.unwrap_or_default(),
            licensed,
            autostart: platform::is_autostart_enabled().unwrap_or(false),
            auth,
        }
    });

    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            ely_core::init(cx).expect("无法初始化 Ely 组件");
            Theme::set_palette(Mode::Dark, Some(workspace_palette()), cx);
            Theme::set_mode_now(Mode::Dark, cx);

            let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(620.))),
                ..Default::default()
            };
            let bootstrap = bootstrap.clone();

            cx.spawn(async move |cx| {
                let window = cx
                    .open_window(options, |window, cx| {
                        cx.new(|cx| AppView::new(bootstrap, window, cx))
                    })
                    .expect("无法创建 GPUI 主窗口");

                window.update(cx, |_, window, _| {
                    window.set_window_title("B站账号管理工具");
                    window.activate_window();
                })?;

                let main_window = window.into();
                if let Err(error) = tray::install(main_window, cx) {
                    log::error!("无法初始化系统托盘，关闭窗口将退出程序：{error}");
                }
                Ok::<_, anyhow::Error>(())
            })
            .detach();
        });
}

fn workspace_palette() -> Palette {
    let mut colors = Palette::dark(false);
    colors.bg = rgb(0x111521).into();
    colors.sunken = rgb(0x0c101a).into();
    colors.surface = rgb(0x1a2030).into();
    colors.overlay = rgb(0x21293b).into();
    colors.hover = rgb(0x252e43).into();
    colors.active = rgb(0x303952).into();
    colors.border = rgb(0x2b3449).into();
    colors.border_strong = rgb(0x45516b).into();
    colors.fg = rgb(0xf3f5fd).into();
    colors.fg_muted = rgb(0xb2bed7).into();
    colors.fg_subtle = rgb(0x9daac4).into();
    colors.accent = rgb(0x91d5fb).into();
    colors.accent_hover = rgb(0xb1e4ff).into();
    colors.on_accent = rgb(0x132239).into();
    colors.focus = colors.accent;
    colors.link = colors.accent;
    colors.selection = colors.accent.opacity(0.28);
    colors
}
