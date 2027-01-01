mod ask;
mod attached;
mod badge;
mod board;
mod button;
mod changes;
mod chat;
mod check;
mod chip;
mod code_page;
mod command;
mod commits;
mod context;
mod control;
mod crew;
mod crumbs;
mod discussion;
mod editor;
mod engine;
mod faults;
mod field;
mod file_icon;
mod file_pick;
mod flight;
mod floating;
mod flow;
mod foot;
mod given_name;
mod lens;
mod limits;
mod map;
mod map_camera;
mod map_card;
mod map_walk;
mod mark;
mod message;
mod note;
mod notice;
mod output;
mod page;
mod pause;
mod picture;
mod profile;
mod pull;
mod pull_page;
mod pull_tree;
mod remark;
mod result;
mod round;
mod round_send;
mod row;
mod sample;
mod score;
mod settings;
mod setup;
mod side;
mod sign;
mod slider;
mod sprint;
mod step;
mod step_line;
mod subject;
mod summary;
mod talk;
mod team;
mod theme;
mod ticket;
mod ticket_fields;
mod ticket_page;
mod todo;
mod tool_block;
mod update;
mod work;

pub use ask::{
    ChoiceRow, QuestionRow, advised, answer_box, answer_note, button_line, choice_list, head_search, side_line,
    side_list,
};
pub use attached::{
    ATTACHED_LEAVES, ATTACHED_LINE, ATTACHED_LINES, Attached, attached_line, attached_picture, attached_row,
    attached_sent,
};
pub use badge::{Avatar, ChangeLetter, FileChange, RepoMark};
pub use board::{
    AskField, WorkMark, WorkRow, board_column, board_empty, board_end, board_head, board_line, board_more, board_page,
    board_row, board_title, change_size, thousands,
};
pub use button::Button;
pub use changes::{FileChip, FileLine, TurnFiles, line_counts};
pub use chat::{PlanList, PlanMark, QueuedMessage, StatusLine, StepCard};
pub use check::CheckRow;
pub use chip::Chip;
pub use code_page::{
    ChangedCopy, CodeTab, CopyPick, CopyRow, CopyWork, FilePath, FileTab, code_bar, code_calm, code_empty, code_frame,
    code_page, code_tabs, copies_page, copies_title, file_bar, file_foot, file_say, file_title, found_line, found_name,
    found_title, line_number,
};
pub use command::{CopyButton, command_line};
pub use commits::{JOINED, commit_base, commit_list, commit_part, commit_row};
pub use context::{
    ContextPart, PanelLine, context_bar, credit_line, dialog, dialog_note, dialog_text, drop_card, drop_line,
    limit_line, no_line, panel_find, panel_group, panel_inside, panel_note, sheet_body, side_panel, tool_line,
    tool_state,
};
pub use control::{Dot, Meter, Radio, Segmented, Stepper, Switch, Tag, Tone, edge_grip, icon, key_hint, whole_label};
pub use crew::{
    AgentLine, PageTab, PickLine, RoomTitle, SPLIT_LIST, agent_about, agent_head, agent_place, split_head, split_list,
    split_none, split_page, split_side, split_title,
};
pub use crumbs::Crumbs;
pub use discussion::{
    Discussion, action_line, discussion_code, discussion_note, discussion_text, discussion_waits, text_action,
    write_foot,
};
pub use editor::code_editor;
pub use engine::{EngineLine, EngineStand};
pub use faults::{
    FaultMark, FaultRow, creature_of, fault_actions, fault_blank, fault_call, fault_creature, fault_fact, fault_file,
    fault_group, fault_line, fault_list, fault_log, fault_note, fault_open, fault_page, fault_part, fault_title,
    fault_work,
};
pub use field::{Field, detail_area, field_area, text_area, title_area, write_text, write_text_at};
pub use file_icon::file_icon;
pub use file_pick::FilePick;
pub use flight::{Closing, away, choice_flight, message_flight, page_lid, veiled};
pub use floating::{Close, Menu, Place, Stand, floating, floating_at, over_page, tip, with_menu};
pub use flow::{FlowCard, flow_bar, flow_foot, flow_gap, flow_name, flow_page, flow_sheet, step_form};
pub use foot::{foot_item, foot_line};
pub use given_name::GivenName;
pub use lens::{
    LensHead, Pager, lens_page, lens_page_with, lens_scroll, lens_section, lens_section_with, lens_sections, lens_title,
};
pub use limits::{LIMIT_WIDE, LimitMark, limit_gauge, limit_marks, limit_note, limit_scene, limits_body};
pub use map::{
    MAP_LOW, MAP_PART, MapBadge, MapInk, MapLine, MapNode, MapShape, map_find, map_foot, map_legend, map_lines,
    map_off, map_says, map_size, map_surface, map_tools, map_zoom,
};
pub use map_camera::{MAP_WIDE, MapCamera, MapPage};
pub use map_card::{
    MapChange, MapComment, MapReader, MapStep, map_actions, map_card, map_changes, map_code, map_folded, map_group,
    map_picked, map_place, map_reads, map_title, map_way,
};
pub use map_walk::{MapWalk, map_walk};
pub use mark::{Mark, Waves, Wordmark, dev_badge, mark_home};
pub use message::{ask_card, message_foot, named_card, nothing_here};
pub use note::{Banner, Empty, TOAST, Toast, ToastLine, section_title};
pub use notice::Notice;
pub use output::{OutputBlock, shown_lines};
pub use page::{
    fact, fact_action, fact_group, fact_line, faint_line, form_part, label_line, page_body, page_column, page_line,
    page_link, page_marks, page_place, page_section, page_title, sub_line, top_ways, write_dock,
};
pub use pause::{Clock, PauseButton};
pub use picture::{
    Picture, PictureChanged, PictureMouse, PictureSource, PictureViewer, SafeSvg, SystemClipboard, picture_block,
    picture_page,
};
pub(crate) use picture::{open_picture, picture_level};
pub use profile::{
    FacePicker, ListChip, choice_grid, choice_line, detail_field, icon_picker, name_field, noted, prompt_box,
    prompt_foot, sheet_chips, sheet_choices, sheet_face, sheet_foot, sheet_head, sheet_lines, sheet_name, sheet_page,
    sheet_sum, sheet_title, step_tile, switch_line,
};
pub use pull::{
    NowCard, PropRow, PullRow, board_calm, board_heads, board_nothing, board_search, board_tools, board_under,
    prop_group, prop_tags, props, subject_body, subject_now, subject_section, subject_text, tag_button, waits_label,
};
pub use pull_page::{
    BesideTalk, FileHead, behind_bar, beside_talk, files_page, loads, menu_note, over_bar, pull_ways, subject_page,
    tab_page, talk_side, talk_silent, way_line,
};
pub use pull_tree::{TreeFile, tree_folder, tree_head};
pub use remark::{
    ExcerptLine, RemarkCard, RemarkProof, RemarkRow, remark_kind, remark_kind_still, remark_note, remark_offer,
    remark_place, remark_text, remark_wrong,
};
pub use result::{
    WorkSplit, code_word, file_place, plan_step, result_bar, result_fact, result_label, result_none, result_note,
    result_page, result_part, result_strong, result_text, result_title, result_words, run_line, run_tests, step_by,
    work_column, work_left, work_page,
};
pub use round::{
    ClaudeDisc, RoundCard, RoundTrack, TrackMark, TrackStep, claude_disc, round_batch, round_box, round_check,
    round_choice, round_end, round_fields, round_fold, round_foot, round_group, round_item, round_label, round_line,
    round_list, round_named, round_note, round_nothing, round_page, round_pair, round_part, round_quiet, round_row,
    round_rows, round_said, round_space, round_steps, round_text, round_top, round_why,
};
pub use round_send::{RoundBar, SendRow, VerdictCard, round_done, round_gate, round_warning, verdict_cards};
pub use row::{Row, card_rows, plain_rows, two_lines};
pub use sample::{sample, sample_comment, sample_line, sample_notice, sample_output, sample_talk, sample_text};
pub use score::{
    ScoreBar, ScoreGroup, ScoreInk, ScoreLane, ScorePass, face_of, score_group, score_hours, score_lanes, score_page,
    score_part, score_reveal, score_rise, score_seen, score_title,
};
pub use settings::{
    Pick, SettingRow, memory_chart, setting_buttons, setting_chip, setting_field, setting_meter, setting_value,
    setting_words, settings_app, settings_found, settings_group, settings_names, settings_nothing, settings_page,
    settings_section, settings_under,
};
pub use setup::{SetupMark, SetupRow, setup_form, setup_status};
pub use side::{
    NavRow, SideMark, SideRow, SideTone, SideWay, side_count, side_due, side_foot, side_more, side_moves, side_notice,
    side_notice_over, side_title, side_title_moves,
};
pub use sign::{
    AgentFace, Band, BannerCard, BannerLife, Emblem, FaceShape, Framed, HuePicker, Moved, Sign, banner_add,
    banner_cards, tinted, top_line,
};
pub use slider::{Slid, Slider};
pub use sprint::{
    MoreTabs, SprintName, SprintSquare, SprintSquares, StatusChip, TeamPick, calm_none, group_fold, menu_end,
    sprint_bar, tabs_head, ticket_group,
};
pub use step::{ResultLine, TaskCard, message_card, old_band, part_bar, parting, said};
pub use step_line::{StepLine, StepLook, step_end, step_marks};
pub use subject::{SubjectChip, SubjectFact, SubjectHead, SubjectTab, SubjectTabs};
pub use summary::SummaryCard;
pub use talk::{
    TalkCard, WriteBox, stem_row, talk_line, talk_now, talk_page, talk_room, talk_still, talk_text, talk_title,
    talk_tools, talk_yours,
};
pub use team::{AgentState, TeamRow};
pub use theme::{ThemeCard, theme_cards};
pub use ticket::{TicketRow, board_none, board_note, end_switch};
pub use ticket_fields::{
    FieldRow, PickRow, field_card, field_column, field_foot, field_form, field_group, menu_dot, pick_menu, text_link,
};
pub use ticket_page::{
    TicketLinkRow, TicketTalk, check_line, check_title, dock_box, ends, hear_width, plain_lines, question_card,
    question_line, story_bar, talk_state, ticket_answers, ticket_beside, ticket_dock, ticket_event, ticket_facts,
    ticket_fold, ticket_has_side, ticket_line, ticket_page, ticket_quiet, ticket_rest, ticket_root, ticket_rows,
    ticket_section, ticket_side, ticket_text, ticket_top, track_line, write_box, write_end,
};
pub use todo::{
    DayCell, DayChip, DayPicker, TodoCard, TodoFold, TodoRow, todo_box, todo_foot, todo_group, todo_head, todo_line,
    todo_none, todo_text, todo_tools, todo_top,
};
pub use tool_block::{ToolBlock, ToolPart};
pub use update::{update_mark, update_place, update_step};
pub use work::{EventLine, LineState, ToolLine, event_lines};

use gpui_kit::{App, ClickEvent, Window};
use std::rc::Rc;

pub(crate) type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// What a control does with its new value.
pub(crate) type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
