use std::collections::{HashMap, HashSet};

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph, Wrap};
use ratatui::Frame;
use ratatui_image::picker::Picker;
use ratatui_image::StatefulImage;
use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthStr;

use crate::agent_log::AgentLogEntry;
use crate::types::{TaskRecord, TicketAttachment};
use crate::ui::format::{agent_state_color, build_result_color, format_relative_time};
use crate::ui::markdown::render_markdown_with_media;
use crate::ui::theme;
use crate::ui::CachedPreview;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailTab {
    #[default]
    Overview,
    Code,
    Sessions,
}

impl DetailTab {
    pub fn next(self) -> Self {
        match self {
            Self::Overview => Self::Code,
            Self::Code => Self::Sessions,
            Self::Sessions => Self::Overview,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Overview => Self::Sessions,
            Self::Code => Self::Overview,
            Self::Sessions => Self::Code,
        }
    }
}

pub struct DetailRenderResult {
    pub content_area: Rect,
    pub tab_rects: [(DetailTab, Rect); 3],
    pub attachment_rects: Vec<(usize, Rect)>,
    pub inline_image_rects: Vec<(usize, Rect)>,
    pub max_scroll: u16,
}

pub struct InlineMediaCtx<'a> {
    pub ticket_key: &'a str,
    pub previews: &'a mut HashMap<String, Result<CachedPreview, String>>,
    pub picker: &'a Picker,
}

struct InlineImageSlot {
    att_idx: usize,
    cache_key: String,
    line_idx: usize,
    height: u16,
}

const MAX_INLINE_IMAGE_ROWS: u16 = 14;

fn inline_image_rows(img_w: u32, img_h: u32, avail_w_cells: u16, font_size: (u16, u16)) -> u16 {
    if img_w == 0 || img_h == 0 || avail_w_cells == 0 {
        return 0;
    }
    let fw = font_size.0.max(1) as f64;
    let fh = font_size.1.max(1) as f64;
    let target_w_px = (avail_w_cells as f64) * fw;
    let scaled_h_px = target_w_px * (img_h as f64) / (img_w as f64);
    let rows = (scaled_h_px / fh).ceil() as u16;
    rows.clamp(1, MAX_INLINE_IMAGE_ROWS)
}

fn push_inline_media_slot(
    lines: &mut Vec<Line<'static>>,
    slots: &mut Vec<InlineImageSlot>,
    rendered_inline: &mut HashSet<usize>,
    att_idx: usize,
    attachments: &[TicketAttachment],
    media: Option<&InlineMediaCtx<'_>>,
    content_width: u16,
    indent: &str,
) {
    let Some(att) = attachments.get(att_idx) else {
        return;
    };
    if !att.is_media() {
        return;
    }
    let Some(ctx) = media else {
        return;
    };
    if !rendered_inline.insert(att_idx) {
        return;
    }
    let cache_key = format!("{}:{}", ctx.ticket_key, att.id);
    match ctx.previews.get(&cache_key) {
        Some(Ok(preview)) => {
            let rows = inline_image_rows(
                preview.width,
                preview.height,
                content_width,
                ctx.picker.font_size(),
            );
            if rows > 0 {
                let line_idx = lines.len();
                for _ in 0..rows {
                    lines.push(Line::raw(""));
                }
                slots.push(InlineImageSlot {
                    att_idx,
                    cache_key,
                    line_idx,
                    height: rows,
                });
            }
        }
        Some(Err(_)) => {}
        None => {
            lines.push(Line::styled(
                format!("{indent}loading preview…"),
                Style::default().fg(theme::DIM),
            ));
        }
    }
}

fn attachment_kind_color(att: &TicketAttachment) -> Color {
    match att.kind_label() {
        "IMG" => theme::GREEN,
        "VID" | "AUD" => theme::ORANGE,
        "PDF" => theme::RED,
        _ => theme::CYAN,
    }
}

fn push_bordered_block(lines: &mut Vec<Line<'static>>, bar_color: Color, body_lines: Vec<Line<'static>>) {
    let bar = Span::styled("│ ", Style::default().fg(bar_color));
    for mut line in body_lines {
        let mut spans = Vec::with_capacity(line.spans.len() + 1);
        spans.push(bar.clone());
        spans.append(&mut line.spans);
        lines.push(Line::from(spans));
    }
}

fn push_comment_card(
    lines: &mut Vec<Line<'static>>,
    border_color: Color,
    header_text: String,
    header_style: Style,
    body_lines: Vec<Line<'static>>,
    content_width: u16,
) {
    let w = content_width as usize;
    let border_style = Style::default().fg(border_color);

    let suffix_lead = " ";
    let used = header_text.width() + suffix_lead.width();
    let top_dashes = if w > used { "─".repeat(w - used) } else { String::new() };
    let mut top_spans = vec![Span::styled(header_text, header_style)];
    if !top_dashes.is_empty() {
        top_spans.push(Span::styled(format!("{suffix_lead}{top_dashes}"), border_style));
    }
    lines.push(Line::from(top_spans));

    lines.extend(body_lines);
}

fn count_wrapped_lines(lines: &[Line<'_>], width: u16) -> u16 {
    let w = width.max(1) as usize;
    let mut total: u16 = 0;
    for line in lines {
        let mut cur_w = 0usize;
        let mut line_rows: u16 = 1;
        let full: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        for token in full.split_inclusive(' ') {
            let tok_w = token.width();
            if cur_w > 0 && cur_w + tok_w > w {
                line_rows = line_rows.saturating_add(1);
                cur_w = 0;
            }
            if tok_w > w {
                let extra = ((cur_w + tok_w).saturating_sub(1)) / w;
                line_rows = line_rows.saturating_add(extra as u16);
                cur_w = (cur_w + tok_w) % w;
            } else {
                cur_w += tok_w;
            }
        }
        total = total.saturating_add(line_rows);
    }
    total
}

pub fn render_task_detail(
    frame: &mut Frame,
    area: Rect,
    task: Option<&TaskRecord>,
    active_tab: DetailTab,
    selected_version_index: usize,
    scroll: u16,
    now_ms_val: i64,
    agent_logs: &[AgentLogEntry],
    mut inline_media: Option<InlineMediaCtx<'_>>,
) -> DetailRenderResult {
    let title = match task {
        Some(t) => format!(" {} ", t.key),
        None => " Detail ".to_string(),
    };

    let outer_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::BORDER))
        .style(Style::default().bg(theme::PANEL_BG))
        .title(Span::styled(title, Style::default().fg(theme::ACCENT)));

    let inner = outer_block.inner(area);
    frame.render_widget(outer_block, area);

    let Some(task) = task else {
        let empty = Paragraph::new(Line::styled(
            "Select a task to inspect details.",
            Style::default().fg(theme::MUTED),
        ));
        let padded = Rect {
            x: inner.x.saturating_add(1),
            y: inner.y.saturating_add(1),
            width: inner.width.saturating_sub(2),
            height: inner.height.saturating_sub(2),
        };
        frame.render_widget(empty, padded);
        return DetailRenderResult {
            content_area: inner,
            tab_rects: [
                (DetailTab::Overview, Rect::default()),
                (DetailTab::Code, Rect::default()),
                (DetailTab::Sessions, Rect::default()),
            ],
            attachment_rects: Vec::new(),
            inline_image_rects: Vec::new(),
            max_scroll: 0,
        };
    };

    let header_text_width = inner.width.saturating_sub(2).max(1);
    let summary_line = Line::styled(
        task.summary.clone(),
        Style::default()
            .fg(theme::TEXT)
            .add_modifier(Modifier::BOLD),
    );
    let summary_lines = count_wrapped_lines(std::slice::from_ref(&summary_line), header_text_width).clamp(1, 6);
    let summary_para = Paragraph::new(summary_line).wrap(Wrap { trim: false });

    let versions_line = if !task.fix_versions.is_empty() || !task.affected_versions.is_empty() {
        let mut spans: Vec<Span<'static>> = Vec::new();
        if !task.fix_versions.is_empty() {
            spans.push(Span::styled("Fix versions: ", Style::default().fg(theme::DIM)));
            spans.push(Span::styled(
                task.fix_versions.join(", "),
                Style::default().fg(theme::MUTED),
            ));
        }
        if !task.affected_versions.is_empty() {
            if !spans.is_empty() {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(
                "Affected versions: ",
                Style::default().fg(theme::DIM),
            ));
            spans.push(Span::styled(
                task.affected_versions.join(", "),
                Style::default().fg(theme::MUTED),
            ));
        }
        Some(Line::from(spans))
    } else {
        None
    };
    let version_lines = versions_line
        .as_ref()
        .map(|l| count_wrapped_lines(std::slice::from_ref(l), header_text_width).clamp(1, 3))
        .unwrap_or(0);

    let mut meta_spans: Vec<Span<'static>> = Vec::new();
    let status_text = if task.status_changed {
        if let Some(prev) = &task.previous_seen_status {
            format!("{prev} → {}", task.status)
        } else {
            task.status.clone()
        }
    } else {
        task.status.clone()
    };
    meta_spans.push(Span::styled(
        status_text,
        Style::default().fg(if task.status_changed {
            theme::YELLOW
        } else {
            theme::CYAN
        }),
    ));
    if !task.priority.is_empty() {
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(
            task.priority.clone(),
            Style::default().fg(theme::MUTED),
        ));
    }
    if !task.assignee.is_empty() {
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(
            format!("@{}", task.assignee),
            Style::default().fg(theme::MUTED),
        ));
    }
    if !task.relations.is_empty() {
        let rel_str = task
            .relations
            .iter()
            .map(|r| r.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(rel_str, Style::default().fg(theme::PURPLE)));
    }
    let active_wt = if task.worktrees.is_empty() {
        None
    } else {
        Some(&task.worktrees[selected_version_index % task.worktrees.len()])
    };
    if let Some(wt) = active_wt {
        let suffix = if task.worktrees.len() > 1 {
            format!(
                " ({}/{})",
                (selected_version_index % task.worktrees.len()) + 1,
                task.worktrees.len()
            )
        } else {
            String::new()
        };
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(
            format!(
                "wt:{}{}",
                wt.version.as_deref().unwrap_or(&wt.branch),
                suffix
            ),
            Style::default().fg(theme::GREEN),
        ));
    }
    let att_count = task
        .ticket
        .as_ref()
        .map(|t| t.attachments.len())
        .unwrap_or(0);
    if att_count > 0 {
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(
            format!("media:{att_count}"),
            Style::default().fg(theme::ORANGE),
        ));
    }
    if let Some(created_at) = task
        .ticket
        .as_ref()
        .map(|t| t.created_at.as_str())
        .filter(|s| !s.is_empty())
    {
        let short_date = created_at.get(..10).unwrap_or(created_at);
        meta_spans.push(Span::raw("  "));
        meta_spans.push(Span::styled(
            format!("created {short_date}"),
            Style::default().fg(theme::DIM),
        ));
    }
    let meta_line = Line::from(meta_spans);
    let meta_lines =
        count_wrapped_lines(std::slice::from_ref(&meta_line), header_text_width).clamp(1, 3);

    // summary + meta lines + optional versions line + tab bar line + bottom border
    let header_height = summary_lines + meta_lines + version_lines + 2;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height.min(inner.height)),
            Constraint::Min(0),
        ])
        .split(inner);

    let header_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme::BORDER))
        .padding(Padding::horizontal(1));
    let header_inner = header_block.inner(chunks[0]);
    frame.render_widget(header_block, chunks[0]);

    let header_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(summary_lines.min(header_inner.height)),
            Constraint::Length(meta_lines),
            Constraint::Length(version_lines),
            Constraint::Length(1),
        ])
        .split(header_inner);

    frame.render_widget(summary_para, header_rows[0]);
    frame.render_widget(
        Paragraph::new(meta_line).wrap(Wrap { trim: false }),
        header_rows[1],
    );

    if let Some(line) = versions_line {
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), header_rows[2]);
    }

    // Tab bar line
    let tab1_label = "[1] Overview".to_string();
    let tab2_label = format!(
        "[2] Code ({}wt · {}pr · {}ci)",
        task.worktrees.len(),
        task.pull_requests.len(),
        task.jenkins_builds.len()
    );
    let tab3_label = format!(
        "[3] Sessions ({}s · {}a)",
        task.sessions.len(),
        task.agents.len()
    );

    let tab_style = |tab: DetailTab| {
        Style::default()
            .fg(if active_tab == tab {
                theme::ACCENT
            } else {
                theme::DIM
            })
            .add_modifier(Modifier::BOLD)
    };

    let tab_row = header_rows[3];
    let t1_x = tab_row.x;
    let t1_w = tab1_label.width() as u16;
    let t2_x = t1_x.saturating_add(t1_w).saturating_add(2);
    let t2_w = tab2_label.width() as u16;
    let t3_x = t2_x.saturating_add(t2_w).saturating_add(2);
    let t3_w = tab3_label.width() as u16;

    let tab_rects = [
        (
            DetailTab::Overview,
            Rect {
                x: t1_x,
                y: tab_row.y,
                width: t1_w,
                height: 1,
            },
        ),
        (
            DetailTab::Code,
            Rect {
                x: t2_x,
                y: tab_row.y,
                width: t2_w,
                height: 1,
            },
        ),
        (
            DetailTab::Sessions,
            Rect {
                x: t3_x,
                y: tab_row.y,
                width: t3_w,
                height: 1,
            },
        ),
    ];

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(tab1_label, tab_style(DetailTab::Overview)),
            Span::raw("  "),
            Span::styled(tab2_label, tab_style(DetailTab::Code)),
            Span::raw("  "),
            Span::styled(tab3_label, tab_style(DetailTab::Sessions)),
        ])),
        tab_row,
    );

    // Tab content
    let mut content_lines: Vec<Line<'static>> = Vec::new();
    let mut attachment_line_indices: Vec<(usize, usize)> = Vec::new();
    let mut inline_slots: Vec<InlineImageSlot> = Vec::new();
    let mut rendered_inline: HashSet<usize> = HashSet::new();
    let content_inner_width = chunks[1].width.saturating_sub(2).max(1);
    let attachments: &[TicketAttachment] = task
        .ticket
        .as_ref()
        .map(|t| t.attachments.as_slice())
        .unwrap_or(&[]);

    match active_tab {
        DetailTab::Overview => {
            if let Some(ticket) = &task.ticket {
                if !ticket.description.is_empty() {
                    content_lines.push(Line::styled(
                        "Description",
                        Style::default()
                            .fg(theme::ACCENT)
                            .add_modifier(Modifier::BOLD),
                    ));
                    let desc_lines = render_markdown_with_media(
                        &ticket.description,
                        Style::default().fg(theme::MUTED),
                        attachments,
                    );
                    for (line, media_refs) in desc_lines {
                        content_lines.push(line);
                        for att_idx in media_refs {
                            push_inline_media_slot(
                                &mut content_lines,
                                &mut inline_slots,
                                &mut rendered_inline,
                                att_idx,
                                attachments,
                                inline_media.as_ref(),
                                content_inner_width,
                                "  ",
                            );
                        }
                    }
                    content_lines.push(Line::raw(""));
                }
            }

            if !attachments.is_empty() {
                content_lines.push(Line::styled(
                    format!("Attachments ({}) — press a to view", attachments.len()),
                    Style::default()
                        .fg(theme::ACCENT)
                        .add_modifier(Modifier::BOLD),
                ));
                for (idx, att) in attachments.iter().enumerate() {
                    let line_idx = content_lines.len();
                    attachment_line_indices.push((idx, line_idx));
                    let color = attachment_kind_color(att);
                    content_lines.push(Line::from(vec![
                        Span::styled(
                            format!("  [{}] ", idx + 1),
                            Style::default().fg(theme::DIM),
                        ),
                        Span::styled(
                            format!("[{:<4}]", att.kind_label()),
                            Style::default().fg(color).add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(" "),
                        Span::styled(
                            att.filename.clone(),
                            Style::default()
                                .fg(theme::TEXT)
                                .add_modifier(Modifier::UNDERLINED),
                        ),
                        Span::styled(
                            format!(
                                " · {} · {} · {}",
                                att.format_size(),
                                att.author,
                                format_relative_time(Some(att.created_ms), now_ms_val)
                            ),
                            Style::default().fg(theme::MUTED),
                        ),
                    ]));
                }
                content_lines.push(Line::raw(""));
            }

            if let Some(ticket) = &task.ticket {
                if !ticket.changelog.is_empty() {
                    content_lines.push(Line::styled(
                        "Recent Status Changes",
                        Style::default()
                            .fg(theme::ACCENT)
                            .add_modifier(Modifier::BOLD),
                    ));
                    for ch in ticket.changelog.iter().rev().take(6) {
                        content_lines.push(Line::styled(
                            format!(
                                "  {} · {} → {} ({})",
                                format_relative_time(Some(ch.created_ms), now_ms_val),
                                ch.from_status,
                                ch.to_status,
                                ch.author
                            ),
                            Style::default().fg(theme::MUTED),
                        ));
                    }
                    content_lines.push(Line::raw(""));
                }
            }

            content_lines.push(Line::styled(
                format!("Comments ({} unread)", task.unread_comments.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));

            let unread_ids: HashSet<&str> =
                task.unread_comments.iter().map(|c| c.id.as_str()).collect();
            let comments = task
                .ticket
                .as_ref()
                .map(|t| t.comments.as_slice())
                .unwrap_or(&[]);

            let mut ordered = Vec::new();
            for c in comments.iter().filter(|c| unread_ids.contains(c.id.as_str())).rev() {
                ordered.push(c);
            }
            let read_comments: Vec<_> = comments
                .iter()
                .filter(|c| !unread_ids.contains(c.id.as_str()))
                .collect();
            for c in read_comments.into_iter().rev().take(8) {
                ordered.push(c);
            }

            if ordered.is_empty() {
                content_lines.push(Line::styled(
                    "  No comments.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                let content_width = chunks[1].width.saturating_sub(2).max(1);
                for (idx, comment) in ordered.iter().enumerate() {
                    let is_unread = unread_ids.contains(comment.id.as_str());
                    let header_text = format!(
                        "{}{} · {}",
                        if is_unread { "● NEW · " } else { "" },
                        comment.author_display_name,
                        format_relative_time(Some(comment.created_ms), now_ms_val)
                    );
                    let header_style = Style::default()
                        .fg(if is_unread { theme::YELLOW } else { theme::CYAN })
                        .add_modifier(Modifier::BOLD);
                    let border_color = if is_unread {
                        theme::YELLOW
                    } else {
                        theme::DIM
                    };
                    let md_lines = render_markdown_with_media(
                        &comment.body,
                        Style::default().fg(theme::TEXT),
                        attachments,
                    );
                    let mut comment_body = Vec::with_capacity(md_lines.len());
                    let mut comment_media_positions: Vec<(usize, Vec<usize>)> = Vec::new();
                    for (line, media_refs) in md_lines {
                        if !media_refs.is_empty() {
                            comment_media_positions.push((comment_body.len(), media_refs));
                        }
                        comment_body.push(line);
                    }
                    let card_start = content_lines.len();
                    push_comment_card(
                        &mut content_lines,
                        border_color,
                        header_text,
                        header_style,
                        comment_body,
                        content_width,
                    );
                    // Insert inline media slots directly after their referencing lines in reverse order
                    // so earlier indices stay valid.
                    let body_offset = card_start + 1;
                    for (rel_idx, media_refs) in comment_media_positions.into_iter().rev() {
                        let insert_at = (body_offset + rel_idx + 1).min(content_lines.len());
                        let mut slot_lines = Vec::new();
                        let mut slot_items = Vec::new();
                        for att_idx in media_refs {
                            push_inline_media_slot(
                                &mut slot_lines,
                                &mut slot_items,
                                &mut rendered_inline,
                                att_idx,
                                attachments,
                                inline_media.as_ref(),
                                content_inner_width,
                                "  ",
                            );
                        }
                        let added = slot_lines.len();
                        if added > 0 {
                            for slot in &mut inline_slots {
                                if slot.line_idx >= insert_at {
                                    slot.line_idx += added;
                                }
                            }
                            for mut slot in slot_items {
                                slot.line_idx += insert_at;
                                inline_slots.push(slot);
                            }
                            content_lines.splice(insert_at..insert_at, slot_lines);
                        }
                    }
                    if idx + 1 < ordered.len() {
                        content_lines.push(Line::raw(""));
                    }
                }
            }
        }
        DetailTab::Code => {
            content_lines.push(Line::styled(
                format!("Worktrees ({})", task.worktrees.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if task.worktrees.is_empty() {
                content_lines.push(Line::styled(
                    format!("  No local worktrees. Run: zb w {}", task.key),
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for wt in &task.worktrees {
                    let is_target = active_wt.is_some_and(|aw| aw.path == wt.path);
                    let mut block_lines = vec![
                        Line::styled(
                            format!(
                                "{}{} ({})",
                                if is_target { "▸ " } else { "" },
                                wt.branch,
                                wt.head_sha
                            ),
                            Style::default()
                                .fg(if is_target { theme::GREEN } else { theme::TEXT })
                                .add_modifier(Modifier::BOLD),
                        ),
                        Line::styled(
                            format!(
                                "{} · dirty:{} untracked:{} ↑{} ↓{}",
                                wt.path, wt.dirty_files, wt.untracked_files, wt.ahead, wt.behind
                            ),
                            Style::default().fg(theme::MUTED),
                        ),
                    ];
                    if !wt.diff_stat.is_empty() {
                        block_lines.push(Line::styled(
                            wt.diff_stat.clone(),
                            Style::default().fg(theme::YELLOW),
                        ));
                    }
                    push_bordered_block(
                        &mut content_lines,
                        if is_target { theme::GREEN } else { theme::BORDER },
                        block_lines,
                    );
                    content_lines.push(Line::raw(""));
                }
            }

            content_lines.push(Line::raw(""));
            content_lines.push(Line::styled(
                format!("Bitbucket Pull Requests ({})", task.pull_requests.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if task.pull_requests.is_empty() {
                content_lines.push(Line::styled(
                    "  No open pull requests.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for pr in &task.pull_requests {
                    let bar_color = if pr.needs_work > 0 {
                        theme::RED
                    } else if pr.is_reviewer
                        && pr.my_review_status == Some(crate::types::ReviewStatus::Unapproved)
                    {
                        theme::ORANGE
                    } else {
                        theme::CYAN
                    };
                    let my_rev = match (pr.is_reviewer, pr.my_review_status) {
                        (true, Some(s)) => format!(" · myReview:{}", s.as_str()),
                        _ => String::new(),
                    };
                    let block_lines = vec![
                        Line::styled(
                            format!("#{} {}", pr.id, pr.title),
                            Style::default()
                                .fg(theme::TEXT)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Line::styled(
                            format!(
                                "{} → {} · by {} · {}",
                                pr.from_branch,
                                pr.to_branch,
                                pr.author,
                                format_relative_time(Some(pr.updated_date), now_ms_val)
                            ),
                            Style::default().fg(theme::MUTED),
                        ),
                        Line::styled(
                            format!(
                                "approvals:{} needsWork:{} comments:{} tasks:{}{}",
                                pr.approvals,
                                pr.needs_work,
                                pr.comment_count,
                                pr.open_task_count,
                                my_rev
                            ),
                            Style::default().fg(theme::CYAN),
                        ),
                    ];
                    push_bordered_block(&mut content_lines, bar_color, block_lines);
                    content_lines.push(Line::raw(""));
                }
            }

            content_lines.push(Line::raw(""));
            content_lines.push(Line::styled(
                format!("Jenkins Builds ({})", task.jenkins_builds.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if task.jenkins_builds.is_empty() {
                content_lines.push(Line::styled(
                    "  No recent Jenkins builds matched.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for b in &task.jenkins_builds {
                    content_lines.push(Line::from(vec![
                        Span::raw(" "),
                        Span::styled(
                            format!("{:<8}", b.result.as_str()),
                            Style::default()
                                .fg(build_result_color(b.result))
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(" "),
                        Span::styled(
                            b.job.as_str().to_string(),
                            Style::default().fg(theme::TEXT),
                        ),
                        Span::raw(" "),
                        Span::styled(
                            format!(
                                "#{} ({}) · {}",
                                b.build_number,
                                b.branch,
                                format_relative_time(Some(b.timestamp), now_ms_val)
                            ),
                            Style::default().fg(theme::MUTED),
                        ),
                    ]));
                }
            }
        }
        DetailTab::Sessions => {
            content_lines.push(Line::styled(
                format!("Workspace Sessions ({})", task.sessions.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if task.sessions.is_empty() {
                content_lines.push(Line::styled(
                    "  No active terminal session for this ticket. Press Enter to open.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for s in &task.sessions {
                    let bar_color = if s.status.is_some() {
                        agent_state_color(s.status)
                    } else {
                        theme::GREEN
                    };
                    let status_suffix = match s.status {
                        Some(st) => format!(" · {}", st.as_str()),
                        None => String::new(),
                    };
                    let cwd_display = if s.cwd.is_empty() { "(no cwd)" } else { &s.cwd };
                    let block_lines = vec![
                        Line::styled(
                            format!(
                                "{} ({} tabs · {} panes){}",
                                s.name, s.tabs, s.panes, status_suffix
                            ),
                            Style::default()
                                .fg(theme::TEXT)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Line::styled(
                            format!("{cwd_display} · id:{}", s.id),
                            Style::default().fg(theme::MUTED),
                        ),
                    ];
                    push_bordered_block(&mut content_lines, bar_color, block_lines);
                    content_lines.push(Line::raw(""));
                }
            }

            content_lines.push(Line::raw(""));
            content_lines.push(Line::styled(
                format!("Coding Agents ({})", task.agents.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if task.agents.is_empty() {
                content_lines.push(Line::styled(
                    "  No coding agents detected for this ticket.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for a in &task.agents {
                    let color = agent_state_color(Some(a.state));
                    let summary = if a.summary.is_empty() {
                        a.cwd.clone()
                    } else {
                        a.summary.clone()
                    };
                    let block_lines = vec![
                        Line::styled(
                            format!(
                                "{} · {} ({}) · {}",
                                a.agent,
                                a.state.as_str().to_uppercase(),
                                a.source.as_str(),
                                format_relative_time(Some(a.updated_at), now_ms_val)
                            ),
                            Style::default().fg(color).add_modifier(Modifier::BOLD),
                        ),
                        Line::styled(summary, Style::default().fg(theme::MUTED)),
                    ];
                    push_bordered_block(&mut content_lines, color, block_lines);
                    content_lines.push(Line::raw(""));
                }
            }

            content_lines.push(Line::raw(""));
            content_lines.push(Line::styled(
                format!("Agent Work Log ({})", agent_logs.len()),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            if agent_logs.is_empty() {
                content_lines.push(Line::styled(
                    "  No Obsidian agent work entries for this ticket yet.",
                    Style::default().fg(theme::DIM),
                ));
            } else {
                for entry in agent_logs {
                    let has_rework = entry.notes.iter().any(|n| n.contains("Reworked:"));
                    let border_color = if has_rework {
                        theme::YELLOW
                    } else {
                        theme::ACCENT
                    };
                    let mut header_spans = vec![
                        Span::styled(entry.date.clone(), Style::default().fg(theme::DIM)),
                        Span::raw(" "),
                        Span::styled(
                            entry.time.clone(),
                            Style::default()
                                .fg(theme::TEXT)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ];
                    header_spans.push(Span::styled(
                        format!("  {}", entry.summary),
                        Style::default()
                            .fg(theme::ACCENT)
                            .add_modifier(Modifier::BOLD),
                    ));
                    if let Some(ctx) = &entry.context {
                        if ctx != &task.key {
                            header_spans.push(Span::styled(
                                format!(" [{ctx}]"),
                                Style::default().fg(theme::PURPLE),
                            ));
                        }
                    }
                    let mut block_lines = vec![Line::from(header_spans)];
                    for note in &entry.notes {
                        let is_rework = note.contains("Reworked:");
                        let display_note = note
                            .trim_start_matches("🟡 ")
                            .trim_start_matches("↺ ")
                            .replace('*', "");
                        let (bullet, bullet_color, note_color) = if is_rework {
                            ("  ↺ ", theme::YELLOW, theme::YELLOW)
                        } else {
                            ("  • ", theme::DIM, theme::MUTED)
                        };
                        block_lines.push(Line::from(vec![
                            Span::styled(bullet, Style::default().fg(bullet_color)),
                            Span::styled(display_note, Style::default().fg(note_color)),
                        ]));
                    }
                    push_bordered_block(&mut content_lines, border_color, block_lines);
                    content_lines.push(Line::raw(""));
                }
            }
        }
    }

    let content_area = chunks[1];
    let content_block = Block::default().padding(Padding::uniform(1));
    let content_inner = content_block.inner(content_area);

    let total_lines = count_wrapped_lines(&content_lines, content_inner.width.max(1));
    let max_scroll = total_lines.saturating_sub(content_inner.height);
    let clamped_scroll = scroll.min(max_scroll);

    let mut attachment_rects = Vec::new();
    for (att_idx, line_idx) in attachment_line_indices {
        let row_y = count_wrapped_lines(&content_lines[..line_idx], content_inner.width.max(1));
        if row_y >= clamped_scroll {
            let screen_offset = row_y - clamped_scroll;
            if screen_offset < content_inner.height {
                attachment_rects.push((
                    att_idx,
                    Rect {
                        x: content_inner.x,
                        y: content_inner.y + screen_offset,
                        width: content_inner.width,
                        height: 1,
                    },
                ));
            }
        }
    }

    // Compute screen positions before moving `content_lines` into `Paragraph`.
    let resolved_inline_slots: Vec<(usize, String, u16, u16)> = inline_slots
        .into_iter()
        .map(|slot| {
            let slot_top = count_wrapped_lines(&content_lines[..slot.line_idx], content_inner.width.max(1));
            (slot.att_idx, slot.cache_key, slot_top, slot.height)
        })
        .collect();

    let para = Paragraph::new(content_lines)
        .wrap(Wrap { trim: false })
        .block(content_block)
        .scroll((clamped_scroll, 0));
    frame.render_widget(para, content_area);

    let mut inline_image_rects = Vec::new();
    if let Some(ctx) = inline_media.as_mut() {
        let viewport_bottom = clamped_scroll.saturating_add(content_inner.height);
        for (att_idx, cache_key, slot_top, slot_h) in resolved_inline_slots {
            if slot_h == 0 || content_inner.width == 0 || content_inner.height == 0 {
                continue;
            }
            let slot_bottom = slot_top.saturating_add(slot_h);
            let vis_top = slot_top.max(clamped_scroll);
            let vis_bottom = slot_bottom.min(viewport_bottom);
            if vis_top >= vis_bottom {
                continue;
            }
            let vis_h = vis_bottom - vis_top;
            let render_rect = Rect {
                x: content_inner.x,
                y: content_inner.y + (vis_top - clamped_scroll),
                width: content_inner.width,
                height: vis_h,
            };
            if let Some(Ok(preview)) = ctx.previews.get_mut(&cache_key) {
                inline_image_rects.push((att_idx, render_rect));
                let image_widget = StatefulImage::default();
                if vis_top == slot_top && vis_bottom == slot_bottom {
                    frame.render_stateful_widget(image_widget, render_rect, &mut preview.protocol);
                } else {
                    let clip_top = vis_top - slot_top;
                    let proto = preview.cropped_protocol(
                        ctx.picker,
                        content_inner.width,
                        slot_h,
                        clip_top,
                        vis_h,
                    );
                    frame.render_stateful_widget(image_widget, render_rect, proto);
                }
            }
        }
    }

    DetailRenderResult {
        content_area,
        tab_rects,
        attachment_rects,
        inline_image_rects,
        max_scroll,
    }
}
