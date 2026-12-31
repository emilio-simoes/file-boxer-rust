use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, SharedString, Styled as _, Window,
    component::{
        ActiveTheme as _, StyledExt as _, h_flex,
        input::InputState,
        progress::{Progress, ProgressCircle},
        separator::Separator,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::DialogView;
use crate::{
    dialogs::{ChangePasswordDialog, DiskPropertiesDialog},
    formatting::percentage,
    texts::tr,
    views::{
        fields::{
            accept_and_cancel, dialog_body, error_text, hint, password, plain_button, row, text, text_state, value_row,
        },
        icons::{BLUE, color_of},
    },
};

pub struct DiskPropertiesView {
    model: Entity<DiskPropertiesDialog>,
    label: Entity<InputState>,
}

impl DialogView for DiskPropertiesView {
    type Model = DiskPropertiesDialog;

    const WIDTH: Pixels = px(520.);

    fn new(model: Entity<DiskPropertiesDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let label = text_state(&model, |model| &model.label, |model, value| model.label = value, false, window, cx);
        Self { model, label }
    }

    fn title(&self, cx: &App) -> SharedString {
        self.model.read(cx).title().into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, DiskPropertiesDialog::accept);
    }
}

impl Render for DiskPropertiesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let values = model.values().into_iter().map(|(label, value)| value_row(label, label, value, cx));
        let colors = [Some(color_of(BLUE)), Some(cx.theme().secondary_active), None];
        let sizes = model.sizes().into_iter().zip(colors).map(|((label, value), color)| {
            h_flex()
                .gap_2()
                .child(div().size_3().rounded_sm().when_some(color, |mark, color| mark.bg(color)))
                .child(div().w(px(130.)).text_color(cx.theme().muted_foreground).child(label))
                .child(value)
        });
        let used = model.used_fraction();
        // A disk that is almost empty still shows a thin line.
        #[allow(clippy::cast_possible_truncation)]
        let visible = if used > 0.0 { used.max(0.005) * 100.0 } else { 0.0 } as f32;
        let chart = div()
            .relative()
            .size(px(112.))
            .child(ProgressCircle::new("usage").value(visible).color(color_of(BLUE)).size(px(112.)))
            .child(h_flex().absolute().inset_0().justify_center().text_lg().font_semibold().child(percentage(used)));
        let change_password = model.can_change_password().then(|| {
            plain_button("change-password", tr("ChangePassword"), &self.model, |model, cx| {
                model.change_password(cx).detach()
            })
            .into_any_element()
        });
        dialog_body()
            .child(row(tr("Label"), text("label", tr("Label"), &self.label).readonly(!model.can_edit()), cx))
            .child(v_flex().gap_2().children(values))
            .child(Separator::horizontal())
            .child(h_flex().gap_6().py_2().child(chart).child(v_flex().gap_2().children(sizes)))
            .children(error_text(&model.error, cx))
            .child(accept_and_cancel(&self.model.clone(), change_password, Self::accept, cx))
    }
}

pub struct ChangePasswordView {
    model: Entity<ChangePasswordDialog>,
    current: Entity<InputState>,
    new: Entity<InputState>,
    confirmation: Entity<InputState>,
}

impl DialogView for ChangePasswordView {
    type Model = ChangePasswordDialog;

    const WIDTH: Pixels = px(480.);

    fn new(model: Entity<ChangePasswordDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current =
            text_state(&model, |model| &model.current, |model, value| model.current = value, true, window, cx);
        let new = text_state(&model, |model| &model.new, |model, value| model.new = value, true, window, cx);
        let confirmation = text_state(
            &model,
            |model| &model.confirmation,
            |model, value| model.confirmation = value,
            true,
            window,
            cx,
        );
        Self { model, current, new, confirmation }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("ChangePassword").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.accept(cx).detach());
    }
}

impl Render for ChangePasswordView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        dialog_body()
            .child(row(tr("CurrentPassword"), password("current", tr("CurrentPassword"), &self.current), cx))
            .child(row(tr("NewPassword"), password("new", tr("NewPassword"), &self.new), cx))
            .child(row(tr("ConfirmPassword"), password("confirmation", tr("ConfirmPassword"), &self.confirmation), cx))
            .child(hint(tr("ChangePasswordHint"), cx))
            .children(error_text(&model.error, cx))
            .when(model.is_changing, |body| body.child(Progress::new("changing").loading(true)))
            .child(accept_and_cancel(&self.model.clone(), None, Self::accept, cx))
    }
}
