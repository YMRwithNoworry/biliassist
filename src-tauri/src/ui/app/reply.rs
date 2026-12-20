use super::*;
use ely_core::buttons::{IconButton, ToggleGroup, ToggleItem};
use gpui::{ClickEvent, ElementId, SharedString};

pub(super) const HISTORY_PAGE_SIZE: usize = 20;

fn channel_name(source: MsgSource) -> &'static str {
    match source {
        MsgSource::Comment => "视频评论",
        _ => source.display_name(),
    }
}

fn history_for_source(
    history: &[ReplyHistory],
    source: Option<MsgSource>,
) -> impl Iterator<Item = &ReplyHistory> {
    history
        .iter()
        .filter(move |item| source.is_none_or(|source| item.source == source))
}

fn select_one(
    id: impl Into<ElementId>,
    choices: impl IntoIterator<Item = (&'static str, &'static str)>,
    selected: &'static str,
    on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> ToggleGroup {
    choices.into_iter().fold(
        ToggleGroup::new(id)
            .selected([selected])
            .on_change(move |values, window, cx| {
                if let Some(value) = values.first() {
                    on_change(value, window, cx);
                }
            }),
        |group, (value, label)| group.item(ToggleItem::new(value).label(label)),
    )
}

fn policy_options(
    id: impl Into<ElementId>,
    policy: ReplyPolicy,
    on_change: impl Fn(ReplyPolicy, &mut Window, &mut App) + 'static,
) -> ToggleGroup {
    select_one(
        id,
        [("message", "每条消息"), ("user", "每位用户一次")],
        match policy {
            ReplyPolicy::PerMessage => "message",
            ReplyPolicy::OncePerUser => "user",
        },
        move |selection, window, cx| {
            let policy = match selection.as_ref() {
                "message" => ReplyPolicy::PerMessage,
                "user" => ReplyPolicy::OncePerUser,
                _ => return,
            };
            on_change(policy, window, cx);
        },
    )
}

fn disclosure(
    id: &'static str,
    label: impl Into<SharedString>,
    expanded: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id, label)
        .variant(ButtonVariant::Ghost)
        .icon(if expanded {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        })
        .on_click(on_click)
}

impl AppView {
    pub(super) fn render_reply_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let comment_channel = MsgSource::COMMENT_SOURCES.contains(&self.current_source());
        let active_account = self.accounts.iter().any(|account| account.active);
        h_flex()
            .gap_2()
            .when(comment_channel, |row| {
                row.child(
                    Button::new("manual-auto-reply", "保存并处理当前渠道")
                        .variant(ButtonVariant::Outline)
                        .disabled(self.busy || !active_account)
                        .on_click(cx.listener(|this, _, window, cx| this.manual_reply(window, cx))),
                )
            })
            .child(
                Button::new("save-auto-reply", "保存设置")
                    .primary()
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx))),
            )
            .into_any_element()
    }

    pub(super) fn render_auto_reply(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let source = self.current_source();
        let channel = self.settings.channel(source);
        let active_account = self.accounts.iter().find(|account| account.active);
        let set_master = cx.listener(|this, on, _, cx| {
            this.settings.enabled = *on;
            cx.notify();
        });
        let set_enabled = cx.listener(|this, on, _, cx| {
            this.current_channel_mut().enabled = *on;
            cx.notify();
        });
        let set_policy = cx.listener(|this, policy, _, cx| {
            this.current_channel_mut().reply_policy = *policy;
            cx.notify();
        });
        v_flex()
            .gap_4()
            .child(
                card(cx)
                    .gap_2()
                    .p_4()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("自动回复总开关"),
                                    )
                                    .children(active_account.map(|account| {
                                        div()
                                            .min_w_0()
                                            .text_sm()
                                            .text_color(colors.fg_muted)
                                            .text_ellipsis()
                                            .child(format!("当前账号  {}", account.name))
                                    })),
                            )
                            .child(
                                Switch::new("auto-reply-master", self.settings.enabled)
                                    .name("自动回复总开关")
                                    .on_change(move |on, window, cx| set_master(&on, window, cx)),
                            ),
                    )
                    .when(active_account.is_none(), |section| {
                        section.child(
                            h_flex()
                                .gap_3()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(colors.fg_muted)
                                        .child("请先添加或启用一个哔哩哔哩账号。"),
                                )
                                .child(
                                    Button::new("reply-add-account", "前往账号")
                                        .variant(ButtonVariant::Ghost)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.navigate(Page::Accounts, window, cx)
                                        })),
                                ),
                        )
                    })
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.fg_muted)
                            .child("保存后生效，自动点赞独立运行。"),
                    ),
            )
            .child(select_one(
                "reply-channel-tabs",
                MsgSource::ALL.map(|source| (source.id(), channel_name(source))),
                source.id(),
                cx.listener(|this, value: &SharedString, _, cx| {
                    if let Some(index) = MsgSource::ALL
                        .iter()
                        .position(|source| source.id() == value.as_ref())
                    {
                        this.active_channel = index;
                        cx.notify();
                    }
                }),
            ))
            .child(
                card(cx)
                    .gap_4()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_3()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("回复设置"))
                            .child(
                                Switch::new("channel-enabled", channel.enabled)
                                    .label("启用此渠道")
                                    .on_change(move |on, window, cx| set_enabled(&on, window, cx)),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(div().text_sm().child("回复内容"))
                            .child(Input::new(&self.channel_messages[self.active_channel]))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(colors.fg_muted)
                                    .child("可插入 {用户名} 或 {时间}"),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_3()
                            .justify_between()
                            .child(policy_options(
                                "channel-policy",
                                channel.reply_policy,
                                move |policy, window, cx| set_policy(&policy, window, cx),
                            ))
                            .when_some(self.current_like_comments(), |row, like_comments| {
                                let set_like = cx.listener(|this, on, _, cx| {
                                    this.set_current_like_comments(*on);
                                    cx.notify();
                                });
                                row.child(
                                    Switch::new("channel-likes", like_comments)
                                        .label("自动点赞")
                                        .on_change(move |on, window, cx| set_like(&on, window, cx)),
                                )
                            }),
                    ),
            )
            .when(source == MsgSource::Comment, |page| {
                page.child(self.render_tracked_videos(cx))
            })
            .child(
                v_flex()
                    .items_start()
                    .gap_3()
                    .child(disclosure(
                        "advanced-settings",
                        "高级设置",
                        self.show_advanced,
                        cx.listener(|this, _, _, cx| {
                            this.show_advanced = !this.show_advanced;
                            cx.notify();
                        }),
                    ))
                    .when(self.show_advanced, |section| {
                        section.child(
                            card(cx).w_full().gap_3().child(
                                h_flex()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        v_flex().gap_1().child("完整检查间隔").child(
                                            div().text_sm().text_color(colors.fg_muted).child(
                                                "每 1 至 3600 秒补查一次，新评论另有快速检查。",
                                            ),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .w(px(132.))
                                            .child(Input::new(&self.interval_input).suffix("秒")),
                                    ),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_tracked_videos(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors.clone();
        let count = self.tracked_editors.len();
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(disclosure(
                        "tracked-videos",
                        if count == 0 {
                            "指定视频".to_string()
                        } else {
                            format!("指定视频（{count}）")
                        },
                        self.show_tracked_videos,
                        cx.listener(|this, _, _, cx| {
                            this.show_tracked_videos = !this.show_tracked_videos;
                            cx.notify();
                        }),
                    ))
                    .when(self.show_tracked_videos, |row| {
                        row.child(
                            Button::new("add-tracked-video", "添加视频")
                                .variant(ButtonVariant::Outline)
                                .icon(IconName::Plus)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_tracked_video(window, cx)
                                })),
                        )
                    }),
            )
            .when(self.show_tracked_videos, |section| {
                section
                    .when(count == 0, |section| {
                        section.child(
                            div()
                                .px_3()
                                .text_sm()
                                .text_color(colors.fg_muted)
                                .child("可以为指定 BV 视频单独设置回复。"),
                        )
                    })
                    .children(
                        self.tracked_editors
                            .iter()
                            .zip(&self.settings.tracked_videos)
                            .enumerate()
                            .map(|(index, (editor, video))| {
                                self.render_tracked_video(index, editor, video, cx)
                            }),
                    )
            })
    }

    fn render_tracked_video(
        &self,
        index: usize,
        editor: &TrackedVideoEditor,
        video: &TrackedVideoSettings,
        cx: &mut Context<Self>,
    ) -> Div {
        let set_enabled = cx.listener(move |this, on, _, cx| {
            if let Some(video) = this.settings.tracked_videos.get_mut(index) {
                video.reply.enabled = *on;
                cx.notify();
            }
        });
        let set_like = cx.listener(move |this, on, _, cx| {
            if let Some(video) = this.settings.tracked_videos.get_mut(index) {
                video.like_comments = *on;
                cx.notify();
            }
        });
        let set_policy = cx.listener(move |this, policy, _, cx| {
            if let Some(video) = this.settings.tracked_videos.get_mut(index) {
                video.reply.reply_policy = *policy;
                cx.notify();
            }
        });
        card(cx)
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(340.))
                            .flex_1()
                            .child(Input::new(&editor.bvid)),
                    )
                    .child(
                        Switch::new(("tracked-enabled", index), video.reply.enabled)
                            .label("独立回复")
                            .on_change(move |on, window, cx| set_enabled(&on, window, cx)),
                    )
                    .child(
                        IconButton::new(("remove-tracked", index), IconName::Trash2)
                            .variant(ButtonVariant::Ghost)
                            .tooltip("删除指定视频")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove_tracked_video(index, window, cx)
                            })),
                    ),
            )
            .child(Input::new(&editor.message))
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(policy_options(
                        ("tracked-policy", index),
                        video.reply.reply_policy,
                        move |policy, window, cx| set_policy(&policy, window, cx),
                    ))
                    .child(
                        Switch::new(("tracked-like", index), video.like_comments)
                            .label("自动点赞")
                            .on_change(move |on, window, cx| set_like(&on, window, cx)),
                    ),
            )
    }

    pub(super) fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let filter = self.history_filter;
        let mut history = history_for_source(&self.history, filter).peekable();
        let empty = history.peek().is_none();
        let rows = v_flex().children(history.by_ref().take(self.history_limit).map(|item| {
            v_flex()
                .gap_1()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .min_w_0()
                                .text_ellipsis()
                                .font_weight(FontWeight::MEDIUM)
                                .child(item.user.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_sm()
                                .text_color(colors.fg_muted)
                                .child(if filter.is_some() {
                                    item.time.clone()
                                } else {
                                    format!("{} · {}", channel_name(item.source), item.time)
                                }),
                        ),
                )
                .child(div().text_sm().child(item.message.clone()))
        }));
        v_flex()
            .gap_4()
            .child(select_one(
                "history-filter",
                std::iter::once(("all", "全部"))
                    .chain(MsgSource::ALL.map(|source| (source.id(), channel_name(source)))),
                filter.map(|source| source.id()).unwrap_or("all"),
                cx.listener(|this, selection: &SharedString, _, cx| {
                    this.history_filter = MsgSource::ALL
                        .into_iter()
                        .find(|source| source.id() == selection.as_ref());
                    this.history_limit = HISTORY_PAGE_SIZE;
                    this.page_scroll.set_offset(gpui::Point::default());
                    cx.notify();
                }),
            ))
            .child(
                card(cx)
                    .p_0()
                    .when(empty, |section| {
                        section.child(
                            div()
                                .p_4()
                                .text_sm()
                                .text_color(colors.fg_muted)
                                .child("暂无回复记录"),
                        )
                    })
                    .child(rows)
                    .when(history.next().is_some(), |section| {
                        section.child(
                            div().p_3().child(
                                Button::new("more-history", "查看更多")
                                    .full_width()
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.history_limit += HISTORY_PAGE_SIZE;
                                        cx.notify();
                                    })),
                            ),
                        )
                    }),
            )
            .into_any_element()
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
        let expected = (0..30)
            .filter(|index| index % 3 != 0)
            .map(|index| format!("user-{index}"))
            .collect::<Vec<_>>();
        let actual = history_for_source(&history, Some(MsgSource::Comment))
            .map(|item| item.user.clone())
            .collect::<Vec<_>>();
        assert_eq!(expected, actual);
        assert_eq!(history.len(), history_for_source(&history, None).count());
    }
}
