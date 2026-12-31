//! How the search looks.

use fileboxer::{DateField, EntryKind, PatternType, jiff::civil::Date};
use gpui_kit::{
    AppContext as _, ClickEvent, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        date_picker::{DatePicker, DatePickerEvent, DatePickerState},
        h_flex,
        input::{InputEvent, InputState},
        progress::Progress,
        scroll::ScrollableElement as _,
        tooltip::Tooltip,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::{
    fields::{ChoiceState, choice, choice_state, error_text, plain_button, text, text_state, tick},
    icons::entry_icon,
};
use crate::{
    search::{Comparison, SearchModel},
    texts::tr,
};

const RESULT_HEIGHT: f32 = 46.0;

/// The search beside the entries of a disk.
pub struct SearchView {
    model: Entity<SearchModel>,
    pattern: Entity<InputState>,
    pattern_type: ChoiceState<PatternType>,
    kind: ChoiceState<Option<EntryKind>>,
    size_comparison: ChoiceState<Comparison>,
    sizes: [Entity<InputState>; 2],
    date_field: ChoiceState<DateField>,
    date_comparison: ChoiceState<Comparison>,
    dates: [Entity<DatePickerState>; 2],
    shows_more: bool,
    results: FocusHandle,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

fn comparisons(names: [&'static str; 4]) -> impl Iterator<Item = (Comparison, SharedString)> {
    let values = [Comparison::Equal, Comparison::AtLeast, Comparison::AtMost, Comparison::Between];
    values.into_iter().zip(names.map(|name| name.into()))
}

impl SearchView {
    /// Shows a search.
    pub fn new(model: Entity<SearchModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let m = &model;
        let (pattern_type, kind, size_comparison, date_field, date_comparison, dates, shows_more) = {
            let model = m.read(cx);
            (
                model.pattern_type,
                model.kind,
                model.size_comparison,
                model.date_field,
                model.date_comparison,
                model.dates,
                model.filter_by_size || model.filter_by_date,
            )
        };
        let pattern = text_state(m, |model| &model.pattern, |model, value| model.pattern = value, false, window, cx);
        pattern.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let subscription = cx.subscribe(&pattern, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.search(cx);
            }
        });
        let pattern_types = [
            (PatternType::Wildcard, tr("MatchWildcard").into()),
            (PatternType::Contains, tr("MatchContains").into()),
            (PatternType::Exact, tr("MatchExact").into()),
            (PatternType::Regex, tr("MatchRegex").into()),
        ];
        let kinds = [
            (None, tr("FilesAndFolders").into()),
            (Some(EntryKind::File), tr("OnlyFiles").into()),
            (Some(EntryKind::Directory), tr("OnlyFolders").into()),
        ];
        let date_fields = [
            (DateField::Modified, tr("ModifiedOn").into()),
            (DateField::Created, tr("CreatedOn").into()),
            (DateField::Accessed, tr("AccessedOn").into()),
        ];
        let sizes = [("10 KB", 0), ("1 MB", 1)].map(|(example, position)| {
            let input = text_state(
                m,
                move |model| &model.sizes[position],
                move |model, value| model.sizes[position] = value,
                false,
                window,
                cx,
            );
            input.update(cx, |input, cx| input.set_placeholder(example, window, cx));
            input
        });
        Self {
            pattern,
            pattern_type: choice_state(
                m,
                pattern_types,
                &pattern_type,
                |model, value| model.pattern_type = value,
                window,
                cx,
            ),
            kind: choice_state(m, kinds, &kind, |model, value| model.kind = value, window, cx),
            size_comparison: choice_state(
                m,
                comparisons([tr("Equal"), tr("AtLeast"), tr("AtMost"), tr("Between")]),
                &size_comparison,
                |model, value| model.size_comparison = value,
                window,
                cx,
            ),
            sizes,
            date_field: choice_state(m, date_fields, &date_field, |model, value| model.date_field = value, window, cx),
            date_comparison: choice_state(
                m,
                comparisons([tr("OnDay"), tr("Since"), tr("Until"), tr("Between")]),
                &date_comparison,
                |model, value| model.date_comparison = value,
                window,
                cx,
            ),
            dates: [0, 1].map(|position| Self::date_state(m, position, dates[position], window, cx)),
            shows_more,
            results: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
            model,
        }
    }

    fn date_state(
        model: &Entity<SearchModel>,
        position: usize,
        date: Option<Date>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<DatePickerState> {
        let state = cx.new(|cx| {
            let mut state = DatePickerState::new(window, cx);
            if let Some(date) = date {
                state.set_date(date, window, cx);
            }
            state
        });
        let model = model.clone();
        cx.subscribe(&state, move |_, _, event: &DatePickerEvent, cx| {
            let DatePickerEvent::Change(value) = event;
            let date = value.start().map(|value| value.date());
            model.update(cx, |model, cx| {
                model.dates[position] = date;
                cx.notify();
            });
        })
        .detach();
        state
    }

    fn search(&self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.search(cx).detach());
    }

    fn press(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some(last) = model.results.len().checked_sub(1) else {
            return;
        };
        let position = match (event.keystroke.key.as_str(), model.selected) {
            ("enter", _) => return self.model.update(cx, SearchModel::open_folder),
            ("up", Some(selected)) => selected.saturating_sub(1),
            ("down", Some(selected)) => (selected + 1).min(last),
            ("up" | "down" | "home", _) => 0,
            ("end", _) => last,
            _ => return,
        };
        cx.stop_propagation();
        self.model.update(cx, |model, cx| model.select(position, cx));
        self.scroll.scroll_to_item(position, gpui_kit::ScrollStrategy::Nearest);
    }

    fn filters(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let (by_size, by_date) = (model.filter_by_size, model.filter_by_date);
        let size = |id: &'static str, position: usize| {
            div().w(px(90.)).child(text(id, tr("Size"), &self.sizes[position]).small().disabled(!by_size))
        };
        let date = |position: usize| {
            DatePicker::new(&self.dates[position])
                .accessibility_label(tr("Date"))
                .small()
                .w(px(140.))
                .disabled(!by_date)
        };
        v_flex()
            .gap_2()
            .child(tick("filter-size", tr("Size"), by_size, &self.model, |model, value| model.filter_by_size = value))
            .child(
                h_flex()
                    .pl_6()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div().w(px(130.)).child(
                            choice("size-comparison", tr("Size"), &self.size_comparison).small().disabled(!by_size),
                        ),
                    )
                    .child(size("first-size", 0))
                    .when(model.size_comparison == Comparison::Between, |row| {
                        row.child(tr("And")).child(size("second-size", 1))
                    }),
            )
            .child(tick("filter-date", tr("Date"), by_date, &self.model, |model, value| model.filter_by_date = value))
            .child(
                h_flex()
                    .pl_6()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .w(px(130.))
                            .child(choice("date-field", tr("Date"), &self.date_field).small().disabled(!by_date)),
                    )
                    .child(
                        div().w(px(130.)).child(
                            choice("date-comparison", tr("Date"), &self.date_comparison).small().disabled(!by_date),
                        ),
                    )
                    .child(date(0))
                    .when(model.date_comparison == Comparison::Between, |row| row.child(tr("And")).child(date(1))),
            )
    }

    fn list(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.clone();
        let rows = uniform_list("results", self.model.read(cx).results.len(), move |range, _, cx| {
            let search = model.read(cx);
            range
                .map(|position| {
                    let item = &search.results[position];
                    let is_selected = search.selected == Some(position);
                    let path = SharedString::from(item.entry.path.to_string());
                    let details = [item.size_text(), item.date_text()];
                    let details =
                        details.iter().filter(|text| !text.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ");
                    let selected = model.clone();
                    h_flex()
                        .id(("result", position))
                        .role(Role::ListBoxOption)
                        .aria_label(path.clone())
                        .aria_selected(is_selected)
                        .w_full()
                        .h(px(RESULT_HEIGHT))
                        .px_2()
                        .gap_2()
                        .rounded_sm()
                        .cursor_default()
                        .map(|row| {
                            if is_selected {
                                row.bg(cx.theme().list_active)
                            } else {
                                row.hover(|style| style.bg(cx.theme().list_hover))
                            }
                        })
                        .child(entry_icon(item.icon()).size_5())
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(path.clone()))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(details)),
                        )
                        .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx))
                        .on_click(move |event: &ClickEvent, _, cx| {
                            selected.update(cx, |model, cx| {
                                model.select(position, cx);
                                if event.click_count() == 2 {
                                    model.open_folder(cx);
                                }
                            });
                        })
                        .test_support()
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id("result-list")
            .role(Role::ListBox)
            .track_focus(&self.results)
            .on_key_down(cx.listener(Self::press))
            .flex_1()
            .min_h(px(160.))
            .p_1()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .child(rows)
            .vertical_scrollbar(&self.scroll)
    }
}

impl Render for SearchView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let has_selection = model.selected.is_some();
        let arrow = if self.shows_more { IconName::ChevronDown } else { IconName::ChevronRight };
        v_flex()
            .id("search")
            .size_full()
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .child(div().flex_1().min_w_0().truncate().text_base().font_semibold().child(model.title(cx)))
                    .child(
                        Button::new("close-search")
                            .icon(IconName::X)
                            .ghost()
                            .xsmall()
                            .accessibility_label(tr("Close"))
                            .on_click(cx.listener(|this, _, _, cx| this.model.update(cx, SearchModel::close))),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(text("pattern", tr("SearchPattern"), &self.pattern).small()))
                    .child(
                        Button::new("start-search")
                            .primary()
                            .small()
                            .label(tr("Search"))
                            .disabled(model.is_searching)
                            .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
                    ),
            )
            .child(h_flex().gap_2().child(div().flex_none().child(tr("MatchType"))).child(
                div().flex_1().min_w_0().child(choice("pattern-type", tr("MatchType"), &self.pattern_type).small()),
            ))
            .child(div().w_full().child(choice("kind", tr("Type"), &self.kind).small()))
            .child(tick("case-sensitive", tr("CaseSensitive"), model.is_case_sensitive, &self.model, |model, value| {
                model.is_case_sensitive = value;
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(tr("SearchFolder"))
                    .child(div().flex_1().min_w_0().truncate().font_semibold().child(model.folder.to_string()))
                    .child(
                        plain_button("change-folder", tr("ChangeFolder"), &self.model, |model, cx| {
                            model.change_folder(cx).detach();
                        })
                        .small(),
                    ),
            )
            .child(
                h_flex()
                    .id("more")
                    .gap_1()
                    .cursor_pointer()
                    .child(Icon::new(arrow).xsmall())
                    .child(tr("MoreOptions"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shows_more = !this.shows_more;
                        cx.notify();
                    })),
            )
            .when(self.shows_more, |view| view.child(self.filters(cx)))
            .children(error_text(&model.error, cx))
            .when(model.is_searching, |view| view.child(Progress::new("searching").loading(true)))
            .child(self.list(cx))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(div().flex_1().child(model.summary.clone()))
                    .child(
                        plain_button("open-folder", tr("OpenFolder"), &self.model, SearchModel::open_folder)
                            .small()
                            .disabled(!has_selection),
                    )
                    .child(
                        plain_button("result-properties", tr("Properties"), &self.model, |model, cx| {
                            model.show_properties(cx).detach();
                        })
                        .small()
                        .disabled(!has_selection),
                    ),
            )
    }
}
