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
    buttons::{Button, ButtonVariant, IconButton},
    data_display::{Badge, Tone},
    feedback::Alert,
    forms::{Choice, Input, PasswordInput, Switch, TextInput},
    layout::ScrollArea,
    motion::{self, Entrance, Spinner, Transition},
    navigation::{NavItem, Tabs},
    primitives::{FocusScope, Icon, IconName, Severity},
    theme::{ActiveTheme, ControlSize, Elevation, IconSize, Radius},
};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, linear_color_stop, linear_gradient, px, AnyElement, App, AppContext, Context, Div,
    Entity, FocusHandle, Focusable, FontWeight, Image, ImageFormat, IntoElement, ParentElement,
    Render, ScrollHandle, Styled, Window,
};
use std::future::Future;
use std::sync::Arc;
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
    Dashboard,
    Login,
    Accounts,
    AutoReply,
    Sponsor,
}

fn recent_reply_history(history: &[ReplyHistory], source: MsgSource) -> Vec<&ReplyHistory> {
    history
        .iter()
        .filter(|item| item.source == source)
        .take(20)
        .collect()
}
impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Auth => "账号登录",
            Self::Dashboard => "概览",
            Self::Login => "扫码登录",
            Self::Accounts => "账号管理",
            Self::AutoReply => "自动回复",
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
    pub fn new(bootstrap: Bootstrap, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
                    .multi_line(4, 7)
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

        let view = Self {
            focus_handle: cx.focus_handle(),
            page_scroll: ScrollHandle::new(),
            page: if bootstrap.auth.is_some() {
                Page::Dashboard
            } else {
                Page::Auth
            },
            accounts: bootstrap.accounts,
            settings: bootstrap.settings,
            licensed: bootstrap.licensed,
            autostart: bootstrap.autostart,
            auth: bootstrap.auth,
            otp_sent: false,
            active_channel: 0,
            busy: false,
            backend_generation: 0,
            notice: None,
            qr_image: None,
            qr_status: "点击生成二维码后使用哔哩哔哩客户端扫码".into(),
            license_input,
            email_input,
            password_input,
            otp_input,
            interval_input,
            channel_messages,
            tracked_editors,
        };
        view.start_history_refresh(window, cx);
        view
    }

    fn source_for_index(index: usize) -> MsgSource {
        match index {
            0 => MsgSource::Comment,
            1 => MsgSource::Dynamic,
            2 => MsgSource::DirectMessage,
            _ => MsgSource::Follow,
        }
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

    fn navigate(&mut self, page: Page, _: &mut Window, cx: &mut Context<Self>) {
        let previous_page = self.page;
        if page == Page::AutoReply && !self.licensed {
            self.notice = Some(("自动回复需要先激活 Plus".into(), true));
            self.page = Page::Dashboard;
        } else {
            self.page = page;
            self.notice = None;
        }
        if previous_page != self.page {
            self.page_scroll.set_offset(gpui::Point::default());
        }
        cx.notify();
    }

    fn activate_license(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let key = self.license_input.read(cx).committed().to_string();
        match platform::activate_license(&key) {
            Ok(()) => {
                self.licensed = true;
                self.notice = Some(("Plus 已激活，自动回复功能已解锁".into(), false));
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
                self.page = Page::Dashboard;
                self.notice = Some(("登录成功".into(), false));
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
                self.notice = None;
                self.qr_image = None;
                self.qr_status = "点击生成二维码后使用哔哩哔哩客户端扫码".into();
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

    fn start_history_refresh(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::bounded(1);
        runtime().spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if sender.send(auto_reply::get_settings().await).await.is_err() {
                    break;
                }
            }
        });

        cx.spawn_in(window, async move |this, window| {
            while let Ok(result) = receiver.recv().await {
                let Ok(settings) = result else {
                    continue;
                };
                if this
                    .update_in(window, move |this, _, cx| {
                        if this.settings.history != settings.history {
                            this.settings.history = settings.history;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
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
                    Err(error) => {
                        this.qr_status = error.clone();
                        this.notice = Some((error, true));
                    }
                },
                Err(error) => {
                    this.qr_status = "二维码生成失败".into();
                    this.notice = Some((error, true));
                }
            },
        );
    }

    fn poll_qr_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_backend(
            async {
                for _ in 0..90 {
                    let status = bilibili::check_login_status().await?;
                    match status.status.as_str() {
                        "success" => return Ok(status),
                        "expired" => return Err("二维码已过期，请重新生成".into()),
                        _ => tokio::time::sleep(Duration::from_secs(2)).await,
                    }
                }
                Err("扫码等待超时，请重新生成二维码".into())
            },
            window,
            cx,
            |this, result, _, _| match result {
                Ok(_) => {
                    this.accounts = runtime()
                        .block_on(storage::get_accounts())
                        .unwrap_or_default();
                    this.qr_status = "登录成功，账号已保存".into();
                    this.notice = Some(("哔哩哔哩账号登录成功".into(), false));
                }
                Err(error) => {
                    this.qr_status = error.clone();
                    this.notice = Some((error, true));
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

    fn refresh_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_backend(
            storage::get_accounts(),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(accounts) => {
                    this.accounts = accounts;
                    this.notice = Some(("账号列表已刷新".into(), false));
                }
                Err(error) => this.notice = Some((error, true)),
            },
        );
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
        settings: AutoReplySettings,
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
            auto_reply::save_settings(settings),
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
                auto_reply::save_settings(settings).await?;
                match source {
                    MsgSource::Comment => auto_reply::manual_reply_comments().await,
                    MsgSource::Dynamic => auto_reply::manual_reply_dynamic_comments().await,
                    _ => Err("仅评论渠道支持立即处理".into()),
                }
            },
            window,
            cx,
            |this, result, _, _| match result {
                Ok(message) => {
                    this.notice = Some((message, false));
                    this.settings = runtime()
                        .block_on(auto_reply::get_settings())
                        .unwrap_or_else(|_| this.settings.clone());
                }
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

    fn render_auth(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        h_flex()
            .w_full()
            .max_w(px(920.))
            .items_stretch()
            .gap_6()
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .justify_between()
                    .p_8()
                    .gap_12()
                    .rounded(cx.theme().radius(Radius::Lg))
                    .border_1()
                    .border_color(theme.border)
                    .bg(linear_gradient(
                        145.,
                        linear_color_stop(theme.overlay, 0.),
                        linear_color_stop(theme.bg, 1.),
                    ))
                    .child(brand_mark(cx))
                    .child(
                        v_flex()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(px(40.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("BiliAssist"),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .text_color(theme.fg_muted)
                                    .child("哔哩哔哩账号与自动回复管理"),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_3()
                            .text_sm()
                            .text_color(theme.fg_muted)
                            .children(
                                [
                                    (IconName::Users, "扫码添加和切换账号"),
                                    (IconName::Bot, "管理评论、私信和关注回复"),
                                ]
                                .map(|(icon, text)| {
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Icon::new(icon).size(IconSize::Sm).color(theme.accent),
                                        )
                                        .child(text)
                                }),
                            ),
                    ),
            )
            .child(
                card(cx)
                    .w(px(390.))
                    .flex_shrink_0()
                    .gap_4()
                    .p_6()
                    .shadow(cx.theme().elevation(Elevation::Raised))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("登录 BiliAssist"),
                            )
                            .when(self.busy, |row| {
                                row.child(Spinner::new("auth-working").size(IconSize::Sm))
                            }),
                    )
                    .child(self.render_notice())
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("邮箱地址"),
                            )
                            .child(Input::new(&self.email_input)),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("密码"),
                            )
                            .child(PasswordInput::new(&self.password_input)),
                    )
                    .child(
                        Button::new("password-sign-in", "密码登录")
                            .primary()
                            .full_width()
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.sign_in_password(window, cx)
                                }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(div().h_px().flex_1().bg(theme.border))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.fg_muted)
                                    .child("邮件验证码"),
                            )
                            .child(div().h_px().flex_1().bg(theme.border)),
                    )
                    .when(!self.otp_sent, |form| {
                        form.child(
                            Button::new("send-otp", "发送验证码")
                                .variant(ButtonVariant::Outline)
                                .full_width()
                                .icon(IconName::Inbox)
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.send_otp(window, cx)),
                                ),
                        )
                    })
                    .when(self.otp_sent, |form| {
                        form.child(
                            v_flex().gap_3().child(Input::new(&self.otp_input)).child(
                                h_flex()
                                    .w_full()
                                    .gap_3()
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Button::new("verify-otp", "验证并登录")
                                                .primary()
                                                .full_width()
                                                .disabled(self.busy)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.verify_otp(window, cx)
                                                })),
                                        ),
                                    )
                                    .child(
                                        Button::new("resend-otp", "重新发送")
                                            .variant(ButtonVariant::Outline)
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send_otp(window, cx)
                                            })),
                                    ),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        let items = [
            (Page::Dashboard, "概览", IconName::LayoutDashboard),
            (Page::Login, "扫码登录", IconName::LogIn),
            (Page::Accounts, "账号管理", IconName::Users),
            (Page::AutoReply, "自动回复", IconName::Bot),
            (Page::Sponsor, "支持项目", IconName::Heart),
        ];
        let auth_email = self
            .auth
            .as_ref()
            .map(|session| session.email.clone())
            .unwrap_or_default();

        v_flex()
            .w(px(218.))
            .flex_shrink_0()
            .h_full()
            .p_4()
            .gap_2()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sunken)
            .child(
                h_flex().gap_3().px_2().py_3().child(brand_mark(cx)).child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("BiliAssist"),
                ),
            )
            .child(div().h_3())
            .children(items.into_iter().map(|(page, label, icon)| {
                let active = self.page == page;
                NavItem::new(format!("nav-{label}"), icon, label)
                    .active(active)
                    .on_click({
                        let listener = cx.listener(move |this, _, window, cx| {
                            this.navigate(page, window, cx);
                        });
                        move |window, cx| listener(&(), window, cx)
                    })
            }))
            .child(div().flex_1())
            .child(
                h_flex()
                    .min_w_0()
                    .justify_between()
                    .px_2()
                    .py_2()
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_ellipsis()
                                    .child(auth_email),
                            )
                            .child(div().text_xs().text_color(theme.fg_muted).child(format!(
                                "{} · v{}",
                                if self.licensed { "Plus" } else { "Basic" },
                                env!("CARGO_PKG_VERSION")
                            ))),
                    )
                    .child(
                        IconButton::new("sign-out", IconName::LogOut)
                            .variant(ButtonVariant::Ghost)
                            .tooltip("退出登录")
                            .on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        let active = self.accounts.iter().find(|account| account.active);
        h_flex()
            .w_full()
            .min_w_0()
            .min_h(px(84.))
            .flex_shrink_0()
            .px_7()
            .gap_5()
            .justify_between()
            .bg(theme.bg)
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.page.title()),
                    )
                    .child(div().min_w_0().text_sm().text_color(theme.fg_muted).child(
                        match self.page {
                            Page::Auth => "登录后使用本地账号管理功能",
                            Page::Dashboard => "查看运行状态和常用入口",
                            Page::Login => "使用哔哩哔哩客户端扫码添加账号",
                            Page::Accounts => "切换或移除本地加密保存的账号",
                            Page::AutoReply => "配置评论、动态、私信和关注回复",
                            Page::Sponsor => "支持项目持续维护",
                        },
                    )),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        div()
                            .size_8()
                            .rounded_full()
                            .bg(theme.surface)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::User).size(IconSize::Sm)),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .max_w_64()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_ellipsis()
                                    .child(
                                        active
                                            .map(|account| account.name.clone())
                                            .unwrap_or_else(|| "未登录".into()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.fg_muted)
                                    .text_ellipsis()
                                    .child(
                                        active
                                            .map(|account| account.uid.clone())
                                            .unwrap_or_else(|| "添加账号后启用自动回复".into()),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_notice(&self) -> Transition {
        let notice = Transition::new("notice", self.notice.is_some()).entrance(Entrance::Rise);
        let Some((message, is_error)) = &self.notice else {
            return notice;
        };
        let severity = if *is_error {
            Severity::Danger
        } else {
            Severity::Success
        };
        notice.child(Alert::new("notice-message", severity, message.clone()))
    }

    fn metric(icon: IconName, label: &str, value: String, detail: String, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        card(cx)
            .min_w_0()
            .flex_1()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .text_sm()
                    .text_color(colors.fg_muted)
                    .child(Icon::new(icon).size(IconSize::Sm).color(colors.accent))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_ellipsis()
                    .child(value),
            )
            .child(div().text_xs().text_color(colors.fg_muted).child(detail))
    }

    fn render_dashboard(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        let active = self.accounts.iter().find(|account| account.active);
        let enabled_channels = self.settings.enabled_sources().len();

        v_flex()
            .w_full()
            .gap_6()
            .child(
                h_flex().w_full().gap_4().children([
                    Self::metric(
                        IconName::User,
                        "当前账号",
                        active
                            .map(|account| account.name.clone())
                            .unwrap_or_else(|| "未登录".into()),
                        format!("共 {} 个本地账号", self.accounts.len()),
                        cx,
                    ),
                    Self::metric(
                        IconName::Activity,
                        "自动回复",
                        if self.settings.enabled {
                            "运行中".into()
                        } else {
                            "已暂停".into()
                        },
                        format!("{} 个渠道已启用", enabled_channels),
                        cx,
                    ),
                    Self::metric(
                        IconName::History,
                        "回复记录",
                        self.settings.history.len().to_string(),
                        "本地保存的最近回复".into(),
                        cx,
                    ),
                ]),
            )
            .child(
                card(cx)
                    .w_full()
                    .gap_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::MEDIUM)
                            .child("运行设置"),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_5()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(div().font_weight(FontWeight::MEDIUM).child("开机自启"))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.fg_muted)
                                            .child("系统登录后自动启动并运行评论检查"),
                                    ),
                            )
                            .child(
                                Switch::new("dashboard-autostart", self.autostart)
                                    .name("开机自启")
                                    .on_change({
                                        let listener = cx.listener(|this, checked, window, cx| {
                                            this.toggle_autostart(*checked, window, cx)
                                        });
                                        move |checked, window, cx| listener(&checked, window, cx)
                                    }),
                            ),
                    ),
            )
            .when(!self.licensed, |view| {
                view.child(
                    card(cx)
                        .w_full()
                        .gap_3()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::MEDIUM)
                                .child("激活 Plus"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.fg_muted)
                                .child("激活后可使用自动回复和自动点赞"),
                        )
                        .child(
                            h_flex()
                                .max_w_128()
                                .gap_3()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .child(Input::new(&self.license_input)),
                                )
                                .child(Button::new("activate-license", "激活").primary().on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.activate_license(window, cx)
                                    }),
                                )),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_login(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let generating = self.qr_status == "正在生成二维码";
        let has_image = self.qr_image.is_some();

        card(cx)
            .max_w(px(560.))
            .mx_auto()
            .items_center()
            .gap_5()
            .p_7()
            .child(
                h_flex()
                    .size(px(256.))
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.border)
                    .bg(if has_image {
                        colors.paper
                    } else {
                        colors.sunken
                    })
                    .justify_center()
                    .child(
                        Transition::new("qr-reveal", has_image)
                            .children(self.qr_image.clone().map(|image| img(image).size(px(232.)))),
                    )
                    .when(!has_image, |frame| {
                        frame.child(
                            v_flex()
                                .items_center()
                                .gap_3()
                                .text_color(colors.fg_muted)
                                .child(
                                    Icon::new(IconName::LogIn)
                                        .color(colors.accent)
                                        .size(IconSize::Lg),
                                )
                                .child(div().text_sm().child("二维码将在此显示")),
                        )
                    }),
            )
            .child(
                div()
                    .text_center()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.qr_status.clone()),
            )
            .child(
                Button::new(
                    "generate-qrcode",
                    if has_image {
                        "重新生成"
                    } else {
                        "生成二维码"
                    },
                )
                .primary()
                .size(ControlSize::Lg)
                .icon(if has_image {
                    IconName::RefreshCw
                } else {
                    IconName::LogIn
                })
                .loading(generating)
                .disabled(self.busy && !generating)
                .on_click(cx.listener(|this, _, window, cx| this.start_qr_login(window, cx))),
            )
            .into_any_element()
    }

    fn render_accounts(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        v_flex()
            .w_full()
            .gap_4()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_sm()
                            .text_color(theme.fg_muted)
                            .child(format!("本机加密保存 {} 个账号", self.accounts.len())),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("upload-cloud", "上传云端")
                                    .variant(ButtonVariant::Outline)
                                    .icon(IconName::ArrowUp)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.upload_cloud(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("download-cloud", "下载云端")
                                    .variant(ButtonVariant::Outline)
                                    .icon(IconName::ArrowDown)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.download_cloud(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("refresh-accounts", "刷新")
                                    .variant(ButtonVariant::Outline)
                                    .icon(IconName::RefreshCw)
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_accounts(window, cx)
                                    })),
                            ),
                    ),
            )
            .when(self.accounts.is_empty(), |view| {
                view.child(
                    card(cx)
                        .items_center()
                        .gap_3()
                        .py_12()
                        .text_color(theme.fg_muted)
                        .child(Icon::new(IconName::Users).size(IconSize::Lg))
                        .child("本机还没有哔哩哔哩账号")
                        .child(
                            Button::new("empty-add-account", "扫码添加")
                                .primary()
                                .icon(IconName::Plus)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.navigate(Page::Login, window, cx);
                                })),
                        ),
                )
            })
            .children(self.accounts.iter().enumerate().map(|(index, account)| {
                let uid_activate = account.uid.clone();
                let uid_delete = account.uid.clone();
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_4()
                    .p_4()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(if account.active {
                        theme.accent.opacity(0.55)
                    } else {
                        theme.border
                    })
                    .rounded(cx.theme().radius(Radius::Lg))
                    .child(
                        div()
                            .size_10()
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(theme.surface)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::User)),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_ellipsis()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(account.name.clone()),
                                    )
                                    .when(account.active, |row| {
                                        row.child(Badge::new("当前").tone(Tone::Success).dot())
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(theme.fg_muted)
                                    .text_ellipsis()
                                    .child(format!(
                                        "UID {} · 添加于 {}",
                                        account.uid, account.created_at
                                    )),
                            ),
                    )
                    .when(!account.active, |row| {
                        row.child(
                            Button::new(("activate-account", index), "设为当前")
                                .variant(ButtonVariant::Outline)
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.activate_account(uid_activate.clone(), window, cx)
                                })),
                        )
                    })
                    .child(
                        IconButton::new(("delete-account", index), IconName::Trash2)
                            .variant(ButtonVariant::Ghost)
                            .tooltip("删除账号")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.delete_account(uid_delete.clone(), window, cx)
                            })),
                    )
            }))
            .into_any_element()
    }

    fn render_reply_policy(&self, cx: &mut Context<Self>) -> AnyElement {
        let policy = self.settings.channel(self.current_source()).reply_policy;
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("policy-per-message", "每条消息")
                    .when(policy == ReplyPolicy::PerMessage, |button| button.primary())
                    .when(policy != ReplyPolicy::PerMessage, |button| {
                        button.variant(ButtonVariant::Outline)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.current_channel_mut().reply_policy = ReplyPolicy::PerMessage;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("policy-once-user", "每个用户一次")
                    .when(policy == ReplyPolicy::OncePerUser, |button| {
                        button.primary()
                    })
                    .when(policy != ReplyPolicy::OncePerUser, |button| {
                        button.variant(ButtonVariant::Outline)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.current_channel_mut().reply_policy = ReplyPolicy::OncePerUser;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_tracked_videos(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        v_flex()
            .w_full()
            .gap_4()
            .pt_5()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .gap_4()
                    .justify_between()
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child("指定视频"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.fg_muted)
                                    .child("填写 BV 号后使用独立回复内容处理该视频评论"),
                            ),
                    )
                    .child(
                        Button::new("add-tracked-video", "添加视频")
                            .variant(ButtonVariant::Outline)
                            .icon(IconName::Plus)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_tracked_video(window, cx)
                            })),
                    ),
            )
            .when(self.tracked_editors.is_empty(), |view| {
                view.child(
                    div()
                        .w_full()
                        .py_6()
                        .text_center()
                        .text_sm()
                        .text_color(theme.fg_muted)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(cx.theme().radius(Radius::Lg))
                        .child("尚未添加指定视频"),
                )
            })
            .children(
                self.tracked_editors
                    .iter()
                    .enumerate()
                    .map(|(index, editor)| {
                        let video = &self.settings.tracked_videos[index];
                        v_flex()
                            .w_full()
                            .gap_3()
                            .py_4()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(format!("视频 {}", index + 1)),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_3()
                                            .child(
                                                Switch::new(
                                                    ("tracked-enabled", index),
                                                    video.reply.enabled,
                                                )
                                                .name("启用视频单独回复")
                                                .on_change({
                                                    let listener =
                                                        cx.listener(move |this, checked, _, cx| {
                                                            if let Some(video) = this
                                                                .settings
                                                                .tracked_videos
                                                                .get_mut(index)
                                                            {
                                                                video.reply.enabled = *checked;
                                                            }
                                                            cx.notify();
                                                        });
                                                    move |checked, window, cx| {
                                                        listener(&checked, window, cx)
                                                    }
                                                }),
                                            )
                                            .child(
                                                IconButton::new(
                                                    ("remove-tracked", index),
                                                    IconName::Trash2,
                                                )
                                                .variant(ButtonVariant::Ghost)
                                                .tooltip("删除指定视频")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.remove_tracked_video(index, window, cx)
                                                    },
                                                )),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .flex_wrap()
                                    .gap_4()
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .flex_1()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child("BV 号"),
                                            )
                                            .child(Input::new(&editor.bvid)),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .flex_1()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child("回复策略"),
                                            )
                                            .child(
                                                h_flex()
                                                    .flex_wrap()
                                                    .gap_2()
                                                    .child(
                                                        Button::new(
                                                            ("tracked-policy-message", index),
                                                            "每条消息",
                                                        )
                                                        .when(
                                                            video.reply.reply_policy
                                                                == ReplyPolicy::PerMessage,
                                                            |button| button.primary(),
                                                        )
                                                        .when(
                                                            video.reply.reply_policy
                                                                != ReplyPolicy::PerMessage,
                                                            |button| {
                                                                button
                                                                    .variant(ButtonVariant::Outline)
                                                            },
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if let Some(video) = this
                                                                    .settings
                                                                    .tracked_videos
                                                                    .get_mut(index)
                                                                {
                                                                    video.reply.reply_policy =
                                                                        ReplyPolicy::PerMessage;
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                    .child(
                                                        Button::new(
                                                            ("tracked-policy-user", index),
                                                            "每用户一次",
                                                        )
                                                        .when(
                                                            video.reply.reply_policy
                                                                == ReplyPolicy::OncePerUser,
                                                            |button| button.primary(),
                                                        )
                                                        .when(
                                                            video.reply.reply_policy
                                                                != ReplyPolicy::OncePerUser,
                                                            |button| {
                                                                button
                                                                    .variant(ButtonVariant::Outline)
                                                            },
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if let Some(video) = this
                                                                    .settings
                                                                    .tracked_videos
                                                                    .get_mut(index)
                                                                {
                                                                    video.reply.reply_policy =
                                                                        ReplyPolicy::OncePerUser;
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("独立回复内容"),
                                    )
                                    .child(Input::new(&editor.message)),
                            )
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.fg_muted)
                                            .child("自动点赞该视频评论"),
                                    )
                                    .child(
                                        Switch::new(("tracked-like", index), video.like_comments)
                                            .name("自动点赞该视频评论")
                                            .on_change({
                                                let listener =
                                                    cx.listener(move |this, checked, _, cx| {
                                                        if let Some(video) = this
                                                            .settings
                                                            .tracked_videos
                                                            .get_mut(index)
                                                        {
                                                            video.like_comments = *checked;
                                                        }
                                                        cx.notify();
                                                    });
                                                move |checked, window, cx| {
                                                    listener(&checked, window, cx)
                                                }
                                            }),
                                    ),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_auto_reply(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        let source = self.current_source();
        let channel = self.settings.channel(source);
        let history = recent_reply_history(&self.settings.history, source);

        v_flex()
            .w_full()
            .gap_6()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_5()
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("自动回复总开关"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.fg_muted)
                                    .child("关闭后暂停回复，评论点赞仍按各渠道设置执行"),
                            ),
                    )
                    .child(
                        Switch::new("auto-reply-master", self.settings.enabled)
                            .name("自动回复总开关")
                            .on_change({
                                let listener = cx.listener(|this, checked, _, cx| {
                                    this.settings.enabled = *checked;
                                    cx.notify();
                                });
                                move |checked, window, cx| listener(&checked, window, cx)
                            }),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_5()
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child("检查间隔"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.fg_muted)
                                    .child("范围 1 至 3600 秒；新评论由秒级快速检查实时回复"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(160.))
                            .flex_shrink_0()
                            .child(Input::new(&self.interval_input).suffix("秒")),
                    ),
            )
            .child(
                Tabs::new(
                    "reply-channel-tabs",
                    [
                        Choice::new("0", "视频评论").icon(IconName::Video),
                        Choice::new("1", "动态评论").icon(IconName::MessageSquare),
                        Choice::new("2", "私信").icon(IconName::Inbox),
                        Choice::new("3", "关注").icon(IconName::Users),
                    ],
                    self.active_channel.to_string(),
                )
                .on_change(cx.listener(
                    |this, value: &gpui::SharedString, _, cx| {
                        if let Ok(index) = value.parse::<usize>() {
                            this.active_channel = index;
                            cx.notify();
                        }
                    },
                )),
            )
            .child(
                card(cx)
                    .w_full()
                    .gap_4()
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(format!("{}自动回复", source.display_name())),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.fg_muted)
                                            .child("该渠道可独立启用并配置内容"),
                                    ),
                            )
                            .child(
                                Switch::new("active-channel-enabled", channel.enabled)
                                    .name("启用当前渠道自动回复")
                                    .on_change({
                                        let listener = cx.listener(|this, checked, _, cx| {
                                            this.current_channel_mut().enabled = *checked;
                                            cx.notify();
                                        });
                                        move |checked, window, cx| listener(&checked, window, cx)
                                    }),
                            ),
                    )
                    .when_some(self.current_like_comments(), |section, like_comments| {
                        section.child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .flex_1()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child("自动点赞评论"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.fg_muted)
                                                .child("点赞可独立于自动回复运行"),
                                        ),
                                )
                                .child(
                                    Switch::new("active-channel-like", like_comments)
                                        .name("自动点赞评论")
                                        .on_change({
                                            let listener = cx.listener(|this, checked, _, cx| {
                                                this.set_current_like_comments(*checked);
                                                cx.notify();
                                            });
                                            move |checked, window, cx| {
                                                listener(&checked, window, cx)
                                            }
                                        }),
                                ),
                        )
                    })
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("回复策略"),
                            )
                            .child(self.render_reply_policy(cx)),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("固定回复内容"),
                            )
                            .child(Input::new(&self.channel_messages[self.active_channel]))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.fg_muted)
                                    .child("支持 {用户名}、{时间}"),
                            ),
                    )
                    .when(self.active_channel == 0, |section| {
                        section.child(self.render_tracked_videos(cx))
                    }),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        Button::new("save-auto-reply", "保存设置")
                            .primary()
                            .icon(IconName::Check)
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_settings(window, cx)),
                            ),
                    )
                    .when(
                        matches!(source, MsgSource::Comment | MsgSource::Dynamic),
                        |row| {
                            row.child(
                                Button::new(
                                    "manual-auto-reply",
                                    if source == MsgSource::Dynamic {
                                        "立即处理动态评论"
                                    } else {
                                        "立即处理视频评论"
                                    },
                                )
                                .variant(ButtonVariant::Outline)
                                .icon(IconName::Play)
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.manual_reply(window, cx)
                                    }),
                                ),
                            )
                        },
                    ),
            )
            .child(
                card(cx)
                    .w_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .min_w_0()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_ellipsis()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("{}回复记录", source.display_name())),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.fg_muted)
                                    .child(history.len().to_string()),
                            ),
                    )
                    .when(history.is_empty(), |section| {
                        section.child(
                            div()
                                .py_8()
                                .text_center()
                                .text_sm()
                                .text_color(theme.fg_muted)
                                .child("暂无回复记录"),
                        )
                    })
                    .children(history.into_iter().map(|item| {
                        v_flex()
                            .gap_1()
                            .py_3()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(item.user.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.fg_muted)
                                            .flex_shrink_0()
                                            .child(item.time.clone()),
                                    ),
                            )
                            .child(div().min_w_0().text_sm().child(item.message.clone()))
                    })),
            )
            .into_any_element()
    }

    fn render_sponsor(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().colors.clone();
        let image = Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../../docs/sponsor-qr.png").to_vec(),
        ));
        card(cx)
            .max_w(px(560.))
            .mx_auto()
            .items_center()
            .gap_5()
            .p_7()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::MEDIUM)
                    .child("支持 BiliAssist"),
            )
            .child(
                div()
                    .max_w_128()
                    .text_center()
                    .text_sm()
                    .text_color(theme.fg_muted)
                    .child("赞助将用于接口兼容、稳定性维护和多平台原生版本构建"),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .p_3()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(cx.theme().radius(Radius::Lg))
                    .child(img(image).w(px(256.))),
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
            Page::Auth => self.render_auth(cx),
            Page::Dashboard => self.render_dashboard(cx),
            Page::Login => self.render_login(cx),
            Page::Accounts => self.render_accounts(cx),
            Page::AutoReply => self.render_auto_reply(cx),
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let duration = motion::duration(motion::BASE, cx);
        let progress =
            motion::since_change(&"page-entrance".into(), self.page, duration, window, cx)
                .map(motion::ease_out_cubic)
                .unwrap_or(1.);

        let content = if self.auth.is_none() {
            h_flex()
                .size_full()
                .justify_center()
                .p_7()
                .bg(linear_gradient(
                    155.,
                    linear_color_stop(colors.overlay, 0.),
                    linear_color_stop(colors.sunken, 1.),
                ))
                .child(
                    div()
                        .w_full()
                        .max_w(px(920.))
                        .opacity(progress)
                        .child(self.render_auth(cx)),
                )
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
                        .child(
                            ScrollArea::new("main-content")
                                .vertical()
                                .shadows()
                                .track_scroll(&self.page_scroll)
                                .flex_1()
                                .min_h_0()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(1120.))
                                        .mx_auto()
                                        .p_7()
                                        .child(self.render_notice())
                                        .child(
                                            div()
                                                .w_full()
                                                .opacity(progress)
                                                .pt(if self.notice.is_some() {
                                                    px(16.)
                                                } else {
                                                    px(0.)
                                                } + px(7. * (1. - progress)))
                                                .child(self.render_page(cx)),
                                        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_history_keeps_the_newest_items_first() {
        let history = (0..30)
            .map(|index| ReplyHistory {
                user: format!("user-{index}"),
                time: format!("time-{index}"),
                message: format!("message-{index}"),
                source: if index % 3 == 0 {
                    MsgSource::Dynamic
                } else {
                    MsgSource::Comment
                },
            })
            .collect::<Vec<_>>();

        let recent = recent_reply_history(&history, MsgSource::Comment);
        let expected = (0..30)
            .filter(|index| index % 3 != 0)
            .take(20)
            .map(|index| format!("user-{index}"))
            .collect::<Vec<_>>();
        let actual = recent
            .iter()
            .map(|item| item.user.clone())
            .collect::<Vec<_>>();

        assert_eq!(expected, actual);
    }
}
