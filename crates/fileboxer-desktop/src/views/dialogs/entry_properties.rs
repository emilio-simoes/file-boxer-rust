use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, SharedString, Styled as _, Window,
    component::{Disableable as _, h_flex, input::InputState, separator::Separator, v_flex},
    div, px,
};

use super::DialogView;
use crate::{
    dialogs::EntryPropertiesDialog,
    texts::tr,
    views::{
        fields::{accept_and_cancel, dialog_body, error_text, row, text, text_state, tick, value_row},
        icons::entry_icon,
    },
};

pub struct EntryPropertiesView {
    model: Entity<EntryPropertiesDialog>,
    name: Entity<InputState>,
}

impl DialogView for EntryPropertiesView {
    type Model = EntryPropertiesDialog;

    const WIDTH: Pixels = px(480.);

    fn new(model: Entity<EntryPropertiesDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = text_state(&model, |model| &model.name, |model, value| model.name = value, false, window, cx);
        Self { model, name }
    }

    fn title(&self, cx: &App) -> SharedString {
        self.model.read(cx).title().into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, EntryPropertiesDialog::accept);
    }
}

impl Render for EntryPropertiesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let can_edit = model.can_edit();
        let values = model.values.iter().map(|(label, value)| value_row(*label, label, value.clone(), cx));
        let attributes = h_flex()
            .gap_5()
            .child(
                tick("read-only", tr("ReadOnly"), model.is_read_only, &self.model, |model, value| {
                    model.is_read_only = value
                })
                .disabled(!can_edit),
            )
            .child(
                tick("hidden", tr("Hidden"), model.is_hidden, &self.model, |model, value| model.is_hidden = value)
                    .disabled(!can_edit),
            );
        dialog_body()
            .child(
                h_flex()
                    .gap_3()
                    .child(entry_icon(model.icon).size_10())
                    .child(div().flex_1().child(text("name", tr("Name"), &self.name).readonly(!can_edit))),
            )
            .child(Separator::horizontal())
            .child(v_flex().gap_2().children(values))
            .child(Separator::horizontal())
            .child(row(tr("Attributes"), attributes, cx))
            .children(error_text(&model.error, cx))
            .child(accept_and_cancel(&self.model.clone(), None, Self::accept, cx))
    }
}
