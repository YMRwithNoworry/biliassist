use super::*;
use ely_core::{
    buttons::IconButton,
    data_display::{Badge, Tone},
    forms::PasswordInput,
};

fn field(label: &'static str, input: impl IntoElement) -> Div {
    v_flex()
        .gap_2()
        .child(div().text_sm().child(label))
        .child(input)
}

impl AppView {
    pub(super) fn render_auth(&self, cx: &mut Context<Self>) -> AnyElement {
        let form = if self.use_otp {
            v_flex()
                .gap_3()
                .when(self.otp_sent, |form| {
                    form.child(field("邮件验证码", Input::new(&self.otp_input)))
                        .child(
                            Button::new("verify-otp", "验证并登录")
                                .primary()
                                .full_width()
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.verify_otp(window, cx)),
                                ),
                        )
                })
                .child(
                    Button::new(
                        "send-otp",
                        if self.otp_sent {
                            "重新发送验证码"
                        } else {
                            "发送验证码"
                        },
                    )
                    .variant(if self.otp_sent {
                        ButtonVariant::Ghost
                    } else {
                        ButtonVariant::Primary
                    })
                    .full_width()
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.send_otp(window, cx))),
                )
        } else {
            v_flex()
                .gap_3()
                .child(field("密码", PasswordInput::new(&self.password_input)))
                .child(
                    Button::new("password-sign-in", "登录")
                        .primary()
                        .full_width()
                        .loading(self.busy)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.sign_in_password(window, cx)),
                        ),
                )
        };
        card(cx)
            .w_full()
            .max_w(px(384.))
            .p_6()
            .gap_4()
            .child(
                h_flex().gap_3().child(brand_mark(cx)).child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("登录 BiliAssist"),
                ),
            )
            .children(self.render_notice())
            .child(field("邮箱地址", Input::new(&self.email_input)))
            .child(form)
            .child(
                Button::new(
                    "auth-method",
                    if self.use_otp {
                        "使用密码登录"
                    } else {
                        "使用邮箱验证码登录"
                    },
                )
                .variant(ButtonVariant::Ghost)
                .disabled(self.busy)
                .full_width()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.use_otp = !this.use_otp;
                    this.notice = None;
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    pub(super) fn render_login(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let generating = self.qr_status == "正在生成二维码";
        card(cx)
            .max_w(px(420.))
            .mx_auto()
            .items_center()
            .gap_4()
            .p_6()
            .children(self.qr_image.as_ref().map(|image| {
                div()
                    .flex_shrink_0()
                    .p_3()
                    .rounded_lg()
                    .bg(colors.paper)
                    .child(img(image.clone()).size(px(224.)))
            }))
            .child(
                div()
                    .text_center()
                    .text_color(colors.fg_muted)
                    .child(self.qr_status.clone()),
            )
            .when(self.qr_image.is_none(), |panel| {
                panel.child(
                    Button::new("generate-qrcode", "生成二维码")
                        .primary()
                        .loading(generating)
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.start_qr_login(window, cx)),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_accounts(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        if self.accounts.is_empty() {
            return card(cx)
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("还没有哔哩哔哩账号"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.fg_muted)
                        .child("扫码添加账号后即可设置自动回复。"),
                )
                .into_any_element();
        }

        let accounts = self.accounts.iter().enumerate();
        let ordered = accounts
            .clone()
            .filter(|(_, account)| account.active)
            .chain(accounts.filter(|(_, account)| !account.active));
        v_flex()
            .gap_2()
            .children(ordered.map(|(index, account)| {
                let uid_activate = account.uid.clone();
                let uid_delete = account.uid.clone();
                h_flex()
                    .min_w_0()
                    .gap_3()
                    .p_4()
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(cx.theme().radius(Radius::Lg))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_ellipsis()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(account.name.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(colors.fg_muted)
                                    .child(format!("UID {}", account.uid)),
                            ),
                    )
                    .when(account.active, |row| {
                        row.child(Badge::new("当前账号").tone(Tone::Success))
                    })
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
}
