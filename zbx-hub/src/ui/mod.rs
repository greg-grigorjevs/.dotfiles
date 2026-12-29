pub mod format;
pub mod markdown;
pub mod task_detail;
pub mod task_list;
pub mod theme;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::{self, Stdout};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, ListState, Padding, Paragraph};
use ratatui::Frame;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::StatefulImage;
use image::imageops::FilterType;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthStr;

use crate::actions::{
    close_task_session, ensure_attachment_preview_image, focus_task_workspace,
    load_supported_versions, open_app_for_task, open_attachment, open_lazygit_for_task,
    open_or_focus_url,
    run_zb_worktree_versions, worktree_version_options, AttachmentOpenMode,
};
use crate::agent_log::{AgentLogCache, AgentLogEntry};
use crate::config::HubConfig;
use crate::db::{get_kv, mark_task_read, open_db, set_kv, touch_task_interacted};
use crate::fuzzy::score_task;
use crate::sync::{build_snapshot, sync_all};
use crate::types::{now_ms, AgentState, HubSnapshot, TaskRecord, TicketAttachment, TicketRelation};
use crate::ui::format::{format_relative_time, truncate_width};
use crate::ui::task_detail::{render_task_detail, DetailTab, InlineMediaCtx};
use crate::ui::task_list::render_task_list;

const UI_STATE_KV_KEY: &str = "ui_state";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterMode {
    #[default]
    All,
    Attention,
    Assigned,
    Review,
    Watched,
    Local,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortMode {
    #[default]
    Attention,
    Recent,
}

impl SortMode {
    pub fn next(self) -> Self {
        match self {
            Self::Attention => Self::Recent,
            Self::Recent => Self::Attention,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Attention => "attention",
            Self::Recent => "recent",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct PersistedUiState {
    query: String,
    filter_mode: FilterMode,
    sort_mode: SortMode,
    active_tab: DetailTab,
    selected_key: Option<String>,
    selected_version_index: usize,
    detail_scroll: u16,
    list_offset: usize,
}

impl FilterMode {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Attention,
            Self::Attention => Self::Assigned,
            Self::Assigned => Self::Review,
            Self::Review => Self::Watched,
            Self::Watched => Self::Local,
            Self::Local => Self::All,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Attention => "attention",
            Self::Assigned => "assigned",
            Self::Review => "review",
            Self::Watched => "watched",
            Self::Local => "local",
        }
    }

    pub fn matches(self, task: &TaskRecord) -> bool {
        match self {
            Self::All => true,
            Self::Attention => task.needs_attention,
            Self::Assigned => task.relations.contains(&TicketRelation::Assigned),
            Self::Review => task.relations.contains(&TicketRelation::Review),
            Self::Watched => task.relations.contains(&TicketRelation::Watched),
            Self::Local => !task.worktrees.is_empty() || !task.sessions.is_empty(),
        }
    }
}

pub enum AppEvent {
    SyncDone {
        result: Result<HubSnapshot, String>,
        manual: bool,
    },
    ActionDone {
        message: String,
        is_error: bool,
        trigger_sync: bool,
    },
    AttachmentPreviewLoaded {
        cache_key: String,
        result: Result<image::DynamicImage, String>,
    },
    WorktreeProgress {
        ticket_key: String,
        line: String,
    },
    WorktreeDone {
        ticket_key: String,
        result: Result<(), String>,
    },
}

pub struct WorktreePickerState {
    pub ticket_key: String,
    pub versions: Vec<String>,
    pub from_supported_fallback: bool,
    pub selected_index: usize,
    pub checked: HashSet<usize>,
    pub running: bool,
    pub logs: Vec<String>,
    pub error: Option<String>,
}

struct Toast {
    message: String,
    is_error: bool,
    expires_at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CroppedPreviewKey {
    avail_w: u16,
    full_h: u16,
    clip_top: u16,
    vis_h: u16,
}

pub struct CachedPreview {
    pub protocol: StatefulProtocol,
    pub source: image::DynamicImage,
    pub width: u32,
    pub height: u32,
    cropped: Option<(CroppedPreviewKey, StatefulProtocol)>,
}

impl CachedPreview {
    pub fn new(picker: &Picker, image: image::DynamicImage) -> Self {
        let width = image.width();
        let height = image.height();
        let protocol = picker.new_resize_protocol(image.clone());
        Self {
            protocol,
            source: image,
            width,
            height,
            cropped: None,
        }
    }

    pub fn cropped_protocol(
        &mut self,
        picker: &Picker,
        avail_w: u16,
        full_h: u16,
        clip_top: u16,
        vis_h: u16,
    ) -> &mut StatefulProtocol {
        let key = CroppedPreviewKey {
            avail_w,
            full_h,
            clip_top,
            vis_h,
        };
        let needs_rebuild = !matches!(&self.cropped, Some((k, _)) if *k == key);
        if needs_rebuild {
            let (fw, fh) = picker.font_size();
            let fw = fw.max(1) as u32;
            let fh = fh.max(1) as u32;
            let target_w_px = (avail_w as u32).saturating_mul(fw).max(1);
            let target_h_px = (full_h as u32).saturating_mul(fh).max(1);
            let resized = self
                .source
                .resize(target_w_px, target_h_px, FilterType::Triangle);
            let crop_y = (clip_top as u32).saturating_mul(fh).min(resized.height());
            let crop_h = (vis_h as u32)
                .saturating_mul(fh)
                .min(resized.height().saturating_sub(crop_y))
                .max(1);
            let cropped = resized.crop_imm(0, crop_y, resized.width().max(1), crop_h);
            let proto = picker.new_resize_protocol(cropped);
            self.cropped = Some((key, proto));
        }
        &mut self.cropped.as_mut().expect("cropped preview populated").1
    }
}

pub struct AppState {
    pub snapshot: HubSnapshot,
    pub current_user: String,
    pub query: String,
    pub search_focused: bool,
    pub filter_mode: FilterMode,
    pub sort_mode: SortMode,
    pub active_tab: DetailTab,
    pub selected_key: Option<String>,
    pub selected_version_index: usize,
    pub detail_scroll: u16,
    pub detail_max_scroll: u16,
    pub syncing: bool,
    pub now_ms_val: i64,
    toast: Option<Toast>,
    pub list_state: ListState,
    pub list_inner: Rect,
    pub detail_content_area: Rect,
    pub tab_rects: [(DetailTab, Rect); 3],
    pub attachment_rects: Vec<(usize, Rect)>,
    pub inline_image_rects: Vec<(usize, Rect)>,
    pub attachment_picker_open: bool,
    pub attachment_picker_index: usize,
    pub attachment_picker_zoomed: bool,
    pub image_picker: Picker,
    pub attachment_preview_cache: HashMap<String, Result<CachedPreview, String>>,
    pub attachment_preview_inflight: HashSet<String>,
    pub worktree_picker: Option<WorktreePickerState>,
    pub agent_log_cache: AgentLogCache,
    pub should_quit: bool,
}

impl AppState {
    pub fn new(snapshot: HubSnapshot) -> Self {
        let initial_key = snapshot.tasks.first().map(|t| t.key.clone());
        Self {
            snapshot,
            current_user: String::new(),
            query: String::new(),
            search_focused: false,
            filter_mode: FilterMode::All,
            sort_mode: SortMode::Attention,
            active_tab: DetailTab::Overview,
            selected_key: initial_key,
            selected_version_index: 0,
            detail_scroll: 0,
            detail_max_scroll: 0,
            syncing: false,
            now_ms_val: now_ms(),
            toast: None,
            list_state: ListState::default(),
            list_inner: Rect::default(),
            detail_content_area: Rect::default(),
            tab_rects: [
                (DetailTab::Overview, Rect::default()),
                (DetailTab::Code, Rect::default()),
                (DetailTab::Sessions, Rect::default()),
            ],
            attachment_rects: Vec::new(),
            inline_image_rects: Vec::new(),
            attachment_picker_open: false,
            attachment_picker_index: 0,
            attachment_picker_zoomed: false,
            image_picker: Picker::from_fontsize((8, 16)),
            attachment_preview_cache: HashMap::new(),
            attachment_preview_inflight: HashSet::new(),
            worktree_picker: None,
            agent_log_cache: AgentLogCache::default(),
            should_quit: false,
        }
    }

    fn persisted_state(&self) -> PersistedUiState {
        PersistedUiState {
            query: self.query.clone(),
            filter_mode: self.filter_mode,
            sort_mode: self.sort_mode,
            active_tab: self.active_tab,
            selected_key: self.selected_key.clone(),
            selected_version_index: self.selected_version_index,
            detail_scroll: self.detail_scroll,
            list_offset: self.list_state.offset(),
        }
    }

    fn apply_persisted_state(&mut self, persisted: PersistedUiState) {
        self.query = persisted.query;
        self.filter_mode = persisted.filter_mode;
        self.sort_mode = persisted.sort_mode;
        self.active_tab = persisted.active_tab;

        let filtered = self.filtered_tasks();
        if let Some(key) = persisted.selected_key {
            if let Some(task) = filtered.iter().find(|t| t.key == key) {
                self.selected_key = Some(key);
                let max_ver = task.worktrees.len().saturating_sub(1);
                self.selected_version_index = persisted.selected_version_index.min(max_ver);
                self.detail_scroll = persisted.detail_scroll;
                *self.list_state.offset_mut() = persisted.list_offset;
                return;
            }
        }

        self.selected_key = filtered
            .first()
            .or_else(|| self.snapshot.tasks.first())
            .map(|t| t.key.clone());
        self.selected_version_index = 0;
        self.detail_scroll = 0;
        *self.list_state.offset_mut() = 0;
    }

    pub fn select_ticket_key(&mut self, raw_key: &str) -> bool {
        let key = raw_key.trim().to_uppercase();
        if key.is_empty() || !self.snapshot.tasks.iter().any(|t| t.key == key) {
            return false;
        }
        if !self.filtered_tasks().iter().any(|t| t.key == key) {
            self.query.clear();
            self.search_focused = false;
            self.filter_mode = FilterMode::All;
        }
        self.selected_key = Some(key);
        self.selected_version_index = 0;
        self.detail_scroll = 0;
        self.attachment_picker_open = false;
        self.worktree_picker = None;
        true
    }

    pub fn show_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
    }

    pub fn expire_toast(&mut self) {
        if let Some(t) = &self.toast {
            if Instant::now() >= t.expires_at {
                self.toast = None;
            }
        }
    }

    pub fn filtered_tasks(&self) -> Vec<TaskRecord> {
        let q = self.query.trim();
        let base: Vec<&TaskRecord> = self
            .snapshot
            .tasks
            .iter()
            .filter(|t| self.filter_mode.matches(t))
            .collect();

        if q.is_empty() {
            let mut items: Vec<TaskRecord> = base.into_iter().cloned().collect();
            if self.sort_mode == SortMode::Recent {
                items.sort_by(|a, b| {
                    (b.last_worked_at_ms > 0)
                        .cmp(&(a.last_worked_at_ms > 0))
                        .then_with(|| b.last_worked_at_ms.cmp(&a.last_worked_at_ms))
                        .then_with(|| b.is_active_work.cmp(&a.is_active_work))
                        .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
                        .then_with(|| a.key.cmp(&b.key))
                });
            }
            return items;
        }

        let mut scored: Vec<(&TaskRecord, i32)> = base
            .into_iter()
            .filter_map(|task| score_task(q, task).map(|s| (task, s)))
            .collect();

        scored.sort_by(|(a_task, a_score), (b_task, b_score)| {
            b_score
                .cmp(a_score)
                .then_with(|| b_task.attention_priority.cmp(&a_task.attention_priority))
                .then_with(|| b_task.updated_at_ms.cmp(&a_task.updated_at_ms))
        });

        scored.into_iter().map(|(t, _)| t.clone()).collect()
    }

    pub fn selected_task_in<'a>(&self, list: &'a [TaskRecord]) -> Option<(usize, &'a TaskRecord)> {
        if list.is_empty() {
            return None;
        }
        if let Some(key) = &self.selected_key {
            if let Some((idx, t)) = list.iter().enumerate().find(|(_, t)| &t.key == key) {
                return Some((idx, t));
            }
        }
        Some((0, &list[0]))
    }

    pub fn select_task_at(&mut self, list: &[TaskRecord], idx: usize) {
        if let Some(task) = list.get(idx) {
            if self.selected_key.as_deref() != Some(task.key.as_str()) {
                self.selected_key = Some(task.key.clone());
                self.selected_version_index = 0;
                self.detail_scroll = 0;
            }
        }
    }

    pub fn select_first_filtered(&mut self) {
        let list = self.filtered_tasks();
        if !list.is_empty() {
            self.select_task_at(&list, 0);
        }
        self.detail_scroll = 0;
        *self.list_state.offset_mut() = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        let list = self.filtered_tasks();
        if list.is_empty() {
            return;
        }
        let cur_idx = self
            .selected_task_in(&list)
            .map(|(i, _)| i)
            .unwrap_or(0) as isize;
        let max_idx = (list.len() - 1) as isize;
        let next_idx = (cur_idx + delta).clamp(0, max_idx) as usize;
        self.select_task_at(&list, next_idx);
    }

    pub fn set_tab(&mut self, tab: DetailTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.detail_scroll = 0;
        }
    }

    pub fn scroll_detail(&mut self, delta: i32) {
        match delta.cmp(&0) {
            Ordering::Greater => {
                self.detail_scroll = self
                    .detail_scroll
                    .saturating_add(delta as u16)
                    .min(self.detail_max_scroll);
            }
            Ordering::Less => {
                self.detail_scroll = self.detail_scroll.saturating_sub((-delta) as u16);
            }
            Ordering::Equal => {}
        }
    }
}

pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(theme::PANEL_BG)), area);

    let show_search = state.search_focused || !state.query.is_empty();
    let constraints = if show_search {
        vec![
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(2),
        ]
    } else {
        vec![
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(2),
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let header_area = chunks[0];
    let (search_area, main_area, footer_area) = if show_search {
        (Some(chunks[1]), chunks[2], chunks[3])
    } else {
        (None, chunks[1], chunks[2])
    };

    render_header(frame, header_area, state);

    if let Some(s_area) = search_area {
        render_search_bar(frame, s_area, state);
    }

    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(42),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(main_area);

    let tasks = state.filtered_tasks();
    let selected = state.selected_task_in(&tasks).map(|(idx, t)| (idx, t.clone()));
    let selected_idx = selected.as_ref().map(|(idx, _)| *idx);
    let selected_task_ref = selected.as_ref().map(|(_, t)| t);

    state.list_inner = render_task_list(
        frame,
        main_chunks[0],
        &tasks,
        selected_idx,
        &mut state.list_state,
        &state.current_user,
    );

    let inline_media = if state.active_tab == DetailTab::Overview && !state.attachment_picker_open {
        selected_task_ref.map(|t| InlineMediaCtx {
            ticket_key: &t.key,
            previews: &mut state.attachment_preview_cache,
            picker: &state.image_picker,
        })
    } else {
        None
    };

    let selected_agent_logs: &[AgentLogEntry] = selected_task_ref
        .map(|t| state.agent_log_cache.get(&t.key))
        .unwrap_or(&[]);

    let detail_res = render_task_detail(
        frame,
        main_chunks[2],
        selected_task_ref,
        state.active_tab,
        state.selected_version_index,
        state.detail_scroll,
        state.now_ms_val,
        selected_agent_logs,
        inline_media,
    );
    state.detail_content_area = detail_res.content_area;
    state.tab_rects = detail_res.tab_rects;
    state.attachment_rects = detail_res.attachment_rects;
    state.inline_image_rects = detail_res.inline_image_rects;
    state.detail_max_scroll = detail_res.max_scroll;
    if state.detail_scroll > state.detail_max_scroll {
        state.detail_scroll = state.detail_max_scroll;
    }

    render_footer(frame, footer_area, state);

    if state.attachment_picker_open {
        render_attachment_picker(frame, area, selected_task_ref, state);
    }

    if let Some(picker) = &state.worktree_picker {
        render_worktree_picker(frame, area, picker);
    }
}

fn render_worktree_picker(frame: &mut Frame, area: Rect, picker: &WorktreePickerState) {
    let modal_w = area.width.saturating_sub(8).clamp(44, 78);
    let list_rows = (picker.versions.len() as u16).clamp(1, 8);
    let log_rows = if picker.running || picker.error.is_some() || !picker.logs.is_empty() {
        8u16
    } else {
        0u16
    };
    let modal_h = (list_rows + log_rows + 5 + u16::from(log_rows > 0))
        .min(area.height.saturating_sub(2))
        .max(8);
    let x = area.x + (area.width.saturating_sub(modal_w)) / 2;
    let y = area.y + (area.height.saturating_sub(modal_h)) / 2;
    let modal_area = Rect {
        x,
        y,
        width: modal_w,
        height: modal_h,
    };

    frame.render_widget(Clear, modal_area);

    let title_suffix = if picker.running {
        "Setting up…"
    } else if picker.error.is_some() {
        "Setup failed"
    } else if picker.from_supported_fallback {
        "No fix versions — supported"
    } else {
        "Fix Version/s"
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if picker.error.is_some() {
            theme::RED
        } else {
            theme::FOCUS_BORDER
        }))
        .style(Style::default().bg(theme::PANEL_BG))
        .padding(Padding::horizontal(1))
        .title(Span::styled(
            format!(" {} · {} ", picker.ticket_key, title_suffix),
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal_area);
    frame.render_widget(block, modal_area);

    let mut constraints = vec![Constraint::Length(list_rows)];
    if log_rows > 0 {
        constraints.push(Constraint::Length(1));
        constraints.push(Constraint::Min(1));
    } else {
        constraints.push(Constraint::Min(0));
    }
    constraints.push(Constraint::Length(1));

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    let mut list_lines: Vec<Line<'static>> = Vec::new();
    for (idx, ver) in picker.versions.iter().enumerate() {
        let is_sel = idx == picker.selected_index && !picker.running;
        let is_checked = picker.checked.contains(&idx);
        let bg = if is_sel {
            theme::SELECTED_BG
        } else {
            theme::PANEL_BG
        };
        let cursor = if is_sel { "▸ " } else { "  " };
        let check = if is_checked { "[x]" } else { "[ ]" };
        list_lines.push(Line::from(vec![
            Span::styled(
                format!("{cursor}{check} "),
                Style::default()
                    .fg(if is_checked { theme::GREEN } else { theme::DIM })
                    .bg(bg),
            ),
            Span::styled(
                ver.clone(),
                Style::default()
                    .fg(theme::TEXT)
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ]));
    }
    frame.render_widget(Paragraph::new(list_lines), rows[0]);

    if log_rows > 0 {
        let divider = "─".repeat(rows[1].width as usize);
        frame.render_widget(
            Paragraph::new(Line::styled(divider, Style::default().fg(theme::BORDER))),
            rows[1],
        );

        let log_area = rows[2];
        let max_lines = log_area.height as usize;
        let mut log_lines: Vec<Line<'static>> = picker
            .logs
            .iter()
            .map(|l| {
                Line::styled(
                    truncate_width(l, log_area.width as usize),
                    Style::default().fg(if l.starts_with('$') {
                        theme::CYAN
                    } else {
                        theme::MUTED
                    }),
                )
            })
            .collect();
        if let Some(err) = &picker.error {
            log_lines.push(Line::styled(
                truncate_width(err, log_area.width as usize),
                Style::default().fg(theme::RED).add_modifier(Modifier::BOLD),
            ));
        }
        let start = log_lines.len().saturating_sub(max_lines);
        frame.render_widget(Paragraph::new(log_lines[start..].to_vec()), log_area);
    }

    let footer_row = rows[rows.len() - 1];
    let hint = if picker.running {
        "Setting up worktree… (please wait)"
    } else if picker.error.is_some() {
        "Enter/Esc close"
    } else {
        "j/k move · Space toggle · a all · ⏎ create · Esc cancel"
    };
    frame.render_widget(
        Paragraph::new(Line::styled(
            truncate_width(hint, footer_row.width as usize),
            Style::default().fg(theme::DIM),
        )),
        footer_row,
    );
}

fn protocol_label(protocol: ProtocolType) -> &'static str {
    match protocol {
        ProtocolType::Kitty => "kitty",
        ProtocolType::Iterm2 => "iterm2",
        ProtocolType::Sixel => "sixel",
        ProtocolType::Halfblocks => "halfblocks",
    }
}

fn render_attachment_picker(
    frame: &mut Frame,
    area: Rect,
    task: Option<&TaskRecord>,
    state: &mut AppState,
) {
    let Some(task) = task else {
        return;
    };
    let attachments = task
        .ticket
        .as_ref()
        .map(|t| t.attachments.as_slice())
        .unwrap_or(&[]);
    if attachments.is_empty() {
        return;
    }

    let selected = state
        .attachment_picker_index
        .min(attachments.len().saturating_sub(1));
    let proto = protocol_label(state.image_picker.protocol_type());

    if state.attachment_picker_zoomed {
        let modal_area = area;
        let att = &attachments[selected];
        frame.render_widget(Clear, modal_area);
        let hint_text = "z/f unzoom · j/k move · ⏎ open · Space Quick Look · o browser · 1-9 jump · Esc back";
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme::FOCUS_BORDER))
            .style(Style::default().bg(theme::PANEL_BG))
            .title(Span::styled(
                format!(
                    " {} [{}/{}] {} · {} ",
                    task.key,
                    selected + 1,
                    attachments.len(),
                    att.filename,
                    att.format_size()
                ),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ))
            .title_top(
                Line::styled(format!(" {proto} "), Style::default().fg(theme::DIM))
                    .right_aligned(),
            )
            .title_bottom(Line::styled(
                format!(
                    " {} ",
                    truncate_width(hint_text, modal_area.width.saturating_sub(4) as usize)
                ),
                Style::default().fg(theme::DIM),
            ));
        let preview_area = block.inner(modal_area);
        frame.render_widget(block, modal_area);
        render_attachment_preview(frame, preview_area, &task.key, att, state);
        return;
    }

    let modal_w = area.width.saturating_sub(6).clamp(44, 120);
    let modal_h = area.height.saturating_sub(4).clamp(12, 42);
    let x = area.x + (area.width.saturating_sub(modal_w)) / 2;
    let y = area.y + (area.height.saturating_sub(modal_h)) / 2;
    let modal_area = Rect {
        x,
        y,
        width: modal_w,
        height: modal_h,
    };

    frame.render_widget(Clear, modal_area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::FOCUS_BORDER))
        .style(Style::default().bg(theme::PANEL_BG))
        .padding(Padding::horizontal(1))
        .title(Span::styled(
            format!(" {} Attachments ({}) ", task.key, attachments.len()),
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ))
        .title_top(
            Line::styled(
                format!(" {proto} "),
                Style::default().fg(theme::DIM),
            )
            .right_aligned(),
        );
    let inner = block.inner(modal_area);
    frame.render_widget(block, modal_area);

    let max_list_rows = (attachments.len() as u16).min(6).max(1);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(max_list_rows),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(inner);

    let list_height = rows[0].height as usize;
    let start = if list_height > 0 && selected >= list_height {
        selected - list_height + 1
    } else {
        0
    };

    let mut lines: Vec<Line<'static>> = Vec::new();
    for (idx, att) in attachments
        .iter()
        .enumerate()
        .skip(start)
        .take(list_height.max(1))
    {
        let is_sel = idx == selected;
        let bg = if is_sel {
            theme::SELECTED_BG
        } else {
            theme::PANEL_BG
        };
        let kind_color = match att.kind_label() {
            "IMG" => theme::GREEN,
            "VID" | "AUD" => theme::ORANGE,
            "PDF" => theme::RED,
            _ => theme::CYAN,
        };
        let prefix = if is_sel { "▸ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{prefix}[{}] ", idx + 1),
                Style::default()
                    .fg(if is_sel { theme::ACCENT } else { theme::DIM })
                    .bg(bg),
            ),
            Span::styled(
                format!("[{:<4}] ", att.kind_label()),
                Style::default()
                    .fg(kind_color)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                att.filename.clone(),
                Style::default()
                    .fg(theme::TEXT)
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(
                format!(
                    "  {} · {} · {}",
                    att.format_size(),
                    att.author,
                    format_relative_time(Some(att.created_ms), state.now_ms_val)
                ),
                Style::default().fg(theme::MUTED).bg(bg),
            ),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), rows[0]);

    let divider = "─".repeat(rows[1].width as usize);
    frame.render_widget(
        Paragraph::new(Line::styled(divider, Style::default().fg(theme::BORDER))),
        rows[1],
    );

    let preview_area = rows[2];
    render_attachment_preview(frame, preview_area, &task.key, &attachments[selected], state);

    frame.render_widget(
        Paragraph::new(Line::styled(
            truncate_width(
                "j/k move · z zoom · ⏎ open · Space Quick Look · o browser · 1-9 jump · Esc close",
                rows[3].width as usize,
            ),
            Style::default().fg(theme::DIM),
        )),
        rows[3],
    );
}

fn render_attachment_preview(
    frame: &mut Frame,
    preview_area: Rect,
    task_key: &str,
    attachment: &crate::types::TicketAttachment,
    state: &mut AppState,
) {
    if preview_area.height == 0 || preview_area.width == 0 {
        return;
    }
    let cache_key = attachment_cache_key(task_key, attachment);
    match state.attachment_preview_cache.get_mut(&cache_key) {
        Some(Ok(preview)) => {
            let image_widget = StatefulImage::default();
            frame.render_stateful_widget(image_widget, preview_area, &mut preview.protocol);
        }
        Some(Err(err)) => {
            let y = preview_area.y + preview_area.height.saturating_sub(2) / 2;
            let msg_area = Rect {
                x: preview_area.x,
                y,
                width: preview_area.width,
                height: preview_area.height.saturating_sub(y - preview_area.y).min(2),
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        truncate_width(err, preview_area.width as usize),
                        Style::default().fg(theme::MUTED),
                    ),
                    Line::styled(
                        "Press ⏎ to open or Space for Quick Look",
                        Style::default().fg(theme::DIM),
                    ),
                ])
                .centered(),
                msg_area,
            );
        }
        None => {
            let y = preview_area.y + preview_area.height / 2;
            let line_area = Rect {
                x: preview_area.x,
                y,
                width: preview_area.width,
                height: 1,
            };
            frame.render_widget(
                Paragraph::new(Line::styled(
                    "Loading preview…",
                    Style::default().fg(theme::MUTED),
                ))
                .centered(),
                line_area,
            );
        }
    }
}

fn render_header(frame: &mut Frame, area: Rect, state: &AppState) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme::BORDER))
        .style(Style::default().bg(theme::HEADER_BG))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let all = &state.snapshot.tasks;
    let total = all.len();
    let unread = all
        .iter()
        .filter(|t| !t.unread_comments.is_empty() || t.status_changed)
        .count();
    let reviews = all.iter().filter(|t| t.has_pending_review).count();
    let blocked = all
        .iter()
        .filter(|t| {
            matches!(
                t.highest_agent_state,
                Some(AgentState::Blocked | AgentState::Error)
            )
        })
        .count();

    let mut left_spans = vec![
        Span::styled(
            "zbx-hub",
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(format!("{total} tasks"), Style::default().fg(theme::MUTED)),
    ];
    if unread > 0 {
        left_spans.push(Span::raw("  "));
        left_spans.push(Span::styled(
            format!("{unread} unread"),
            Style::default().fg(theme::YELLOW),
        ));
    }
    if reviews > 0 {
        left_spans.push(Span::raw("  "));
        left_spans.push(Span::styled(
            format!("{reviews} reviews"),
            Style::default().fg(theme::ORANGE),
        ));
    }
    if blocked > 0 {
        left_spans.push(Span::raw("  "));
        left_spans.push(Span::styled(
            format!("{blocked} blocked"),
            Style::default().fg(theme::RED),
        ));
    }
    left_spans.push(Span::raw("  "));
    left_spans.push(Span::styled(
        format!("filter:{}", state.filter_mode.as_str()),
        Style::default().fg(theme::PURPLE),
    ));
    left_spans.push(Span::raw("  "));
    left_spans.push(Span::styled(
        format!("sort:{}", state.sort_mode.as_str()),
        Style::default().fg(if state.sort_mode == SortMode::Recent {
            theme::GREEN
        } else {
            theme::DIM
        }),
    ));

    let failed: Vec<&str> = state
        .snapshot
        .sync_statuses
        .iter()
        .filter(|s| !s.ok)
        .map(|s| s.source.as_str())
        .collect();

    let mut right_spans = Vec::new();
    if !failed.is_empty() {
        right_spans.push(Span::styled(
            format!("err:{}", failed.join(",")),
            Style::default().fg(theme::RED),
        ));
        right_spans.push(Span::raw("  "));
    }
    let sync_text = if state.syncing {
        "syncing…".to_string()
    } else {
        format!(
            "synced {}",
            format_relative_time(state.snapshot.last_sync_at, state.now_ms_val)
        )
    };
    right_spans.push(Span::styled(
        sync_text,
        Style::default().fg(if state.syncing {
            theme::YELLOW
        } else {
            theme::DIM
        }),
    ));

    let left_w: usize = left_spans.iter().map(|s| s.content.width()).sum();
    let right_w: usize = right_spans.iter().map(|s| s.content.width()).sum();
    let inner_w = inner.width as usize;

    let mut spans = left_spans;
    if inner_w > left_w + right_w {
        spans.push(Span::raw(" ".repeat(inner_w - left_w - right_w)));
        spans.extend(right_spans);
    } else if inner_w > left_w + 1 {
        spans.push(Span::raw(" "));
        spans.extend(right_spans);
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
}

fn render_search_bar(frame: &mut Frame, area: Rect, state: &AppState) {
    let border_color = if state.search_focused {
        theme::FOCUS_BORDER
    } else {
        theme::BORDER
    };
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme::PANEL_BG))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut spans = vec![
        Span::styled(
            "/",
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];

    if state.query.is_empty() {
        spans.push(Span::styled(
            "fuzzy search ticket, branch, PR, status, agent…",
            Style::default().fg(theme::DIM),
        ));
    } else {
        spans.push(Span::styled(
            state.query.clone(),
            Style::default().fg(theme::TEXT),
        ));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), inner);

    if state.search_focused && inner.width > 2 {
        let cursor_x = inner
            .x
            .saturating_add(2)
            .saturating_add(state.query.width() as u16)
            .min(inner.x + inner.width - 1);
        frame.set_cursor_position((cursor_x, inner.y));
    }
}

fn render_footer(frame: &mut Frame, area: Rect, state: &AppState) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(theme::BORDER))
        .style(Style::default().bg(theme::HEADER_BG))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let hint = if let Some(picker) = &state.worktree_picker {
        if picker.running {
            "setting up worktree…"
        } else if picker.error.is_some() {
            "Enter/Esc close"
        } else {
            "j/k move · Space toggle · a all · ⏎ create · Esc cancel"
        }
    } else if state.attachment_picker_open {
        if state.attachment_picker_zoomed {
            "z/f unzoom · j/k move · ⏎ open · Space Quick Look · o browser · 1-9 jump · Esc back"
        } else {
            "j/k move · z zoom · ⏎ open · Space Quick Look · o browser · 1-9 jump · Esc close"
        }
    } else if state.search_focused {
        "type to filter · ↑/↓ move · Tab/S-Tab tabs · Ctrl+d scroll · Ctrl+u clear · ⏎ open · Esc done"
    } else {
        "j/k move · / search · f filter · s sort · 1-3 tabs · a media · ⏎ open · v ver · l lazygit · o app · i jira · p pr · m read · x close · r sync · q quit"
    };
    let inner_w = inner.width as usize;

    let mut spans = Vec::new();
    if let Some(toast) = &state.toast {
        let toast_w = toast.message.width();
        let avail_hint = inner_w.saturating_sub(toast_w + 2);
        let hint_text = truncate_width(hint, avail_hint);
        let hint_w = hint_text.width();
        spans.push(Span::styled(hint_text, Style::default().fg(theme::DIM)));
        let gap = inner_w.saturating_sub(hint_w + toast_w).max(2);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled(
            toast.message.clone(),
            Style::default()
                .fg(if toast.is_error { theme::RED } else { theme::GREEN })
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::styled(
            truncate_width(hint, inner_w),
            Style::default().fg(theme::DIM),
        ));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
}

struct TerminalGuard {
    terminal: ratatui::Terminal<ratatui::backend::CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn init() -> io::Result<Self> {
        let mut terminal = ratatui::init();
        execute!(io::stdout(), EnableMouseCapture)?;
        terminal.clear()?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        ratatui::restore();
    }
}

fn spawn_sync(config: &HubConfig, tx: &mpsc::Sender<AppEvent>, state: &mut AppState, manual: bool) {
    if state.syncing {
        return;
    }
    state.syncing = true;
    let cfg = config.clone();
    let tx_clone = tx.clone();
    thread::spawn(move || {
        let result = open_db(&cfg.db_path).and_then(|mut sync_db| sync_all(&mut sync_db, &cfg));
        let _ = tx_clone.send(AppEvent::SyncDone { result, manual });
    });
}

fn spawn_task_action<F>(tx: &mpsc::Sender<AppEvent>, trigger_sync: bool, f: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let tx_clone = tx.clone();
    thread::spawn(move || {
        let event = match f() {
            Ok(message) => AppEvent::ActionDone {
                message,
                is_error: false,
                trigger_sync,
            },
            Err(err) => AppEvent::ActionDone {
                message: format!("Error: {err}"),
                is_error: true,
                trigger_sync: false,
            },
        };
        let _ = tx_clone.send(event);
    });
}

fn attachment_cache_key(ticket_key: &str, attachment: &TicketAttachment) -> String {
    format!("{ticket_key}:{}", attachment.id)
}

fn load_attachment_image(
    config: &HubConfig,
    ticket_key: &str,
    attachment: &TicketAttachment,
) -> Result<image::DynamicImage, String> {
    ensure_attachment_preview_image(config, ticket_key, attachment)
        .and_then(|path| image::open(&path).map_err(|e| format!("Failed to decode image: {e}")))
}

fn request_attachment_preview(
    state: &mut AppState,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
    ticket_key: &str,
    attachment: &TicketAttachment,
) {
    let cache_key = attachment_cache_key(ticket_key, attachment);
    if state.attachment_preview_cache.contains_key(&cache_key)
        || state.attachment_preview_inflight.contains(&cache_key)
    {
        return;
    }

    state.attachment_preview_inflight.insert(cache_key.clone());

    let cfg = config.clone();
    let tkey = ticket_key.to_string();
    let att = attachment.clone();
    let tx_clone = tx.clone();
    thread::spawn(move || {
        let result = load_attachment_image(&cfg, &tkey, &att);
        let _ = tx_clone.send(AppEvent::AttachmentPreviewLoaded { cache_key, result });
    });
}

fn prefetch_attachment_previews(
    state: &mut AppState,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
    ticket_key: &str,
    attachments: &[TicketAttachment],
    selected_idx: usize,
) {
    if let Some(selected) = attachments.get(selected_idx) {
        request_attachment_preview(state, config, tx, ticket_key, selected);
    }

    let mut queue: Vec<(String, TicketAttachment)> = Vec::new();
    for (idx, att) in attachments.iter().enumerate() {
        if idx == selected_idx {
            continue;
        }
        let cache_key = attachment_cache_key(ticket_key, att);
        if state.attachment_preview_cache.contains_key(&cache_key)
            || state.attachment_preview_inflight.contains(&cache_key)
        {
            continue;
        }
        state.attachment_preview_inflight.insert(cache_key.clone());
        queue.push((cache_key, att.clone()));
    }

    if queue.is_empty() {
        return;
    }

    let cfg = config.clone();
    let tkey = ticket_key.to_string();
    let tx_clone = tx.clone();
    thread::spawn(move || {
        for (cache_key, att) in queue {
            let result = load_attachment_image(&cfg, &tkey, &att);
            if tx_clone
                .send(AppEvent::AttachmentPreviewLoaded { cache_key, result })
                .is_err()
            {
                break;
            }
        }
    });
}

fn ensure_selected_media_prefetched(
    state: &mut AppState,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
) {
    if state.active_tab != DetailTab::Overview {
        return;
    }
    let Some(task_key) = state.selected_key.clone() else {
        return;
    };
    let media: Vec<TicketAttachment> = state
        .snapshot
        .tasks
        .iter()
        .find(|t| t.key == task_key)
        .and_then(|t| t.ticket.as_ref())
        .map(|t| {
            t.attachments
                .iter()
                .filter(|a| a.is_media())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if !media.is_empty() {
        prefetch_attachment_previews(state, config, tx, &task_key, &media, 0);
    }
}

fn close_attachment_picker(state: &mut AppState) {
    state.attachment_picker_open = false;
    state.attachment_picker_zoomed = false;
}

fn reload_from_db(db: &Connection, config: &HubConfig, state: &mut AppState) {
    state.now_ms_val = now_ms();
    state.agent_log_cache.refresh(&config.obsidian_vault);
    if let Ok(next) = build_snapshot(db, config) {
        state.snapshot = next;
        if state.selected_key.is_none() {
            state.selected_key = state.snapshot.tasks.first().map(|t| t.key.clone());
        }
    }
}

fn start_worktree_setup(
    state: &mut AppState,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
    ticket_key: String,
    versions: Vec<String>,
) {
    if let Some(picker) = &mut state.worktree_picker {
        picker.running = true;
        picker.logs.clear();
        picker.error = None;
    }

    let cfg = config.clone();
    let tx_clone = tx.clone();
    let key_for_thread = ticket_key.clone();
    thread::spawn(move || {
        let progress_tx = tx_clone.clone();
        let progress_key = key_for_thread.clone();
        let result = run_zb_worktree_versions(&cfg, &key_for_thread, &versions, move |line| {
            let _ = progress_tx.send(AppEvent::WorktreeProgress {
                ticket_key: progress_key.clone(),
                line,
            });
        });
        let _ = tx_clone.send(AppEvent::WorktreeDone {
            ticket_key: key_for_thread,
            result,
        });
    });
}

fn handle_key_event(
    key: KeyEvent,
    state: &mut AppState,
    db: &Connection,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
) {
    if key.kind == KeyEventKind::Release {
        return;
    }

    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);

    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        state.should_quit = true;
        return;
    }

    if let Some(picker) = state.worktree_picker.as_mut() {
        if picker.running {
            return;
        }
        if picker.error.is_some() {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                state.worktree_picker = None;
            }
            return;
        }
        let max_idx = picker.versions.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                state.worktree_picker = None;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                picker.selected_index = (picker.selected_index + 1).min(max_idx);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                picker.selected_index = picker.selected_index.saturating_sub(1);
            }
            KeyCode::Char(' ') | KeyCode::Tab => {
                let idx = picker.selected_index;
                if !picker.checked.remove(&idx) {
                    picker.checked.insert(idx);
                }
            }
            KeyCode::Char('a') => {
                if picker.checked.len() == picker.versions.len() {
                    picker.checked.clear();
                } else {
                    picker.checked = (0..picker.versions.len()).collect();
                }
            }
            KeyCode::Char(c @ '1'..='9') => {
                let idx = (c as usize) - ('1' as usize);
                if idx < picker.versions.len() {
                    picker.selected_index = idx;
                    if !picker.checked.remove(&idx) {
                        picker.checked.insert(idx);
                    }
                }
            }
            KeyCode::Enter => {
                let ticket_key = picker.ticket_key.clone();
                let mut selected_indices: Vec<usize> = if picker.checked.is_empty() {
                    vec![picker.selected_index]
                } else {
                    picker.checked.iter().copied().collect()
                };
                selected_indices.sort_unstable();
                let versions: Vec<String> = selected_indices
                    .into_iter()
                    .filter_map(|i| picker.versions.get(i).cloned())
                    .collect();
                if !versions.is_empty() {
                    let _ = touch_task_interacted(db, &ticket_key, now_ms());
                    reload_from_db(db, config, state);
                    start_worktree_setup(state, config, tx, ticket_key, versions);
                }
            }
            _ => {}
        }
        return;
    }

    if state.attachment_picker_open {
        let list = state.filtered_tasks();
        let selected_task = state.selected_task_in(&list).map(|(_, t)| t.clone());
        let attachments = selected_task
            .as_ref()
            .and_then(|t| t.ticket.as_ref())
            .map(|t| t.attachments.as_slice())
            .unwrap_or(&[]);
        if attachments.is_empty() {
            close_attachment_picker(state);
            return;
        }
        let max_idx = attachments.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => {
                if state.attachment_picker_zoomed {
                    state.attachment_picker_zoomed = false;
                } else {
                    close_attachment_picker(state);
                }
            }
            KeyCode::Char('q') | KeyCode::Char('a') => {
                close_attachment_picker(state);
            }
            KeyCode::Char('z') | KeyCode::Char('f') => {
                state.attachment_picker_zoomed = !state.attachment_picker_zoomed;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                state.attachment_picker_index =
                    (state.attachment_picker_index + 1).min(max_idx);
                if let (Some(task), Some(att)) = (
                    selected_task.as_ref(),
                    attachments.get(state.attachment_picker_index),
                ) {
                    request_attachment_preview(state, config, tx, &task.key, att);
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                state.attachment_picker_index =
                    state.attachment_picker_index.saturating_sub(1);
                if let (Some(task), Some(att)) = (
                    selected_task.as_ref(),
                    attachments.get(state.attachment_picker_index),
                ) {
                    request_attachment_preview(state, config, tx, &task.key, att);
                }
            }
            KeyCode::Enter => {
                if let (Some(task), Some(att)) = (
                    selected_task.as_ref(),
                    attachments.get(state.attachment_picker_index.min(max_idx)),
                ) {
                    let cfg = config.clone();
                    let tkey = task.key.clone();
                    let att = att.clone();
                    state.show_toast(format!("Opening {}…", att.filename), false);
                    spawn_task_action(tx, false, move || {
                        open_attachment(&cfg, &tkey, &att, AttachmentOpenMode::DefaultApp)
                    });
                }
            }
            KeyCode::Char(' ') => {
                if let (Some(task), Some(att)) = (
                    selected_task.as_ref(),
                    attachments.get(state.attachment_picker_index.min(max_idx)),
                ) {
                    let cfg = config.clone();
                    let tkey = task.key.clone();
                    let att = att.clone();
                    state.show_toast(format!("Loading {}…", att.filename), false);
                    spawn_task_action(tx, false, move || {
                        open_attachment(&cfg, &tkey, &att, AttachmentOpenMode::QuickLook)
                    });
                }
            }
            KeyCode::Char('o') => {
                if let (Some(task), Some(att)) = (
                    selected_task.as_ref(),
                    attachments.get(state.attachment_picker_index.min(max_idx)),
                ) {
                    let cfg = config.clone();
                    let tkey = task.key.clone();
                    let att = att.clone();
                    spawn_task_action(tx, false, move || {
                        open_attachment(&cfg, &tkey, &att, AttachmentOpenMode::Browser)
                    });
                }
            }
            KeyCode::Char(c @ '1'..='9') => {
                let idx = (c as usize) - ('1' as usize);
                if let (Some(task), Some(att)) = (selected_task.as_ref(), attachments.get(idx)) {
                    state.attachment_picker_index = idx;
                    request_attachment_preview(state, config, tx, &task.key, att);
                }
            }
            _ => {}
        }
        return;
    }

    if state.search_focused {
        match key.code {
            KeyCode::Esc => {
                state.search_focused = false;
                return;
            }
            KeyCode::Char('u') if ctrl => {
                if !state.query.is_empty() {
                    state.query.clear();
                    state.select_first_filtered();
                } else {
                    state.detail_scroll = 0;
                }
                return;
            }
            KeyCode::Backspace => {
                if state.query.pop().is_some() {
                    state.select_first_filtered();
                }
                return;
            }
            KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                state.query.push(c);
                state.select_first_filtered();
                return;
            }
            KeyCode::Down
            | KeyCode::Up
            | KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Enter => {}
            KeyCode::Char('d') if ctrl => {}
            _ => return,
        }
    }

    match key.code {
        KeyCode::Char('q') if !ctrl => {
            state.should_quit = true;
        }
        KeyCode::Char('/') if !ctrl => {
            state.search_focused = true;
        }
        KeyCode::Esc => {
            if !state.query.is_empty() {
                state.query.clear();
                state.detail_scroll = 0;
            }
        }
        KeyCode::Char('j') | KeyCode::Down if !ctrl => {
            state.move_selection(1);
        }
        KeyCode::Char('k') | KeyCode::Up if !ctrl => {
            state.move_selection(-1);
        }
        KeyCode::Char('g') if !ctrl => {
            let list = state.filtered_tasks();
            if !list.is_empty() {
                state.select_task_at(&list, 0);
            }
        }
        KeyCode::Char('G') if !ctrl => {
            let list = state.filtered_tasks();
            if !list.is_empty() {
                state.select_task_at(&list, list.len() - 1);
            }
        }
        KeyCode::Char('d') if ctrl => {
            state.scroll_detail(8);
        }
        KeyCode::Char('u') if ctrl => {
            state.scroll_detail(-8);
        }
        KeyCode::Char('f') if !ctrl => {
            state.filter_mode = state.filter_mode.next();
            state.detail_scroll = 0;
        }
        KeyCode::Char('s') if !ctrl => {
            state.sort_mode = state.sort_mode.next();
            state.detail_scroll = 0;
            state.show_toast(format!("Sort: {}", state.sort_mode.as_str()), false);
        }
        KeyCode::Char('1') if !ctrl => {
            state.set_tab(DetailTab::Overview);
        }
        KeyCode::Char('2') if !ctrl => {
            state.set_tab(DetailTab::Code);
        }
        KeyCode::Char('3') if !ctrl => {
            state.set_tab(DetailTab::Sessions);
        }
        KeyCode::Tab => {
            state.set_tab(state.active_tab.next());
        }
        KeyCode::BackTab => {
            state.set_tab(state.active_tab.prev());
        }
        KeyCode::Char('v') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                if task.worktrees.len() > 1 {
                    let next_idx = (state.selected_version_index + 1) % task.worktrees.len();
                    let branch = task.worktrees[next_idx].branch.clone();
                    state.selected_version_index = next_idx;
                    state.show_toast(format!("Version: {branch}"), false);
                }
            }
        }
        KeyCode::Enter => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                if task.worktrees.is_empty() && task.sessions.is_empty() {
                    let ticket_key = task.key.clone();
                    let supported = load_supported_versions();
                    let (versions, from_supported_fallback) =
                        worktree_version_options(&task.fix_versions, &supported);
                    if versions.is_empty() {
                        state.show_toast(
                            format!("No supported versions configured for {ticket_key}"),
                            true,
                        );
                    } else if versions.len() == 1 && !from_supported_fallback {
                        let _ = touch_task_interacted(db, &ticket_key, now_ms());
                        reload_from_db(db, config, state);
                        let single_versions = versions.clone();
                        state.worktree_picker = Some(WorktreePickerState {
                            ticket_key: ticket_key.clone(),
                            versions,
                            from_supported_fallback,
                            selected_index: 0,
                            checked: HashSet::from([0]),
                            running: true,
                            logs: Vec::new(),
                            error: None,
                        });
                        start_worktree_setup(state, config, tx, ticket_key, single_versions);
                    } else {
                        state.worktree_picker = Some(WorktreePickerState {
                            ticket_key,
                            versions,
                            from_supported_fallback,
                            selected_index: 0,
                            checked: HashSet::new(),
                            running: false,
                            logs: Vec::new(),
                            error: None,
                        });
                    }
                } else {
                    let task = task.clone();
                    let cfg = config.clone();
                    let ver_idx = state.selected_version_index;
                    spawn_task_action(tx, false, move || {
                        focus_task_workspace(&cfg, &task, ver_idx)
                    });
                }
            }
        }
        KeyCode::Char('l') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let task = task.clone();
                let cfg = config.clone();
                let ver_idx = state.selected_version_index;
                spawn_task_action(tx, false, move || open_lazygit_for_task(&cfg, &task, ver_idx));
            }
        }
        KeyCode::Char('i') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let url = task.jira_url.clone();
                let key = task.key.clone();
                spawn_task_action(tx, false, move || {
                    let focused = open_or_focus_url(&url)?;
                    Ok(if focused {
                        format!("Focused {key} tab")
                    } else {
                        format!("Opened {key} in browser")
                    })
                });
            }
        }
        KeyCode::Char('o') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let task = task.clone();
                let ver_idx = state.selected_version_index;
                spawn_task_action(tx, false, move || open_app_for_task(&task, ver_idx));
            }
        }
        KeyCode::Char('a') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let task_key = task.key.clone();
                let attachments = task
                    .ticket
                    .as_ref()
                    .map(|t| t.attachments.clone())
                    .unwrap_or_default();
                if !attachments.is_empty() {
                    state.attachment_picker_open = true;
                    state.attachment_picker_index = 0;
                    state.attachment_picker_zoomed = false;
                    prefetch_attachment_previews(state, config, tx, &task_key, &attachments, 0);
                } else {
                    state.show_toast(format!("No attachments for {task_key}"), false);
                }
            }
        }
        KeyCode::Char('p') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let task = task.clone();
                spawn_task_action(tx, false, move || {
                    let Some(pr) = task.pull_requests.first() else {
                        return Err(format!("No open PR for {}", task.key));
                    };
                    let focused = open_or_focus_url(&pr.url)?;
                    Ok(if focused {
                        format!("Focused PR #{} tab", pr.id)
                    } else {
                        format!("Opened PR #{}", pr.id)
                    })
                });
            }
        }
        KeyCode::Char('m') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let key = task.key.clone();
                if let Err(err) = mark_task_read(db, task, now_ms()) {
                    state.show_toast(format!("Error: {err}"), true);
                } else {
                    reload_from_db(db, config, state);
                    state.show_toast(format!("Marked {key} read"), false);
                }
            }
        }
        KeyCode::Char('x') if !ctrl => {
            let list = state.filtered_tasks();
            if let Some((_, task)) = state.selected_task_in(&list) {
                let task = task.clone();
                let cfg = config.clone();
                spawn_task_action(tx, true, move || {
                    let Some(session) = task.sessions.first() else {
                        return Err(format!("No active session for {}", task.key));
                    };
                    close_task_session(&cfg, &session.id)
                });
            }
        }
        KeyCode::Char('r') if !ctrl => {
            spawn_sync(config, tx, state, true);
        }
        _ => {}
    }
}

fn rect_contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

fn handle_mouse_event(
    mouse: MouseEvent,
    state: &mut AppState,
    config: &HubConfig,
    tx: &mpsc::Sender<AppEvent>,
) {
    let col = mouse.column;
    let row = mouse.row;

    if state.attachment_picker_open || state.worktree_picker.is_some() {
        return;
    }

    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if rect_contains(state.list_inner, col, row) {
                let rel_row = (row - state.list_inner.y) as usize;
                let idx = state.list_state.offset() + rel_row / 2;
                let list = state.filtered_tasks();
                state.select_task_at(&list, idx);
                return;
            }
            for (tab, rect) in state.tab_rects {
                if rect_contains(rect, col, row) {
                    state.set_tab(tab);
                    return;
                }
            }
            for (att_idx, rect) in &state.inline_image_rects {
                if rect_contains(*rect, col, row) {
                    let target_idx = *att_idx;
                    let list = state.filtered_tasks();
                    if let Some((_, task)) = state.selected_task_in(&list) {
                        let task_key = task.key.clone();
                        let attachments = task
                            .ticket
                            .as_ref()
                            .map(|t| t.attachments.clone())
                            .unwrap_or_default();
                        if target_idx < attachments.len() {
                            state.attachment_picker_open = true;
                            state.attachment_picker_index = target_idx;
                            state.attachment_picker_zoomed = true;
                            prefetch_attachment_previews(
                                state,
                                config,
                                tx,
                                &task_key,
                                &attachments,
                                target_idx,
                            );
                        }
                    }
                    return;
                }
            }
            for (att_idx, rect) in &state.attachment_rects {
                if rect_contains(*rect, col, row) {
                    let list = state.filtered_tasks();
                    if let Some((_, task)) = state.selected_task_in(&list) {
                        if let Some(att) = task
                            .ticket
                            .as_ref()
                            .and_then(|t| t.attachments.get(*att_idx))
                        {
                            let cfg = config.clone();
                            let tkey = task.key.clone();
                            let att = att.clone();
                            state.show_toast(format!("Opening {}…", att.filename), false);
                            spawn_task_action(tx, false, move || {
                                open_attachment(&cfg, &tkey, &att, AttachmentOpenMode::DefaultApp)
                            });
                        }
                    }
                    return;
                }
            }
        }
        MouseEventKind::ScrollDown => {
            if rect_contains(state.list_inner, col, row) {
                state.move_selection(1);
            } else if rect_contains(state.detail_content_area, col, row) {
                state.scroll_detail(3);
            }
        }
        MouseEventKind::ScrollUp => {
            if rect_contains(state.list_inner, col, row) {
                state.move_selection(-1);
            } else if rect_contains(state.detail_content_area, col, row) {
                state.scroll_detail(-3);
            }
        }
        _ => {}
    }
}

fn load_ui_state(db: &Connection) -> Option<PersistedUiState> {
    get_kv(db, UI_STATE_KV_KEY)
}

fn save_ui_state(db: &Connection, state: &AppState) -> Result<(), String> {
    set_kv(db, UI_STATE_KV_KEY, &state.persisted_state(), now_ms())
}

pub fn run_tui(
    db: &Connection,
    config: &HubConfig,
    initial_ticket: Option<&str>,
) -> Result<(), String> {
    let initial = build_snapshot(db, config)?;
    let mut state = AppState::new(initial);
    state.current_user = config.jira_user.clone();
    state.agent_log_cache.refresh(&config.obsidian_vault);
    if let Some(persisted) = load_ui_state(db) {
        state.apply_persisted_state(persisted);
    }
    let mut pending_ticket = initial_ticket
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());
    if let Some(ref key) = pending_ticket {
        if state.select_ticket_key(key) {
            state.show_toast(format!("Opened {key}"), false);
            pending_ticket = None;
        } else {
            state.show_toast(format!("{key} not in cache yet — syncing..."), false);
        }
    }
    let select_ticket_path = config.db_path.parent().map(|p| p.join("select-ticket"));
    let mut guard = TerminalGuard::init().map_err(|e| format!("Failed to init terminal: {e}"))?;
    if let Ok(picker) = Picker::from_query_stdio() {
        state.image_picker = picker;
    }

    let (tx, rx) = mpsc::channel::<AppEvent>();

    let needs_initial_sync = pending_ticket.is_some()
        || match state.snapshot.last_sync_at {
            None => true,
            Some(ts) => now_ms() - ts > config.sync_interval_ms as i64,
        };
    if needs_initial_sync {
        spawn_sync(config, &tx, &mut state, false);
    }

    let mut last_db_refresh = Instant::now();
    let mut last_sync_tick = Instant::now();
    let sync_interval = Duration::from_millis(config.sync_interval_ms);

    loop {
        state.expire_toast();
        ensure_selected_media_prefetched(&mut state, config, &tx);
        guard
            .terminal
            .draw(|frame| render(frame, &mut state))
            .map_err(|e| format!("Draw failed: {e}"))?;

        while let Ok(ev) = rx.try_recv() {
            match ev {
                AppEvent::SyncDone { result, manual } => {
                    state.syncing = false;
                    state.now_ms_val = now_ms();
                    match result {
                        Ok(next) => {
                            let count = next.tasks.len();
                            state.snapshot = next;
                            if let Some(ref key) = pending_ticket {
                                if state.select_ticket_key(key) {
                                    state.show_toast(format!("Opened {key}"), false);
                                    pending_ticket = None;
                                }
                            }
                            if state.selected_key.is_none() {
                                state.selected_key =
                                    state.snapshot.tasks.first().map(|t| t.key.clone());
                            }
                            if manual {
                                state.show_toast(format!("Synced {count} tasks"), false);
                            }
                        }
                        Err(err) => {
                            state.show_toast(format!("Sync failed: {err}"), true);
                        }
                    }
                }
                AppEvent::ActionDone {
                    message,
                    is_error,
                    trigger_sync,
                } => {
                    state.show_toast(message, is_error);
                    if trigger_sync {
                        spawn_sync(config, &tx, &mut state, false);
                    }
                }
                AppEvent::AttachmentPreviewLoaded { cache_key, result } => {
                    state.attachment_preview_inflight.remove(&cache_key);
                    let entry = result.map(|img| CachedPreview::new(&state.image_picker, img));
                    state.attachment_preview_cache.insert(cache_key, entry);
                }
                AppEvent::WorktreeProgress { ticket_key, line } => {
                    if let Some(picker) = state.worktree_picker.as_mut() {
                        if picker.ticket_key == ticket_key {
                            picker.logs.push(line);
                        }
                    }
                }
                AppEvent::WorktreeDone { ticket_key, result } => {
                    match result {
                        Ok(()) => {
                            if state
                                .worktree_picker
                                .as_ref()
                                .is_some_and(|p| p.ticket_key == ticket_key)
                            {
                                state.worktree_picker = None;
                            }
                            state.show_toast(format!("Worktree ready for {ticket_key}"), false);
                            reload_from_db(db, config, &mut state);
                            spawn_sync(config, &tx, &mut state, false);
                        }
                        Err(err) => {
                            if let Some(picker) = state.worktree_picker.as_mut() {
                                if picker.ticket_key == ticket_key {
                                    picker.running = false;
                                    picker.error = Some(err.clone());
                                }
                            }
                            state.show_toast(err, true);
                        }
                    }
                }
            }
        }

        if let Some(ref path) = select_ticket_path {
            if let Ok(raw) = std::fs::read_to_string(path) {
                let _ = std::fs::remove_file(path);
                let key = raw.trim().to_uppercase();
                if !key.is_empty() {
                    if state.select_ticket_key(&key) {
                        state.show_toast(format!("Opened {key}"), false);
                        pending_ticket = None;
                    } else {
                        pending_ticket = Some(key.clone());
                        state.show_toast(format!("{key} not in cache yet — syncing..."), false);
                        spawn_sync(config, &tx, &mut state, false);
                    }
                }
            }
        }

        if last_db_refresh.elapsed() >= Duration::from_secs(3) {
            reload_from_db(db, config, &mut state);
            last_db_refresh = Instant::now();
        }

        if last_sync_tick.elapsed() >= sync_interval {
            spawn_sync(config, &tx, &mut state, false);
            last_sync_tick = Instant::now();
        }

        let poll_timeout = if !state.attachment_preview_inflight.is_empty()
            || state.worktree_picker.as_ref().is_some_and(|p| p.running)
        {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(100)
        };
        if event::poll(poll_timeout).map_err(|e| format!("Event poll failed: {e}"))? {
            match event::read().map_err(|e| format!("Event read failed: {e}"))? {
                Event::Key(key) => handle_key_event(key, &mut state, db, config, &tx),
                Event::Mouse(mouse) => handle_mouse_event(mouse, &mut state, config, &tx),
                Event::Resize(_, _) => {}
                _ => {}
            }
        }

        if state.should_quit {
            break;
        }
    }

    let _ = save_ui_state(db, &state);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::Duration;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;
    use ratatui::Terminal;
    use rusqlite::Connection;

    use crate::config::HubConfig;
    use crate::types::{
        AgentSource, AgentState, AgentStatus, BuildResult, HubSnapshot, JenkinsBuildInfo,
        JenkinsJobName, PullRequestInfo, SourceSyncStatus, StatusChange, TaskRecord,
        Ticket, TicketComment, TicketRelation, WorkspaceSession, WorktreeInfo,
    };
    use crate::types::DataSource;
    use crate::ui::theme;

    use super::{handle_key_event, render, AppEvent, AppState, DetailTab};

    fn sample_snapshot() -> HubSnapshot {
        let ticket = Ticket {
            key: "ZBX-28001".to_string(),
            summary: "Fix graph legend overlap in dashboard widget".to_string(),
            status: "In Progress".to_string(),
            issue_type: "Problem report".to_string(),
            priority: "Major".to_string(),
            assignee: "ggrigorjevs".to_string(),
            fix_versions: vec!["7.0".to_string(), "8.0".to_string()],
            affected_versions: vec!["6.0".to_string(), "7.0".to_string()],
            is_assigned: true,
            is_watched: false,
            created_at: "2026-12-10T10:00:00.000+0200".to_string(),
            updated_at: "2026-12-18T10:00:00.000+0200".to_string(),
            details_updated_at: Some("2026-12-18T10:00:00.000+0200".to_string()),
            description: "Detailed description of the problem.".to_string(),
            comments: vec![TicketComment {
                id: "102".to_string(),
                author: "reviewer".to_string(),
                author_display_name: "Reviewer".to_string(),
                created: "2026-12-18T11:00:00.000+0200".to_string(),
                created_ms: 1_700_000_000_000,
                body: "Please check edge case\nSecond line".to_string(),
            }],
            changelog: vec![StatusChange {
                id: "1:0".to_string(),
                author: "ggrigorjevs".to_string(),
                created: "2026-12-18T09:00:00.000+0200".to_string(),
                created_ms: 1_699_990_000_000,
                from_status: "Open".to_string(),
                to_status: "In Progress".to_string(),
            }],
            attachments: Vec::new(),
            synced_at: 1_700_000_000_000,
        };

        let task = TaskRecord {
            key: "ZBX-28001".to_string(),
            summary: ticket.summary.clone(),
            status: ticket.status.clone(),
            issue_type: ticket.issue_type.clone(),
            priority: ticket.priority.clone(),
            assignee: ticket.assignee.clone(),
            fix_versions: ticket.fix_versions.clone(),
            affected_versions: ticket.affected_versions.clone(),
            relations: vec![TicketRelation::Assigned, TicketRelation::Local],
            jira_url: "https://support.zabbix.com/browse/ZBX-28001".to_string(),
            unread_comments: ticket.comments.clone(),
            ticket: Some(ticket),
            worktrees: vec![WorktreeInfo {
                path: "/work/zbx/branches/ZBX-28001-7.0".to_string(),
                branch: "ZBX-28001-7.0".to_string(),
                ticket_key: "ZBX-28001".to_string(),
                version: Some("7.0".to_string()),
                dirty_files: 2,
                untracked_files: 1,
                ahead: 1,
                behind: 0,
                diff_stat: "2 files changed, 15 insertions(+)".to_string(),
                head_sha: "abc12345".to_string(),
                last_commit_at_ms: 0,
            }],
            pull_requests: vec![PullRequestInfo {
                id: 777,
                title: "ZBX-28001 Fix graph legend".to_string(),
                url: "https://git.zabbix.com/projects/ZBX/repos/zabbix/pull-requests/777".to_string(),
                ticket_key: Some("ZBX-28001".to_string()),
                from_branch: "feature/ZBX-28001-7.0".to_string(),
                to_branch: "release/7.0".to_string(),
                author: "ggrigorjevs".to_string(),
                is_author: true,
                is_reviewer: false,
                my_review_status: None,
                approvals: 1,
                needs_work: 0,
                comment_count: 2,
                open_task_count: 0,
                updated_date: 1_700_000_000_000,
            }],
            jenkins_builds: vec![JenkinsBuildInfo {
                branch: "ZBX-28001-7.0".to_string(),
                ticket_key: Some("ZBX-28001".to_string()),
                job: JenkinsJobName::Frontend,
                build_number: 42,
                building: false,
                result: BuildResult::Success,
                timestamp: 1_700_000_000_000,
                url: "https://ci.zabbix.lan/job/zabbix-dev/job/frontend/42/".to_string(),
            }],
            sessions: vec![WorkspaceSession {
                id: "sess-1".to_string(),
                name: "ZBX-28001-7_0".to_string(),
                cwd: "/work/zbx/branches/ZBX-28001-7.0".to_string(),
                status: Some(AgentState::Working),
                tabs: 2,
                panes: 3,
                ticket_key: Some("ZBX-28001".to_string()),
            }],
            agents: vec![AgentStatus {
                agent: "opencode".to_string(),
                cwd: "/work/zbx/branches/ZBX-28001-7.0".to_string(),
                ticket_key: Some("ZBX-28001".to_string()),
                state: AgentState::Working,
                summary: "Implementing fix".to_string(),
                source: AgentSource::File,
                updated_at: 1_700_000_000_000,
                pid: None,
            }],
            status_changed: true,
            previous_seen_status: Some("Open".to_string()),
            pr_updated: false,
            has_pending_review: false,
            has_needs_work: false,
            has_failed_build: false,
            highest_agent_state: Some(AgentState::Working),
            needs_attention: true,
            attention_priority: 85,
            updated_at_ms: 1_700_000_000_000,
            last_worked_at_ms: 0,
            is_active_work: true,
        };

        HubSnapshot {
            generated_at: 1_700_000_010_000,
            last_sync_at: Some(1_700_000_005_000),
            sync_statuses: vec![SourceSyncStatus {
                source: DataSource::Jira,
                ok: true,
                error: None,
                updated_at: 1_700_000_005_000,
            }],
            tasks: vec![task],
        }
    }

    #[test]
    fn renders_all_tabs_and_search_bar_without_panic() {
        for (w, h) in [(120, 40), (80, 24)] {
            let mut state = AppState::new(sample_snapshot());
            state.search_focused = true;
            state.query = "28001".to_string();

            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).expect("test terminal");

            for tab in [DetailTab::Overview, DetailTab::Code, DetailTab::Sessions] {
                state.set_tab(tab);
                terminal
                    .draw(|f| render(f, &mut state))
                    .expect("render should succeed");
                if w == 120 {
                    let text: String = (0..h)
                        .map(|y| {
                            (0..w)
                                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                                .collect::<String>()
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    assert!(
                        text.contains("Fix versions: 7.0, 8.0"),
                        "missing Fix versions in header on {tab:?}"
                    );
                    assert!(
                        text.contains("Affected versions: 6.0, 7.0"),
                        "missing Affected versions in header on {tab:?}"
                    );
                    assert!(
                        text.contains("created 2026-12-10"),
                        "missing created date in header on {tab:?}"
                    );
                    let fix_pos = text.find("Fix versions:").unwrap();
                    let tab_pos = text.find("[1] Overview").unwrap();
                    assert!(
                        fix_pos < tab_pos,
                        "expected Fix versions in header above tab bar on {tab:?}"
                    );
                }
            }
        }
    }

    fn sample_config() -> HubConfig {
        HubConfig {
            hub_dir: PathBuf::new(),
            db_path: PathBuf::new(),
            snapshot_path: PathBuf::new(),
            agents_dir: PathBuf::new(),
            attachments_dir: PathBuf::new(),
            obsidian_vault: PathBuf::new(),
            jira_url: String::new(),
            jira_user: String::new(),
            jira_keychain_service: String::new(),
            bitbucket_url: String::new(),
            bitbucket_project: String::new(),
            bitbucket_repo: String::new(),
            bitbucket_user: String::new(),
            bitbucket_keychain_service: String::new(),
            jenkins_url: String::new(),
            jenkins_user: String::new(),
            jenkins_keychain_service: String::new(),
            jenkins_jobs: vec![],
            insecure_tls: false,
            repo_candidates: vec![],
            adapter: String::new(),
            sync_interval_ms: 60_000,
            original_cwd: PathBuf::new(),
        }
    }

    #[test]
    fn search_focused_passes_through_navigation_tabs_scroll_and_enter() {
        let mut snapshot = sample_snapshot();
        let mut second = snapshot.tasks[0].clone();
        second.key = "ZBX-28002".to_string();
        second.worktrees = vec![];
        second.sessions = vec![];
        second.attention_priority = 80;
        snapshot.tasks.push(second);

        let mut state = AppState::new(snapshot);
        state.search_focused = true;
        let db = Connection::open_in_memory().expect("in-memory db");
        let cfg = sample_config();
        let (tx, rx) = mpsc::channel::<AppEvent>();

        let send = |code: KeyCode, modifiers: KeyModifiers, state: &mut AppState| {
            handle_key_event(KeyEvent::new(code, modifiers), state, &db, &cfg, &tx);
        };

        for ch in ['j', '1', '/'] {
            send(KeyCode::Char(ch), KeyModifiers::NONE, &mut state);
        }
        assert_eq!(state.query, "j1/");
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));
        assert_eq!(state.active_tab, DetailTab::Overview);

        send(KeyCode::Char('u'), KeyModifiers::CONTROL, &mut state);
        assert!(state.query.is_empty());

        for ch in ['2', '8', '0', '0'] {
            send(KeyCode::Char(ch), KeyModifiers::NONE, &mut state);
        }
        send(KeyCode::Backspace, KeyModifiers::NONE, &mut state);
        assert_eq!(state.query, "280");

        send(KeyCode::Down, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));
        assert!(state.search_focused);

        send(KeyCode::Up, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));

        send(KeyCode::Down, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Tab, KeyModifiers::NONE, &mut state);
        assert_eq!(state.active_tab, DetailTab::Code);
        assert!(state.search_focused);

        send(KeyCode::BackTab, KeyModifiers::SHIFT, &mut state);
        assert_eq!(state.active_tab, DetailTab::Overview);
        assert!(state.search_focused);

        state.detail_max_scroll = 20;
        send(KeyCode::Char('d'), KeyModifiers::CONTROL, &mut state);
        assert_eq!(state.detail_scroll, 8);
        assert!(state.search_focused);

        send(KeyCode::Char('q'), KeyModifiers::ALT, &mut state);
        assert!(!state.should_quit);
        assert_eq!(state.query, "280");

        send(KeyCode::Enter, KeyModifiers::NONE, &mut state);
        assert!(state.search_focused);
        assert!(state.worktree_picker.is_some());
        assert_eq!(
            state.worktree_picker.as_ref().map(|p| p.ticket_key.as_str()),
            Some("ZBX-28002")
        );
        assert!(rx.try_recv().is_err());
        send(KeyCode::Esc, KeyModifiers::NONE, &mut state);
        assert!(state.worktree_picker.is_none());

        send(KeyCode::Up, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));
        send(KeyCode::Enter, KeyModifiers::NONE, &mut state);
        assert!(state.worktree_picker.is_none());
        let _ = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("Enter on ticket with worktree should spawn focus action");

        send(KeyCode::Esc, KeyModifiers::NONE, &mut state);
        assert!(!state.search_focused);
        assert_eq!(state.query, "280");

        send(KeyCode::Esc, KeyModifiers::NONE, &mut state);
        assert!(state.query.is_empty());
    }

    #[test]
    fn fuzzy_search_jumps_selection_to_first_result() {
        let mut snapshot = sample_snapshot();
        let mut second = snapshot.tasks[0].clone();
        second.key = "ZBX-28002".to_string();
        second.summary = "Unique second summary".to_string();
        second.worktrees = vec![];
        second.sessions = vec![];
        second.attention_priority = 80;
        snapshot.tasks.push(second);

        let mut state = AppState::new(snapshot);
        state.selected_key = Some("ZBX-28002".to_string());
        state.selected_version_index = 2;
        state.detail_scroll = 5;
        *state.list_state.offset_mut() = 3;
        state.search_focused = true;

        let db = Connection::open_in_memory().expect("in-memory db");
        let cfg = sample_config();
        let (tx, _rx) = mpsc::channel::<AppEvent>();

        let send = |code: KeyCode, modifiers: KeyModifiers, state: &mut AppState| {
            handle_key_event(KeyEvent::new(code, modifiers), state, &db, &cfg, &tx);
        };

        for ch in ['2', '8', '0', '0'] {
            send(KeyCode::Char(ch), KeyModifiers::NONE, &mut state);
        }
        assert_eq!(state.query, "2800");
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));
        assert_eq!(state.selected_version_index, 0);
        assert_eq!(state.detail_scroll, 0);
        assert_eq!(state.list_state.offset(), 0);

        send(KeyCode::Char('2'), KeyModifiers::NONE, &mut state);
        assert_eq!(state.query, "28002");
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Backspace, KeyModifiers::NONE, &mut state);
        assert_eq!(state.query, "2800");
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));

        send(KeyCode::Down, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Backspace, KeyModifiers::NONE, &mut state);
        assert_eq!(state.query, "280");
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));

        send(KeyCode::Down, KeyModifiers::NONE, &mut state);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Char('u'), KeyModifiers::CONTROL, &mut state);
        assert!(state.query.is_empty());
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));

        for ch in ['2', '8', '0', '0', '2'] {
            send(KeyCode::Char(ch), KeyModifiers::NONE, &mut state);
        }
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Esc, KeyModifiers::NONE, &mut state);
        assert!(!state.search_focused);
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));

        send(KeyCode::Esc, KeyModifiers::NONE, &mut state);
        assert!(state.query.is_empty());
        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28002"));
    }

    #[test]
    fn split_pane_gutter_uses_panel_background() {
        let mut state = AppState::new(sample_snapshot());
        let backend = TestBackend::new(120, 24);
        let mut terminal = Terminal::new(backend).expect("test terminal");

        terminal
            .draw(|f| render(f, &mut state))
            .expect("render should succeed");

        let buf = terminal.backend().buffer();
        let gutter_x = (0..120)
            .find(|&x| {
                buf[(x, 2)].symbol() == " "
                    && x > 0
                    && buf[(x - 1, 2)].symbol() == "╮"
                    && x + 1 < 120
                    && buf[(x + 1, 2)].symbol() == "╭"
            })
            .expect("1-column gutter between task list and detail pane");

        for y in 2..22 {
            assert_eq!(
                buf[(gutter_x, y)].bg,
                theme::PANEL_BG,
                "gutter cell ({gutter_x}, {y}) should match PANEL_BG"
            );
            for x in 0..120 {
                let bg = buf[(x, y)].bg;
                assert_ne!(bg, Color::Rgb(0x0f, 0x11, 0x15));
                assert_ne!(bg, Color::Black);
                assert!(
                    bg == theme::PANEL_BG || bg == theme::SELECTED_BG,
                    "unexpected bg {bg:?} at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn renders_attachment_picker_and_navigates_with_keys() {
        use crate::types::TicketAttachment;

        let mut snapshot = sample_snapshot();
        if let Some(ticket) = snapshot.tasks[0].ticket.as_mut() {
            ticket.attachments = vec![
                TicketAttachment {
                    id: "1".to_string(),
                    filename: "before.png".to_string(),
                    mime_type: "image/png".to_string(),
                    size: 12_345,
                    content_url: "https://support.zabbix.com/secure/attachment/1/before.png"
                        .to_string(),
                    author: "Alice".to_string(),
                    created: "2026-12-18T10:00:00.000+0200".to_string(),
                    created_ms: 1_700_000_000_000,
                },
                TicketAttachment {
                    id: "2".to_string(),
                    filename: "repro.mp4".to_string(),
                    mime_type: "video/mp4".to_string(),
                    size: 2_500_000,
                    content_url: "https://support.zabbix.com/secure/attachment/2/repro.mp4"
                        .to_string(),
                    author: "Bob".to_string(),
                    created: "2026-12-18T10:05:00.000+0200".to_string(),
                    created_ms: 1_700_000_300_000,
                },
            ];
        }

        let mut state = AppState::new(snapshot);
        let db = Connection::open_in_memory().expect("in-memory db");
        let cfg = sample_config();
        let (tx, _rx) = mpsc::channel::<AppEvent>();

        handle_key_event(
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert!(state.attachment_picker_open);
        assert_eq!(state.attachment_picker_index, 0);

        handle_key_event(
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert_eq!(state.attachment_picker_index, 1);

        let backend = TestBackend::new(120, 32);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with attachment picker should succeed");

        let buf = terminal.backend().buffer();
        let mut rendered = String::new();
        for y in 0..32 {
            for x in 0..120 {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(rendered.contains("before.png"));
        assert!(rendered.contains("repro.mp4"));
        assert!(rendered.contains("halfblocks"));

        // Verify Ready image preview renders without panicking and switches instantly from cache.
        let img = image::DynamicImage::new_rgba8(16, 16);
        state.attachment_preview_cache.insert(
            "ZBX-28001:2".to_string(),
            Ok(super::CachedPreview::new(&state.image_picker, img)),
        );
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with ready image preview should succeed");

        // Toggle fullscreen zoom/lightbox mode inside the attachment picker.
        handle_key_event(
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert!(state.attachment_picker_zoomed);
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with zoomed attachment preview should succeed");
        let zoomed_buf = terminal.backend().buffer();
        let mut zoomed_text = String::new();
        for y in 0..32 {
            for x in 0..120 {
                zoomed_text.push_str(zoomed_buf[(x, y)].symbol());
            }
            zoomed_text.push('\n');
        }
        assert!(zoomed_text.contains("repro.mp4"));
        assert!(zoomed_text.contains("unzoom"));

        // First Esc exits zoom back to the picker list; second Esc closes the picker.
        handle_key_event(
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert!(state.attachment_picker_open);
        assert!(!state.attachment_picker_zoomed);

        handle_key_event(
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert!(!state.attachment_picker_open);
    }

    #[test]
    fn renders_inline_media_in_overview_and_handles_scroll_clipping() {
        use crate::types::TicketAttachment;
        let mut snap = sample_snapshot();
        if let Some(ticket) = snap.tasks[0].ticket.as_mut() {
            ticket.description = "Before image\n!before.png!\nAfter image".to_string();
            ticket.attachments = vec![
                TicketAttachment {
                    id: "1".to_string(),
                    filename: "before.png".to_string(),
                    mime_type: "image/png".to_string(),
                    size: 2048,
                    content_url: "https://support.zabbix.com/secure/attachment/1/before.png"
                        .to_string(),
                    author: "Alice".to_string(),
                    created: "2026-04-12T10:00:00.000+0000".to_string(),
                    created_ms: 1_700_000_000_000,
                },
                TicketAttachment {
                    id: "2".to_string(),
                    filename: "repro.mp4".to_string(),
                    mime_type: "video/mp4".to_string(),
                    size: 4096,
                    content_url: "https://support.zabbix.com/secure/attachment/2/repro.mp4"
                        .to_string(),
                    author: "Bob".to_string(),
                    created: "2026-04-12T10:05:00.000+0000".to_string(),
                    created_ms: 1_700_000_300_000,
                },
            ];
        }

        let mut state = AppState::new(snap);
        let backend = ratatui::backend::TestBackend::new(120, 32);
        let mut terminal = ratatui::Terminal::new(backend).expect("terminal");

        // Before previews finish loading, show loading placeholders.
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with loading inline media should succeed");
        let buf_loading = terminal.backend().buffer();
        let mut loading_text = String::new();
        for y in 0..32 {
            for x in 0..120 {
                loading_text.push_str(buf_loading[(x, y)].symbol());
            }
            loading_text.push('\n');
        }
        assert_eq!(loading_text.matches("loading preview…").count(), 1);

        // Populate preview cache for the embedded image and render fully visible and scrolled.
        let img = image::DynamicImage::new_rgba8(64, 32);
        state.attachment_preview_cache.insert(
            "ZBX-28001:1".to_string(),
            Ok(super::CachedPreview::new(&state.image_picker, img)),
        );
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with loaded inline media should succeed");
        assert!(state.detail_max_scroll > 0);

        // Clicking a rendered inline image opens the zoomed lightbox on that attachment.
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        use super::{close_attachment_picker, handle_mouse_event};

        assert_eq!(state.inline_image_rects.len(), 1);
        let (clicked_idx, img_rect) = state.inline_image_rects[0];
        assert_eq!(clicked_idx, 0);
        let cfg = sample_config();
        let (tx, _rx) = mpsc::channel::<AppEvent>();
        handle_mouse_event(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: img_rect.x,
                row: img_rect.y,
                modifiers: KeyModifiers::NONE,
            },
            &mut state,
            &cfg,
            &tx,
        );
        assert!(state.attachment_picker_open);
        assert!(state.attachment_picker_zoomed);
        assert_eq!(state.attachment_picker_index, 0);
        close_attachment_picker(&mut state);

        // Scroll partway into the inline image to exercise cropped rendering.
        state.detail_scroll = 4;
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with scrolled inline media should succeed");
    }

    #[test]
    fn persists_and_restores_ui_state_in_db() {
        use std::path::Path;

        use crate::db::open_db;

        use super::{load_ui_state, save_ui_state, FilterMode};

        let mut snapshot = sample_snapshot();
        let mut second = snapshot.tasks[0].clone();
        second.key = "ZBX-28002".to_string();
        second.worktrees.push(second.worktrees[0].clone());
        second.worktrees[1].branch = "ZBX-28002-8.0".to_string();
        second.worktrees[1].version = Some("8.0".to_string());
        second.relations = vec![TicketRelation::Review];
        snapshot.tasks.push(second);

        let db = open_db(Path::new(":memory:")).expect("in-memory db with schema");

        let mut state = AppState::new(snapshot.clone());
        state.query = "28002".to_string();
        state.filter_mode = FilterMode::Review;
        state.active_tab = DetailTab::Code;
        state.selected_key = Some("ZBX-28002".to_string());
        state.selected_version_index = 1;
        state.detail_scroll = 14;
        *state.list_state.offset_mut() = 2;

        save_ui_state(&db, &state).expect("save_ui_state should succeed");

        let loaded = load_ui_state(&db).expect("load_ui_state should return saved state");
        let mut restored = AppState::new(snapshot.clone());
        restored.apply_persisted_state(loaded.clone());

        assert_eq!(restored.query, "28002");
        assert_eq!(restored.filter_mode, FilterMode::Review);
        assert_eq!(restored.active_tab, DetailTab::Code);
        assert_eq!(restored.selected_key.as_deref(), Some("ZBX-28002"));
        assert_eq!(restored.selected_version_index, 1);
        assert_eq!(restored.detail_scroll, 14);
        assert_eq!(restored.list_state.offset(), 2);
        assert!(!restored.search_focused);

        // Missing selected key falls back to first matching task and resets scroll/version/offset.
        let mut stale = loaded;
        stale.query.clear();
        stale.filter_mode = FilterMode::All;
        stale.selected_key = Some("ZBX-99999".to_string());
        let mut fallback = AppState::new(snapshot);
        fallback.apply_persisted_state(stale);

        assert_eq!(fallback.selected_key.as_deref(), Some("ZBX-28001"));
        assert_eq!(fallback.selected_version_index, 0);
        assert_eq!(fallback.detail_scroll, 0);
        assert_eq!(fallback.list_state.offset(), 0);
    }

    #[test]
    fn clamps_restored_version_index_when_worktrees_shrink() {
        use super::PersistedUiState;

        let snapshot = sample_snapshot();
        let mut state = AppState::new(snapshot);
        state.apply_persisted_state(PersistedUiState {
            selected_key: Some("ZBX-28001".to_string()),
            selected_version_index: 5,
            detail_scroll: 7,
            ..Default::default()
        });

        assert_eq!(state.selected_key.as_deref(), Some("ZBX-28001"));
        assert_eq!(state.selected_version_index, 0);
        assert_eq!(state.detail_scroll, 7);
    }

    #[test]
    fn renders_worktree_picker_and_toggles_versions() {
        use std::collections::HashSet;

        let mut snapshot = sample_snapshot();
        snapshot.tasks[0].worktrees = vec![];
        snapshot.tasks[0].sessions = vec![];

        let mut state = AppState::new(snapshot);
        state.worktree_picker = Some(super::WorktreePickerState {
            ticket_key: "ZBX-28001".to_string(),
            versions: vec!["7.0".to_string(), "8.0".to_string(), "8.2".to_string()],
            from_supported_fallback: true,
            selected_index: 0,
            checked: HashSet::new(),
            running: false,
            logs: Vec::new(),
            error: None,
        });

        let db = Connection::open_in_memory().expect("in-memory db");
        let cfg = sample_config();
        let (tx, _rx) = mpsc::channel::<AppEvent>();

        handle_key_event(
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        handle_key_event(
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        let picker = state.worktree_picker.as_ref().expect("picker open");
        assert!(picker.checked.contains(&0));
        assert_eq!(picker.selected_index, 1);

        let backend = TestBackend::new(100, 28);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|f| render(f, &mut state))
            .expect("render with worktree picker should succeed");

        let buf = terminal.backend().buffer();
        let mut rendered = String::new();
        for y in 0..28 {
            for x in 0..100 {
                rendered.push_str(buf[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(rendered.contains("ZBX-28001"));
        assert!(rendered.contains("No fix versions — supported"));
        assert!(rendered.contains("[x] 7.0"));
        assert!(rendered.contains("[ ] 8.0"));
        assert!(rendered.contains("[ ] 8.2"));

        handle_key_event(
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert!(state.worktree_picker.is_none());
    }

    #[test]
    fn sort_mode_toggle_reorders_tasks_and_persists() {
        use super::{load_ui_state, open_db, save_ui_state, SortMode};

        let mut snapshot = sample_snapshot();
        let base = snapshot.tasks[0].clone();

        let mut attention_high = base.clone();
        attention_high.key = "ZBX-10001".to_string();
        attention_high.attention_priority = 85;
        attention_high.is_active_work = false;
        attention_high.last_worked_at_ms = 1_000;
        attention_high.updated_at_ms = 9_000;

        let mut recent_idle = base.clone();
        recent_idle.key = "ZBX-10002".to_string();
        recent_idle.attention_priority = 25;
        recent_idle.is_active_work = false;
        recent_idle.last_worked_at_ms = 5_000;
        recent_idle.updated_at_ms = 2_000;

        let mut active_now = base;
        active_now.key = "ZBX-10003".to_string();
        active_now.attention_priority = 40;
        active_now.is_active_work = true;
        active_now.last_worked_at_ms = 3_000;
        active_now.updated_at_ms = 3_000;

        snapshot.tasks = vec![attention_high, active_now, recent_idle];

        let mut state = AppState::new(snapshot);
        assert_eq!(state.sort_mode, SortMode::Attention);
        assert_eq!(
            state.filtered_tasks().iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
            vec!["ZBX-10001", "ZBX-10003", "ZBX-10002"]
        );

        let db = open_db(std::path::Path::new(":memory:")).expect("in-memory db");
        let cfg = sample_config();
        let (tx, _rx) = mpsc::channel::<AppEvent>();

        handle_key_event(
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE),
            &mut state,
            &db,
            &cfg,
            &tx,
        );
        assert_eq!(state.sort_mode, SortMode::Recent);
        assert_eq!(
            state.filtered_tasks().iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
            vec!["ZBX-10002", "ZBX-10003", "ZBX-10001"]
        );

        save_ui_state(&db, &state).expect("save_ui_state should succeed");
        let restored = load_ui_state(&db).expect("load_ui_state should return saved state");
        assert_eq!(restored.sort_mode, SortMode::Recent);
    }
}
