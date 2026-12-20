mod accounts;
mod reply;

use super::auth::{self, AuthSession};
use super::cloud;
use super::platform;
use crate::auto_reply;
use crate::auto_reply::models::{
    AutoReplySettings, ChannelReplySettings, MsgSource, ReplyHistory, ReplyPolicy,
    TrackedVideoSettings,
};
use crate::bilibili;
use crate::runtime;
use crate::storage::{self, Account};
use base64::Engine as _;
use ely_core::{
    buttons::{Button, ButtonVariant},
    feedback::Alert,
    forms::{Input, Switch, TextInput},
    layout::ScrollArea,
    navigation::NavItem,
    primitives::{FocusScope, Icon, IconName, Severity},
    theme::{ActiveTheme, Radius},
};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, px, AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable,
    FontWeight, Image, ImageFormat, IntoElement, ParentElement, Render, ScrollHandle, Styled, Task,
    Window,
};
use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

fn h_flex() -> Div {
    div().flex().items_center()
}

fn v_flex() -> Div {
    div().flex().flex_col()
}

fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface)
        .rounded(theme.radius(Radius::Lg))
        .p_5()
}

fn brand_mark(cx: &App) -> Div {
    let colors = &cx.theme().colors;
    h_flex()
        .size_11()
        .flex_shrink_0()
        .justify_center()
        .rounded_xl()
        .bg(colors.accent)
        .child(Icon::new(IconName::Monitor).color(colors.on_accent))
}

#[derive(Clone)]
pub struct Bootstrap {
    pub accounts: Vec<Account>,
    pub settings: AutoReplySettings,
    pub licensed: bool,
    pub autostart: bool,
    pub auth: Option<AuthSession>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Auth,
    Login,
    Accounts,
    AutoReply,
    History,
    Settings,
    Sponsor,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Auth => "账号登录",
            Self::Login => "添加哔哩哔哩账号",
            Self::Accounts => "哔哩哔哩账号",
            Self::AutoReply => "自动回复",
            Self::History => "回复记录",
            Self::Settings => "设置",
            Self::Sponsor => "支持项目",
        }
    }
}

struct TrackedVideoEditor {
    bvid: Entity<TextInput>,
    message: Entity<TextInput>,
}

impl TrackedVideoEditor {
    fn new(video: &TrackedVideoSettings, window: &mut Window, cx: &mut Context<AppView>) -> Self {
        let bvid = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .label("视频 BV 号")
                .placeholder("例如 BV1xx411c7mD");
            input.set_text(video.bvid.clone(), cx);
            input
        });
        let message = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .multi_line(3, 5)
                .label("独立回复内容")
                .placeholder("输入该视频的独立回复内容");
            input.set_text(video.reply.message.clone(), cx);
            input
        });
        Self { bvid, message }
    }
}

pub struct AppView {
    focus_handle: FocusHandle,
    page_scroll: ScrollHandle,
    page: Page,
    accounts: Vec<Account>,
    settings: AutoReplySettings,
    licensed: bool,
    autostart: bool,
    auth: Option<AuthSession>,
    otp_sent: bool,
    active_channel: usize,
    use_otp: bool,
    show_advanced: bool,
    show_tracked_videos: bool,
    history_filter: Option<MsgSource>,
    history_limit: usize,
    history: Vec<ReplyHistory>,
    history_subscription: Option<Task<()>>,
    busy: bool,
    backend_generation: u64,
    notice: Option<(String, bool)>,
    qr_image: Option<Arc<Image>>,
    qr_status: String,
    license_input: Entity<TextInput>,
    email_input: Entity<TextInput>,
    password_input: Entity<TextInput>,
    otp_input: Entity<TextInput>,
    interval_input: Entity<TextInput>,
    channel_messages: [Entity<TextInput>; 4],
    tracked_editors: Vec<TrackedVideoEditor>,
}

impl AppView {
    pub fn new(mut bootstrap: Bootstrap, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let license_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .label("Plus 激活码")
                .placeholder("输入 Plus 激活码")
        });
        let email_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .label("邮箱地址")
                .placeholder("邮箱地址")
        });
        let password_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .label("密码")
                .placeholder("密码")
                .masked()
        });
        let otp_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .label("邮件验证码")
                .placeholder("邮件验证码")
        });
        let interval_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .label("完整检查间隔（秒）")
                .placeholder("检查间隔")
                .filter(|ch| ch.is_ascii_digit());
            input.set_text(bootstrap.settings.interval.to_string(), cx);
            input
        });
        let channel_messages = std::array::from_fn(|index| {
            let source = Self::source_for_index(index);
            let value = bootstrap.settings.channel(source).message.clone();
            cx.new(|cx| {
                let mut input = TextInput::new(window, cx)
                    .multi_line(3, 7)
                    .label("默认回复内容")
                    .placeholder("输入自动回复内容");
                input.set_text(value, cx);
                input
            })
        });
        let tracked_editors = bootstrap
            .settings
            .tracked_videos
            .iter()
            .map(|video| TrackedVideoEditor::new(video, window, cx))
            .collect();

        bootstrap.settings.history.clear();
        let page = Self::landing_page(
            bootstrap.auth.is_some(),
            bootstrap.licensed,
            &bootstrap.accounts,
        );
        Self {
            focus_handle: cx.focus_handle(),
            page_scroll: ScrollHandle::new(),
            page,
            accounts: bootstrap.accounts,
            settings: bootstrap.settings,
            licensed: bootstrap.licensed,
            autostart: bootstrap.autostart,
            auth: bootstrap.auth,
            otp_sent: false,
            active_channel: 0,
            use_otp: false,
            show_advanced: false,
            show_tracked_videos: false,
            history_filter: None,
            history_limit: reply::HISTORY_PAGE_SIZE,
            history: Vec::new(),
            history_subscription: None,
            busy: false,
            backend_generation: 0,
            notice: None,
            qr_image: None,
            qr_status: "使用哔哩哔哩客户端扫码登录。".into(),
            license_input,
            email_input,
            password_input,
            otp_input,
            interval_input,
            channel_messages,
            tracked_editors,
        }
    }

    fn landing_page(signed_in: bool, licensed: bool, accounts: &[Account]) -> Page {
        if !signed_in {
            Page::Auth
        } else if licensed && accounts.iter().any(|account| account.active) {
            Page::AutoReply
        } else {
            Page::Accounts
        }
    }

    fn source_for_index(index: usize) -> MsgSource {
        MsgSource::ALL[index]
    }

    fn current_source(&self) -> MsgSource {
        Self::source_for_index(self.active_channel)
    }

    fn current_channel_mut(&mut self) -> &mut ChannelReplySettings {
        match self.active_channel {
            0 => &mut self.settings.channels.comment.reply,
            1 => &mut self.settings.channels.dynamic.reply,
            2 => &mut self.settings.channels.direct_message,
            _ => &mut self.settings.channels.follow,
        }
    }

    fn current_like_comments(&self) -> Option<bool> {
        match self.active_channel {
            0 => Some(self.settings.channels.comment.like_comments),
            1 => Some(self.settings.channels.dynamic.like_comments),
            _ => None,
        }
    }

    fn set_current_like_comments(&mut self, enabled: bool) {
        match self.active_channel {
            0 => self.settings.channels.comment.like_comments = enabled,
            1 => self.settings.channels.dynamic.like_comments = enabled,
            _ => {}
        }
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // The shared scroll area otherwise keeps the previous page's offset.
        if page != self.page {
            self.page = page;
            self.page_scroll.set_offset(gpui::Point::default());
            self.notice = None;
            self.history_subscription = None;
            if page == Page::History && self.licensed {
                self.subscribe_to_history(window, cx);
            }
        }
        cx.notify();
    }

    fn activate_license(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let key = self.license_input.read(cx).committed().to_string();
        match platform::activate_license(&key) {
            Ok(()) => {
                self.licensed = true;
                self.notice = Some(("Plus 已激活".into(), false));
            }
            Err(error) => self.notice = Some((error, true)),
        }
        cx.notify();
    }

    fn toggle_autostart(&mut self, enabled: bool, _: &mut Window, cx: &mut Context<Self>) {
        match platform::set_autostart(enabled) {
            Ok(()) => {
                self.autostart = enabled;
                self.notice = Some((
                    if enabled {
                        "已开启开机自启".into()
                    } else {
                        "已关闭开机自启".into()
                    },
                    false,
                ));
            }
            Err(error) => self.notice = Some((format!("设置开机自启失败：{error}"), true)),
        }
        cx.notify();
    }

    fn complete_auth(&mut self, session: AuthSession) {
        match auth::save_session(&session) {
            Ok(()) => {
                self.licensed = platform::is_licensed() || session.tier == "plus";
                self.auth = Some(session);
                self.otp_sent = false;
                self.page = Self::landing_page(true, self.licensed, &self.accounts);
                self.notice = None;
            }
            Err(error) => {
                self.notice = Some((format!("保存登录会话失败：{error}"), true));
            }
        }
    }

    fn sign_in_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.email_input.read(cx).committed().to_string();
        let password = self.password_input.read(cx).committed().to_string();
        self.spawn_backend(
            auth::sign_in_password(email, password),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(session) => this.complete_auth(session),
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn send_otp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.email_input.read(cx).committed().to_string();
        self.spawn_backend(
            auth::send_otp(email),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(()) => {
                    this.otp_sent = true;
                    this.notice = Some(("验证码已发送，请检查邮箱".into(), false));
                }
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn verify_otp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.email_input.read(cx).committed().to_string();
        let token = self.otp_input.read(cx).committed().to_string();
        self.spawn_backend(
            auth::verify_otp(email, token),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(session) => this.complete_auth(session),
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn sign_out(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        match auth::clear_session() {
            Ok(()) => {
                self.backend_generation = self.backend_generation.wrapping_add(1);
                self.busy = false;
                self.auth = None;
                self.licensed = platform::is_licensed();
                self.page = Page::Auth;
                self.otp_sent = false;
                self.use_otp = false;
                self.notice = None;
                self.history_subscription = None;
                self.history.clear();
                self.qr_image = None;
                self.qr_status = "使用哔哩哔哩客户端扫码登录。".into();
            }
            Err(error) => self.notice = Some((format!("退出登录失败：{error}"), true)),
        }
        cx.notify();
    }

    fn spawn_backend<T, Fut, F>(
        &mut self,
        future: Fut,
        window: &mut Window,
        cx: &mut Context<Self>,
        callback: F,
    ) where
        T: Send + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
        F: FnOnce(&mut Self, Result<T, String>, &mut Window, &mut Context<Self>) + 'static,
    {
        let generation = self.backend_generation;
        self.busy = true;
        self.notice = None;
        cx.notify();

        let (sender, receiver) = async_channel::bounded(1);
        runtime().spawn(async move {
            let result = future.await;
            let _ = sender.send(result).await;
        });

        cx.spawn_in(window, async move |this, window| {
            let result = receiver
                .recv()
                .await
                .unwrap_or_else(|_| Err("后台任务意外终止".into()));
            let _ = this.update_in(window, move |this, window, cx| {
                if this.backend_generation != generation {
                    return;
                }
                this.busy = false;
                callback(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn subscribe_to_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = auto_reply::get_global_state();
        let mut changes = state.subscribe_to_history();
        self.history_subscription = Some(cx.spawn_in(window, async move |this, window| loop {
            changes.borrow_and_update();
            let history = state.reply_history().await;
            if this
                .update_in(window, move |this, _, cx| {
                    this.history = history;
                    cx.notify();
                })
                .is_err()
                || changes.changed().await.is_err()
            {
                break;
            }
        }));
    }

    fn start_qr_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.qr_image = None;
        self.qr_status = "正在生成二维码".into();
        self.spawn_backend(
            bilibili::get_qr_code(),
            window,
            cx,
            |this, result, window, cx| match result {
                Ok(response) => match Self::decode_png(&response.qrcode) {
                    Ok(image) => {
                        this.qr_image = Some(image);
                        this.qr_status = "等待扫码".into();
                        this.poll_qr_login(window, cx);
                    }
                    Err(error) => this.qr_status = error,
                },
                Err(error) => this.qr_status = error,
            },
        );
    }

    fn poll_qr_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_backend(
            async {
                for _ in 0..90 {
                    let status = bilibili::check_login_status().await?;
                    match status.status.as_str() {
                        "success" => return storage::get_accounts().await,
                        "expired" => return Err("二维码已过期，请重新生成".into()),
                        _ => tokio::time::sleep(Duration::from_secs(2)).await,
                    }
                }
                Err("扫码等待超时，请重新生成二维码".into())
            },
            window,
            cx,
            |this, result, window, cx| match result {
                Ok(accounts) => {
                    this.accounts = accounts;
                    this.qr_image = None;
                    this.qr_status = "使用哔哩哔哩客户端扫码登录。".into();
                    if this.page == Page::Login {
                        this.navigate(Page::Accounts, window, cx);
                    }
                    this.notice = Some(("哔哩哔哩账号已添加".into(), false));
                }
                Err(error) => {
                    this.qr_image = None;
                    this.qr_status = error;
                }
            },
        );
    }

    fn decode_png(encoded: &str) -> Result<Arc<Image>, String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| format!("二维码解码失败：{error}"))?;
        Ok(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
    }

    fn upload_cloud(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.auth.clone() else {
            self.notice = Some(("请先登录应用账号".into(), true));
            cx.notify();
            return;
        };
        self.spawn_backend(
            cloud::upload_all(session),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(message) => this.notice = Some((message, false)),
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn replace_settings(
        &mut self,
        mut settings: AutoReplySettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.interval_input.update(cx, |input, cx| {
            input.set_text(settings.interval.to_string(), cx)
        });
        let messages = [
            settings.channels.comment.reply.message.clone(),
            settings.channels.dynamic.reply.message.clone(),
            settings.channels.direct_message.message.clone(),
            settings.channels.follow.message.clone(),
        ];
        for (input, message) in self.channel_messages.iter().zip(messages) {
            input.update(cx, |input, cx| input.set_text(message, cx));
        }
        self.tracked_editors = settings
            .tracked_videos
            .iter()
            .map(|video| TrackedVideoEditor::new(video, window, cx))
            .collect();
        settings.history.clear();
        self.settings = settings;
    }

    fn download_cloud(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.auth.clone() else {
            self.notice = Some(("请先登录应用账号".into(), true));
            cx.notify();
            return;
        };
        self.spawn_backend(
            cloud::download_all(session),
            window,
            cx,
            |this, result, window, cx| match result {
                Ok(download) => {
                    this.accounts = download.accounts;
                    if let Some(settings) = download.settings {
                        this.replace_settings(settings, window, cx);
                    }
                    this.notice = Some((
                        if download.downloaded_count == 0 {
                            "云端暂无可同步数据".into()
                        } else {
                            format!("已从云端同步 {} 项数据", download.downloaded_count)
                        },
                        false,
                    ));
                }
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn activate_account(&mut self, uid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_backend(
            async move {
                storage::activate_account(uid).await?;
                storage::get_accounts().await
            },
            window,
            cx,
            |this, result, _, _| match result {
                Ok(accounts) => {
                    this.accounts = accounts;
                    this.notice = Some(("已切换当前账号".into(), false));
                }
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn delete_account(&mut self, uid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_backend(
            async move {
                storage::delete_account(uid).await?;
                storage::get_accounts().await
            },
            window,
            cx,
            |this, result, _, _| match result {
                Ok(accounts) => {
                    this.accounts = accounts;
                    this.notice = Some(("账号已删除".into(), false));
                }
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn collect_settings(&mut self, cx: &App) {
        let interval = self
            .interval_input
            .read(cx)
            .committed()
            .parse::<u64>()
            .unwrap_or(60)
            .clamp(1, 3600);
        self.settings.interval = interval;
        self.settings.channels.comment.reply.message =
            self.channel_messages[0].read(cx).committed().to_string();
        self.settings.channels.dynamic.reply.message =
            self.channel_messages[1].read(cx).committed().to_string();
        self.settings.channels.direct_message.message =
            self.channel_messages[2].read(cx).committed().to_string();
        self.settings.channels.follow.message =
            self.channel_messages[3].read(cx).committed().to_string();

        for (video, editor) in self
            .settings
            .tracked_videos
            .iter_mut()
            .zip(self.tracked_editors.iter())
        {
            video.bvid = editor.bvid.read(cx).committed().to_string();
            video.reply.message = editor.message.read(cx).committed().to_string();
        }
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.collect_settings(cx);
        let settings = self.settings.clone();
        self.spawn_backend(
            auto_reply::get_global_state().save_preferences(settings),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(()) => this.notice = Some(("自动回复设置已保存".into(), false)),
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn manual_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.collect_settings(cx);
        let settings = self.settings.clone();
        let source = self.current_source();
        self.spawn_backend(
            async move {
                auto_reply::get_global_state()
                    .save_preferences(settings)
                    .await?;
                match source {
                    MsgSource::Comment => auto_reply::manual_reply_comments().await,
                    MsgSource::Dynamic => auto_reply::manual_reply_dynamic_comments().await,
                    _ => Err("仅评论渠道支持立即处理".into()),
                }
            },
            window,
            cx,
            |this, result, _, _| match result {
                Ok(message) => this.notice = Some((message, false)),
                Err(error) => this.notice = Some((error, true)),
            },
        );
    }

    fn add_tracked_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let video = TrackedVideoSettings::default();
        self.tracked_editors
            .push(TrackedVideoEditor::new(&video, window, cx));
        self.settings.tracked_videos.push(video);
        cx.notify();
    }

    fn remove_tracked_video(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        if index < self.settings.tracked_videos.len() {
            self.settings.tracked_videos.remove(index);
            self.tracked_editors.remove(index);
            cx.notify();
        }
    }

    fn nav_item(
        &self,
        page: Page,
        text: &'static str,
        icon: IconName,
        cx: &mut Context<Self>,
    ) -> NavItem {
        let active = self.page == page
            || matches!(
                (page, self.page),
                (Page::Accounts, Page::Login) | (Page::Settings, Page::Sponsor)
            );
        let navigate = cx.listener(move |this, _, window, cx| this.navigate(page, window, cx));
        NavItem::new(text, icon, text)
            .active(active)
            .on_click(move |window, cx| navigate(&(), window, cx))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors.clone();
        v_flex()
            .w(px(180.))
            .flex_shrink_0()
            .p_3()
            .gap_1()
            .bg(colors.sunken)
            .border_r_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_4()
                    .mb_3()
                    .child(brand_mark(cx).size_8())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("BiliAssist")),
            )
            .child(self.nav_item(Page::Accounts, "账号", IconName::Users, cx))
            .child(self.nav_item(Page::AutoReply, "自动回复", IconName::Bot, cx))
            .child(self.nav_item(Page::History, "回复记录", IconName::History, cx))
            .child(div().flex_1())
            .child(self.nav_item(Page::Settings, "设置", IconName::Settings, cx))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors.clone();
        let actions = match self.page {
            Page::Accounts => Some(
                Button::new("add-account", "扫码添加")
                    .primary()
                    .icon(IconName::Plus)
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.navigate(Page::Login, window, cx)),
                    )
                    .into_any_element(),
            ),
            Page::Login | Page::Sponsor => {
                let parent = if self.page == Page::Login {
                    Page::Accounts
                } else {
                    Page::Settings
                };
                Some(
                    Button::new("back", "返回")
                        .variant(ButtonVariant::Ghost)
                        .icon(IconName::ArrowLeft)
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.navigate(parent, window, cx)
                            }),
                        )
                        .into_any_element(),
                )
            }
            Page::AutoReply if self.licensed => Some(self.render_reply_actions(cx)),
            _ => None,
        };
        h_flex()
            .min_h(px(64.))
            .flex_shrink_0()
            .px_6()
            .gap_3()
            .justify_between()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.page.title()),
            )
            .children(actions)
    }

    fn render_notice(&self) -> Option<Alert> {
        let (message, is_error) = self.notice.as_ref()?;
        let severity = if *is_error {
            Severity::Danger
        } else {
            Severity::Success
        };
        Some(Alert::new("notice-message", severity, message.clone()))
    }

    fn render_activation(&self, cx: &mut Context<Self>) -> AnyElement {
        card(cx)
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("激活 Plus"))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().colors.fg_muted)
                    .child("输入激活码以使用自动回复和自动点赞。"),
            )
            .child(
                h_flex()
                    .max_w(px(420.))
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&self.license_input)),
                    )
                    .child(Button::new("activate-license", "激活").primary().on_click(
                        cx.listener(|this, _, window, cx| this.activate_license(window, cx)),
                    )),
            )
            .into_any_element()
    }

    fn render_activation_link(&self, cx: &mut Context<Self>) -> AnyElement {
        card(cx)
            .gap_3()
            .items_start()
            .child("激活 Plus 后可查看回复记录。")
            .child(
                Button::new("open-activation", "前往激活")
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(Page::AutoReply, window, cx)
                    })),
            )
            .into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let autostart =
            cx.listener(|this, enabled, window, cx| this.toggle_autostart(*enabled, window, cx));
        v_flex()
            .gap_4()
            .child(
                card(cx).gap_3().child(
                    h_flex().justify_between().child("开机自启").child(
                        Switch::new("autostart", self.autostart)
                            .name("开机自启")
                            .on_change(move |enabled, window, cx| autostart(&enabled, window, cx)),
                    ),
                ),
            )
            .child(
                card(cx)
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("云同步"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.fg_muted)
                            .child("上传或恢复账号与回复设置。下载会覆盖本地回复设置。"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("upload-cloud", "上传云端")
                                    .variant(ButtonVariant::Outline)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.upload_cloud(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("download-cloud", "从云端恢复")
                                    .variant(ButtonVariant::Outline)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.download_cloud(window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                card(cx).child(
                    h_flex()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap_1()
                                .child("BiliAssist 登录")
                                .children(self.auth.as_ref().map(|session| {
                                    div()
                                        .text_sm()
                                        .text_color(colors.fg_muted)
                                        .text_ellipsis()
                                        .child(session.email.clone())
                                })),
                        )
                        .child(
                            Button::new("sign-out", "退出登录")
                                .variant(ButtonVariant::Outline)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.sign_out(window, cx)),
                                ),
                        ),
                ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.fg_muted)
                            .child(concat!("BiliAssist v", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        Button::new("support-project", "支持项目")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.navigate(Page::Sponsor, window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_sponsor(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        static SPONSOR_IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../docs/sponsor-qr.png").to_vec(),
            ))
        });
        card(cx)
            .max_w(px(560.))
            .mx_auto()
            .items_center()
            .gap_5()
            .p_7()
            .child(
                div()
                    .flex_shrink_0()
                    .p_3()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(cx.theme().radius(Radius::Lg))
                    .child(img(SPONSOR_IMAGE.clone()).w(px(256.))),
            )
            .child(
                Button::new("open-project", "查看项目")
                    .variant(ButtonVariant::Outline)
                    .icon(IconName::Code)
                    .on_click(|_, _, cx| {
                        cx.open_url("https://github.com/YMRwithNoworry/biliassist")
                    }),
            )
            .into_any_element()
    }

    fn render_page(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            Page::Auth => unreachable!("authentication is rendered separately"),
            Page::Login => self.render_login(cx),
            Page::Accounts => self.render_accounts(cx),
            Page::AutoReply if !self.licensed => self.render_activation(cx),
            Page::AutoReply => self.render_auto_reply(cx),
            Page::History if !self.licensed => self.render_activation_link(cx),
            Page::History => self.render_history(cx),
            Page::Settings => self.render_settings(cx),
            Page::Sponsor => self.render_sponsor(cx),
        }
    }
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let content = if self.auth.is_none() {
            h_flex()
                .size_full()
                .justify_center()
                .bg(colors.sunken)
                .p_6()
                .child(self.render_auth(cx))
        } else {
            h_flex()
                .size_full()
                .items_stretch()
                .child(self.render_sidebar(cx))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(self.render_header(cx))
                        .when_some(self.render_notice(), |page, notice| {
                            page.child(
                                div()
                                    .w_full()
                                    .max_w(px(960.))
                                    .mx_auto()
                                    .px_6()
                                    .pt_4()
                                    .child(notice),
                            )
                        })
                        .child(
                            ScrollArea::new("main-content")
                                .vertical()
                                .track_scroll(&self.page_scroll)
                                .flex_1()
                                .min_h_0()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(960.))
                                        .mx_auto()
                                        .p_6()
                                        .child(self.render_page(cx)),
                                ),
                        ),
                )
        };

        FocusScope::new(&self.focus_handle)
            .root()
            .size_full()
            .bg(colors.bg)
            .text_color(colors.fg)
            .font_family(cx.theme().font_family.clone())
            .child(content)
    }
}
