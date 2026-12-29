use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, ListState, Padding, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

use crate::types::{TaskRecord, TicketRelation};
use crate::ui::format::{
    agent_state_color, ci_summary_badge, pr_summary_badge, task_marker, truncate, truncate_width,
};
use crate::ui::theme;

fn push_spaced_span(spans: &mut Vec<Span<'static>>, text: String, style: Style) {
    if !spans.is_empty() {
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled(text, style));
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| s.content.width()).sum()
}

pub fn render_task_list(
    frame: &mut Frame,
    area: Rect,
    tasks: &[TaskRecord],
    selected_idx: Option<usize>,
    list_state: &mut ListState,
    current_user: &str,
) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::BORDER))
        .style(Style::default().bg(theme::PANEL_BG))
        .padding(Padding::horizontal(1))
        .title(Span::styled(
            format!(" Tasks ({}) ", tasks.len()),
            Style::default().fg(theme::ACCENT),
        ));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if tasks.is_empty() {
        let empty = Paragraph::new(Line::styled(
            "No matching tasks.",
            Style::default().fg(theme::MUTED),
        ));
        let padded = Rect {
            x: inner.x.saturating_add(1),
            y: inner.y.saturating_add(1),
            width: inner.width.saturating_sub(2),
            height: inner.height.saturating_sub(2),
        };
        frame.render_widget(empty, padded);
        list_state.select(None);
        return inner;
    }

    list_state.select(selected_idx);

    let row_width = inner.width as usize;
    let items: Vec<ListItem<'static>> = tasks
        .iter()
        .enumerate()
        .map(|(idx, task)| {
            let is_selected = selected_idx == Some(idx);
            let row_bg = if is_selected {
                theme::SELECTED_BG
            } else {
                theme::PANEL_BG
            };

            let (marker_sym, marker_color) = task_marker(task);
            let mut line1_left: Vec<Span<'static>> = Vec::new();
            line1_left.push(Span::raw(" "));
            line1_left.push(Span::styled(
                marker_sym.to_string(),
                Style::default().fg(marker_color).add_modifier(Modifier::BOLD),
            ));
            line1_left.push(Span::raw(" "));
            line1_left.push(Span::styled(
                task.key.clone(),
                Style::default()
                    .fg(if is_selected { theme::TEXT } else { theme::ACCENT })
                    .add_modifier(Modifier::BOLD),
            ));

            let version_pills: String = task
                .worktrees
                .iter()
                .map(|wt| wt.version.as_deref().unwrap_or("trunk"))
                .take(4)
                .collect::<Vec<_>>()
                .join(" ");
            if !version_pills.is_empty() {
                line1_left.push(Span::raw(" "));
                line1_left.push(Span::styled(
                    version_pills,
                    Style::default().fg(theme::MUTED),
                ));
            }

            let dirty_count: usize = task
                .worktrees
                .iter()
                .map(|wt| wt.dirty_files + wt.untracked_files)
                .sum();
            if dirty_count > 0 {
                line1_left.push(Span::raw(" "));
                line1_left.push(Span::styled(
                    format!("*{dirty_count}"),
                    Style::default().fg(theme::YELLOW),
                ));
            }

            let mut line1_right: Vec<Span<'static>> = Vec::new();
            if !task.unread_comments.is_empty() {
                push_spaced_span(
                    &mut line1_right,
                    format!("+{}c", task.unread_comments.len()),
                    Style::default().fg(theme::YELLOW),
                );
            }
            if task.status_changed {
                push_spaced_span(
                    &mut line1_right,
                    "Δst".to_string(),
                    Style::default().fg(theme::YELLOW),
                );
            }
            if let Some((label, color)) = pr_summary_badge(&task.pull_requests) {
                push_spaced_span(
                    &mut line1_right,
                    label.to_string(),
                    Style::default().fg(color),
                );
            }
            if let Some((label, color)) = ci_summary_badge(&task.jenkins_builds) {
                push_spaced_span(
                    &mut line1_right,
                    label.to_string(),
                    Style::default().fg(color),
                );
            }
            if let Some(state) = task.highest_agent_state {
                push_spaced_span(
                    &mut line1_right,
                    format!("@{}", state.as_str()),
                    Style::default().fg(agent_state_color(Some(state))),
                );
            }
            if !task.sessions.is_empty() {
                push_spaced_span(
                    &mut line1_right,
                    format!("[{}s]", task.sessions.len()),
                    Style::default().fg(theme::GREEN),
                );
            }
            if !line1_right.is_empty() {
                line1_right.push(Span::raw(" "));
            }

            let right_w = spans_width(&line1_right);
            if !task.assignee.is_empty() {
                let left_w = spans_width(&line1_left);
                let reserve = if right_w > 0 { right_w + 2 } else { 2 };
                let avail = row_width.saturating_sub(left_w).saturating_sub(reserve);
                if avail >= 4 {
                    let is_self = task.relations.contains(&TicketRelation::Assigned)
                        || (!current_user.is_empty()
                            && task.assignee.eq_ignore_ascii_case(current_user));
                    let assignee_color = if is_self {
                        theme::CYAN
                    } else {
                        theme::PURPLE
                    };
                    line1_left.push(Span::raw(" "));
                    line1_left.push(Span::styled(
                        truncate_width(&format!("@{}", task.assignee), avail.min(19)),
                        Style::default().fg(assignee_color),
                    ));
                }
            }

            let left_w = spans_width(&line1_left);
            let mut line1_spans = line1_left;
            if row_width > left_w + right_w {
                line1_spans.push(Span::raw(" ".repeat(row_width - left_w - right_w)));
                line1_spans.extend(line1_right);
            } else if right_w > 0 && row_width > left_w + 1 {
                line1_spans.push(Span::raw(" "));
                line1_spans.extend(line1_right);
            }

            // Line 2: 2-char indent + truncated summary + right-aligned status
            let status_text = truncate(&task.status, 16);
            let status_w = status_text.width();
            let prefix_indent = "   "; // 1 left pad + 2 indent
            let avail_summary = row_width
                .saturating_sub(prefix_indent.len())
                .saturating_sub(status_w)
                .saturating_sub(3);
            let summary_text = truncate_width(&task.summary, avail_summary);
            let summary_w = summary_text.width();
            let gap = row_width
                .saturating_sub(prefix_indent.len() + summary_w + status_w + 1)
                .max(1);

            let line2 = Line::from(vec![
                Span::raw(prefix_indent),
                Span::styled(
                    summary_text,
                    Style::default().fg(if is_selected { theme::TEXT } else { theme::MUTED }),
                ),
                Span::raw(" ".repeat(gap)),
                Span::styled(
                    status_text,
                    Style::default().fg(if task.status_changed {
                        theme::YELLOW
                    } else {
                        theme::DIM
                    }),
                ),
                Span::raw(" "),
            ]);

            ListItem::new(vec![Line::from(line1_spans), line2]).style(Style::default().bg(row_bg))
        })
        .collect();

    let list = List::new(items);
    frame.render_stateful_widget(list, inner, list_state);
    inner
}
