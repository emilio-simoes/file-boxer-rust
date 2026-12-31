//! Connects the controls to the models, and arranges them.

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, Styled, Window,
    component::{
        ActiveTheme as _, Disableable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        label::Label,
        searchable_list::SearchableListItem,
        select::{Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{dialogs::Closed, texts::tr};

/// Something to choose, with its description.
#[derive(Clone)]
pub struct Choice<T> {
    value: T,
    title: SharedString,
}

impl<T: Clone + PartialEq> SearchableListItem for Choice<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &T {
        &self.value
    }
}

/// The state of a box where one of several values is chosen.
pub type ChoiceState<T> = Entity<SelectState<Vec<Choice<T>>>>;

/// Creates a text box that changes a model, and shows its changes.
pub fn text_state<M: 'static, V: 'static>(
    model: &Entity<M>,
    get: impl Fn(&M) -> &str + 'static,
    set: impl Fn(&mut M, String) + 'static,
    is_password: bool,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    let value = get(model.read(cx)).to_owned();
    let input = cx.new(|cx| InputState::new(window, cx).default_value(value).masked(is_password));
    let changed = model.clone();
    cx.subscribe(&input, move |_, input, event, cx| {
        if matches!(event, InputEvent::Change) {
            let value = input.read(cx).value().to_string();
            changed.update(cx, |model, cx| {
                set(model, value);
                cx.notify();
            });
        }
    })
    .detach();
    let shown = input.clone();
    cx.observe_in(model, window, move |_, model, window, cx| {
        let value = get(model.read(cx)).to_owned();
        if *shown.read(cx).value() != value {
            shown.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        cx.notify();
    })
    .detach();
    input
}

/// Creates a box where one of several values is chosen.
pub fn choice_state<T: Clone + PartialEq + 'static, M: 'static, V: 'static>(
    model: &Entity<M>,
    choices: impl IntoIterator<Item = (T, SharedString)>,
    current: &T,
    set: impl Fn(&mut M, T) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> ChoiceState<T> {
    let choices: Vec<Choice<T>> = choices.into_iter().map(|(value, title)| Choice { value, title }).collect();
    let state = cx.new(|cx| {
        let mut state = SelectState::new(choices, None, window, cx);
        state.set_selected_value(current, window, cx);
        state
    });
    let changed = model.clone();
    cx.subscribe(&state, move |_, _, event: &SelectEvent<Vec<Choice<T>>>, cx| {
        if let SelectEvent::Confirm(Some(value)) = event {
            changed.update(cx, |model, cx| {
                set(model, value.clone());
                cx.notify();
            });
        }
    })
    .detach();
    state
}

/// A box to choose a value.
pub fn choice<T: Clone + PartialEq + 'static>(
    id: &'static str,
    label: &'static str,
    state: &ChoiceState<T>,
) -> Select<Vec<Choice<T>>> {
    Select::new(state).id(id).accessibility_label(label)
}

/// A box to write a text.
pub fn text(id: &'static str, label: &'static str, state: &Entity<InputState>) -> Input {
    Input::new(state).id(id).aria_label(label)
}

/// A box to write a password, which can be revealed.
pub fn password(id: &'static str, label: &'static str, state: &Entity<InputState>) -> Input {
    text(id, label, state).mask_toggle()
}

/// A box to tick that changes a model.
pub fn tick<M: 'static>(
    id: &'static str,
    label: &'static str,
    is_checked: bool,
    model: &Entity<M>,
    set: impl Fn(&mut M, bool) + 'static,
) -> Checkbox {
    let model = model.clone();
    Checkbox::new(id).label(label).checked(is_checked).on_change(move |value, _, cx| {
        model.update(cx, |model, cx| {
            set(model, *value);
            cx.notify();
        });
    })
}

/// A label and what goes beside it.
pub fn row(label: &'static str, control: impl IntoElement, cx: &App) -> AnyElement {
    h_flex()
        .w_full()
        .gap_3()
        .child(div().flex_none().w(px(150.)).text_color(cx.theme().muted_foreground).child(label))
        .child(div().flex_1().min_w_0().child(control))
        .into_any_element()
}

/// A label and a value that can be selected and copied.
pub fn value_row(id: impl Into<ElementId>, label: &'static str, value: String, cx: &App) -> AnyElement {
    row(label, Label::new(value).id(id).selectable(true), cx)
}

/// The title of a step.
pub fn heading(text: &'static str) -> impl IntoElement {
    div().text_xl().font_semibold().child(text)
}

/// A less important text.
pub fn hint(text: &'static str, cx: &App) -> impl IntoElement {
    div().text_sm().text_color(cx.theme().muted_foreground).child(text)
}

/// What is wrong, if something is.
pub fn error_text(error: &str, cx: &App) -> Option<impl IntoElement + use<>> {
    (!error.is_empty()).then(|| div().id("error").text_color(cx.theme().danger).child(error.to_owned()))
}

/// The contents of a dialog.
pub fn dialog_body() -> gpui_kit::Div {
    v_flex().w_full().gap_3().text_sm()
}

/// The buttons of a dialog, with others on the left.
pub fn dialog_buttons(left: Option<AnyElement>, right: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    h_flex().w_full().pt_2().gap_2().children(left).child(div().flex_1()).children(right).into_any_element()
}

/// The button that accepts a dialog.
pub fn accept_button<V: 'static>(
    label: &'static str,
    accept: impl Fn(&mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> AnyElement {
    Button::new("accept")
        .primary()
        .min_w(px(80.))
        .label(label)
        .on_click(cx.listener(move |this, _, _, cx| accept(this, cx)))
        .into_any_element()
}

/// The button that closes a dialog.
pub fn close_button<M: EventEmitter<Closed> + 'static>(label: &'static str, model: &Entity<M>) -> AnyElement {
    plain_button("close", label, model, |_, cx| cx.emit(Closed)).min_w(px(80.)).into_any_element()
}

/// Another button of a dialog.
pub fn plain_button<M: 'static>(
    id: &'static str,
    label: &'static str,
    model: &Entity<M>,
    act: impl Fn(&mut M, &mut Context<M>) + 'static,
) -> Button {
    let model = model.clone();
    Button::new(id).outline().label(label).on_click(move |_, _, cx| model.update(cx, |model, cx| act(model, cx)))
}

/// The buttons to accept or cancel a dialog.
pub fn accept_and_cancel<M: EventEmitter<Closed> + 'static, V: 'static>(
    model: &Entity<M>,
    left: Option<AnyElement>,
    accept: impl Fn(&mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> AnyElement {
    dialog_buttons(left, [accept_button(tr("Ok"), accept, cx), close_button(tr("Cancel"), model)])
}

/// A box to write a path, with a button to choose it.
pub fn path_box<M: 'static>(
    input: Input,
    model: &Entity<M>,
    browse: impl Fn(&mut M, &mut Context<M>) + 'static,
    is_disabled: bool,
) -> impl IntoElement {
    h_flex()
        .gap_2()
        .child(div().flex_1().min_w_0().child(input.when(is_disabled, |input| input.disabled(true))))
        .child(plain_button("browse", tr("Browse"), model, browse).disabled(is_disabled))
}
