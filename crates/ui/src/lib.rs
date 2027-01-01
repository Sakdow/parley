//! The design system: colors, text, icons, motion and components.
//!
//! A screen uses only these parts. It never writes a color, a text size or a duration itself. If a
//! screen needs something new, the part comes here first and the gallery shows it.

#![recursion_limit = "256"]

// The macros of the toolkit write `gpui::` in the code that they make.
extern crate gpui_kit as gpui;

mod assets;
pub mod code;
pub mod motion;
mod parts;
pub mod pixel;
mod prose;
mod style;
mod tokens;

pub use assets::{Assets, FileIcon, Icon, fonts};
pub use parts::*;
pub use prose::{
    DiagramView, Document, ExpandDiagram, Folder, OpenPath, is_diagram, markdown, markdown_message, markdown_soft,
    prose,
};
pub use style::{Fonts, Layout, Type};
pub use tokens::{Design, Hues, Look, Palette, Tokens, parse_color, size};

/// The name that the user sees.
pub const PRODUCT: &str = "Parley";

/// The build that runs. A build for development says so in its title, its mark and its waits, so that the user
/// never confuses it with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edition {
    #[default]
    Release,
    Dev,
}

impl gpui_kit::Global for Edition {}

impl Edition {
    pub fn of(cx: &gpui_kit::App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The name of the app in the title of a window.
    pub fn product(self) -> String {
        match self {
            Self::Release => PRODUCT.to_string(),
            Self::Dev => format!("{PRODUCT} Dev"),
        }
    }
}

/// All that a screen needs. The names of the design system win over those of the toolkit.
pub mod prelude {
    pub use crate::pixel::{Lit, Points, Scene, owl::Mood};
    pub use crate::{
        ATTACHED_LEAVES, ATTACHED_LINE, ATTACHED_LINES, Attached, Clock, Closing, GivenName, PauseButton, SummaryCard,
        ToolBlock, ToolPart, attached_line, attached_picture, attached_row, attached_sent, away, choice_flight,
        event_lines, foot_item, foot_line, message_flight, page_lid, top_ways, veiled, write_dock,
    };
    pub use crate::{
        AgentFace, FaceShape, Notice, Stand, ask_card, message_foot, named_card, nothing_here, over_page, side_notice,
        side_notice_over,
    };
    pub use crate::{
        AgentLine, FacePicker, ListChip, PageTab, PickLine, RoomTitle, SPLIT_LIST, TalkCard, WriteBox, agent_about,
        agent_head, agent_place, choice_grid, choice_line, detail_field, icon_picker, name_field, noted, prompt_box,
        prompt_foot, sheet_chips, sheet_choices, sheet_face, sheet_foot, sheet_head, sheet_lines, sheet_name,
        sheet_page, sheet_sum, sheet_title, split_head, split_list, split_none, split_page, split_side, split_title,
        stem_row, step_tile, switch_line, talk_line, talk_now, talk_page, talk_room, talk_still, talk_text, talk_title,
        talk_tools, talk_yours,
    };
    pub use crate::{
        AgentState, AskField, Avatar, Band, Banner, BannerCard, BannerLife, Button, ChangeLetter, CheckRow, Chip,
        CopyButton, Crumbs, Dot, Edition, Emblem, Empty, EventLine, Field, FileChange, FileChip, FileIcon, FileLine,
        Framed, HuePicker, Icon, Layout, LensHead, LineState, Look, Mark, Menu, Meter, NavRow, OutputBlock, Pager,
        Picture, PictureChanged, PictureMouse, PictureSource, PictureViewer, Place, PlanList, PlanMark, QueuedMessage,
        RepoMark, Row, SafeSvg, Segmented, SideMark, SideRow, SideTone, SideWay, Sign, StatusLine, StepCard, Stepper,
        Switch, TOAST, Tag, TeamRow, Toast, ToastLine, Tokens, Tone, ToolLine, TurnFiles, Type, Waves, Wordmark,
        WorkMark, WorkRow, banner_add, banner_cards, board_column, board_empty, board_end, board_head, board_line,
        board_more, board_page, board_row, board_title, card_rows, change_size, code_editor, command_line, detail_area,
        dev_badge, edge_grip, fact, fact_action, fact_group, fact_line, faint_line, field_area, file_icon, floating,
        floating_at, form_part, icon, key_hint, label_line, lens_page, lens_page_with, lens_scroll, lens_section,
        lens_section_with, lens_sections, lens_title, line_counts, markdown, markdown_message, markdown_soft, motion,
        page_body, page_column, page_line, page_link, page_marks, page_place, page_section, page_title, picture_block,
        picture_page, plain_rows, prose, section_title, shown_lines, side_count, side_foot, side_more, side_moves,
        side_title, side_title_moves, size, sub_line, text_area, thousands, tip, title_area, top_line, two_lines,
        whole_label, with_menu, write_text, write_text_at,
    };
    pub use crate::{
        BesideTalk, ClaudeDisc, ExcerptLine, FileHead, RemarkCard, RemarkProof, RemarkRow, RoundBar, RoundCard,
        RoundTrack, SendRow, TrackMark, TrackStep, TreeFile, VerdictCard, beside_talk, claude_disc, files_page, loads,
        menu_note, over_bar, pull_ways, remark_kind, remark_kind_still, remark_note, remark_offer, remark_place,
        remark_text, remark_wrong, round_batch, round_box, round_check, round_choice, round_done, round_end,
        round_fields, round_fold, round_foot, round_gate, round_group, round_item, round_label, round_line, round_list,
        round_named, round_note, round_nothing, round_page, round_pair, round_part, round_quiet, round_row, round_rows,
        round_said, round_space, round_steps, round_text, round_top, round_warning, round_why, subject_now,
        subject_page, subject_text, tab_page, talk_side, talk_silent, tree_folder, tree_head, verdict_cards, way_line,
    };
    pub use crate::{
        ChangedCopy, CodeTab, CopyPick, CopyRow, CopyWork, FilePath, FilePick, FileTab, code_bar, code_calm,
        code_empty, code_frame, code_page, code_tabs, copies_page, copies_title, file_bar, file_foot, file_say,
        file_title, found_line, found_name, found_title, line_number,
    };
    pub use crate::{
        ChoiceRow, QuestionRow, advised, answer_box, answer_note, button_line, choice_list, head_search, side_line,
        side_list,
    };
    pub use crate::{
        ContextPart, PanelLine, context_bar, dialog, dialog_note, dialog_text, drop_card, drop_line, limit_line,
        no_line, panel_find, panel_group, panel_inside, panel_note, sheet_body, side_panel, tool_line, tool_state,
    };
    pub use crate::{
        DayCell, DayChip, DayPicker, TodoCard, TodoFold, TodoRow, side_due, todo_box, todo_foot, todo_group, todo_head,
        todo_line, todo_none, todo_text, todo_tools, todo_top,
    };
    pub use crate::{
        Discussion, action_line, discussion_code, discussion_note, discussion_text, discussion_waits, text_action,
        write_foot,
    };
    pub use crate::{EngineLine, EngineStand, mark_home, update_mark, update_place, update_step};
    pub use crate::{
        FaultMark, FaultRow, creature_of, fault_actions, fault_blank, fault_call, fault_creature, fault_fact,
        fault_file, fault_group, fault_line, fault_list, fault_log, fault_note, fault_open, fault_page, fault_part,
        fault_title, fault_work,
    };
    pub use crate::{
        FieldRow, PickRow, TicketLinkRow, TicketRow, TicketTalk, board_none, board_note, check_line, check_title,
        dock_box, end_switch, ends, field_card, field_column, field_foot, field_form, field_group, hear_width,
        menu_dot, pick_menu, plain_lines, question_card, question_line, story_bar, talk_state, text_link,
        ticket_answers, ticket_beside, ticket_dock, ticket_event, ticket_facts, ticket_fold, ticket_has_side,
        ticket_line, ticket_page, ticket_quiet, ticket_rest, ticket_root, ticket_rows, ticket_section, ticket_side,
        ticket_text, ticket_top, track_line, write_box, write_end,
    };
    pub use crate::{FlowCard, flow_bar, flow_foot, flow_gap, flow_name, flow_page, flow_sheet, step_form};
    pub use crate::{JOINED, commit_base, commit_list, commit_part, commit_row};
    pub use crate::{
        LIMIT_WIDE, LimitMark, credit_line, limit_gauge, limit_marks, limit_note, limit_scene, limits_body,
    };
    pub use crate::{
        MAP_LOW, MAP_WIDE, MapBadge, MapCamera, MapChange, MapComment, MapInk, MapLine, MapNode, MapPage, MapReader,
        MapShape, MapStep, MapWalk, behind_bar, map_actions, map_card, map_changes, map_code, map_find, map_folded,
        map_foot, map_group, map_legend, map_lines, map_off, map_picked, map_place, map_reads, map_says, map_size,
        map_surface, map_title, map_tools, map_walk, map_way, map_zoom,
    };
    pub use crate::{
        MoreTabs, SprintName, SprintSquare, SprintSquares, StatusChip, TeamPick, calm_none, group_fold, menu_end,
        sprint_bar, tabs_head, ticket_group,
    };
    pub use crate::{
        Moved, Pick, Radio, SettingRow, Slid, Slider, ThemeCard, memory_chart, sample, sample_comment, sample_line,
        sample_notice, sample_output, sample_talk, sample_text, setting_buttons, setting_chip, setting_field,
        setting_meter, setting_value, setting_words, settings_app, settings_found, settings_group, settings_names,
        settings_nothing, settings_page, settings_section, settings_under, theme_cards,
    };
    pub use crate::{
        NowCard, PropRow, PullRow, board_calm, board_heads, board_nothing, board_search, board_tools, board_under,
        prop_group, prop_tags, props, subject_body, subject_section, tag_button, waits_label,
    };
    pub use crate::{
        ResultLine, StepLine, StepLook, TaskCard, message_card, old_band, part_bar, parting, said, step_end, step_marks,
    };
    pub use crate::{
        ScoreBar, ScoreGroup, ScoreInk, ScoreLane, ScorePass, face_of, score_group, score_hours, score_lanes,
        score_page, score_part, score_reveal, score_rise, score_seen, score_title,
    };
    pub use crate::{SetupMark, SetupRow, setup_form, setup_status};
    pub use crate::{SubjectChip, SubjectFact, SubjectHead, SubjectTab, SubjectTabs};
    pub use crate::{
        WorkSplit, code_word, file_place, plan_step, result_bar, result_fact, result_label, result_none, result_note,
        result_page, result_part, result_strong, result_text, result_title, result_words, run_line, run_tests, step_by,
        work_column, work_left, work_page,
    };
    pub use gpui_kit::prelude::FluentBuilder;
    // The toolkit has a `test` attribute too, and it hides the usual one.
    pub use gpui_kit::*;
    pub use std::prelude::v1::test;
}

use gpui_kit::App;

/// Installs the fonts, the components and the colors. Each process calls it one time.
pub fn init(look: Look, cx: &mut App) -> anyhow::Result<()> {
    cx.text_system().add_fonts(fonts())?;
    init_with_fonts(look, cx);
    Ok(())
}

/// Installs the components and the colors of an app whose text system has the [`fonts`].
pub fn init_with_fonts(look: Look, cx: &mut App) {
    gpui_kit::init(cx);
    code::context::install(cx);
    gpui_kit::component::set_locale("en");
    look.apply(cx);
}
