use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Window,
    component::{
        ActiveTheme as _, Icon, StyledExt as _,
        button::Button,
        h_flex,
        input::{InputEvent, InputState, Textarea, TextareaState},
        label::Label,
        progress::Progress,
        v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px,
};

use super::DialogView;
use crate::{
    dialogs::{AboutDialog, Closed, ErrorReportDialog, InputDialog, MessageDialog, MessageKind, PasswordDialog},
    texts::{tr, tr_with},
    views::{
        fields::{
            accept_and_cancel, accept_button, close_button, dialog_body, dialog_buttons, error_text, hint, password,
            text, text_state, tick,
        },
        icons::{BLUE, LOGO, RED, color_of},
    },
};

pub struct AboutView {
    model: Entity<AboutDialog>,
}

impl DialogView for AboutView {
    type Model = AboutDialog;

    const WIDTH: Pixels = px(400.);

    fn new(model: Entity<AboutDialog>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { model }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("About").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |_, cx| cx.emit(Closed));
    }
}

impl Render for AboutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .items_center()
            .gap_2()
            .text_sm()
            .child(img(LOGO).size(px(112.)))
            .child(div().text_2xl().font_semibold().child("FileBoxer"))
            .child(div().text_center().pb_2().child(tr("AboutText")))
            .child(tr_with("Version", &[&env!("CARGO_PKG_VERSION")]))
            .child(tr_with("LibraryVersion", &[&fileboxer::VERSION]))
            .child(div().text_color(cx.theme().muted_foreground).child(env!("FILEBOXER_COMPILER")))
            .child(tr_with("Author", &[&env!("CARGO_PKG_AUTHORS")]))
            .child(div().pt_2().child(accept_button(tr("Ok"), Self::accept, cx)))
    }
}

pub struct MessageView {
    model: Entity<MessageDialog>,
    no: Option<FocusHandle>,
}

impl DialogView for MessageView {
    type Model = MessageDialog;

    const WIDTH: Pixels = px(460.);

    fn new(model: Entity<MessageDialog>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let no = (model.read(cx).kind == MessageKind::Question).then(|| cx.focus_handle());
        Self { model, no }
    }

    fn first_focus(&self) -> Option<&FocusHandle> {
        // The questions are about things that may not have a way back.
        self.no.as_ref()
    }

    fn title(&self, cx: &App) -> SharedString {
        self.model.read(cx).title.clone().into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| {
            if model.kind != MessageKind::Question {
                cx.emit(Closed);
            }
        });
    }
}

impl Render for MessageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let (icon, color) = match model.kind {
            MessageKind::Information => (gpui_kit::assets::IconName::Info, BLUE),
            MessageKind::Question => (gpui_kit::assets::IconName::CircleQuestionMark, BLUE),
            MessageKind::Error => (gpui_kit::assets::IconName::CircleX, RED),
        };
        let buttons = if let Some(no) = &self.no {
            let yes = accept_button(tr("Yes"), |this: &mut Self, cx| this.model.update(cx, MessageDialog::accept), cx);
            let model = self.model.clone();
            let no = Button::new("close")
                .outline()
                .min_w(px(80.))
                .label(tr("No"))
                .track_focus(no)
                .on_click(move |_, _, cx| model.update(cx, |_, cx| cx.emit(Closed)));
            vec![yes, no.into_any_element()]
        } else {
            vec![accept_button(tr("Ok"), Self::accept, cx)]
        };
        let message = self.model.read(cx).message.clone();
        dialog_body()
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(Icon::new(icon).flex_none().size_8().text_color(color_of(color)))
                    .child(div().flex_1().min_w_0().pt_1().child(Label::new(message).id("message").selectable(true))),
            )
            .child(dialog_buttons(None, buttons))
    }
}

pub struct InputView {
    model: Entity<InputDialog>,
    value: Entity<InputState>,
}

impl DialogView for InputView {
    type Model = InputDialog;

    const WIDTH: Pixels = px(420.);

    fn new(model: Entity<InputDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = text_state(&model, |model| &model.value, |model, value| model.value = value, false, window, cx);
        value.update(cx, |input, cx| input.select_all(window, cx));
        Self { model, value }
    }

    fn title(&self, cx: &App) -> SharedString {
        self.model.read(cx).title.clone().into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, InputDialog::accept);
    }
}

impl Render for InputView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        dialog_body()
            .child(tr("Name"))
            .child(text("name", tr("Name"), &self.value))
            .children(error_text(&self.model.read(cx).error, cx))
            .child(accept_and_cancel(&self.model.clone(), None, Self::accept, cx))
    }
}

pub struct PasswordView {
    model: Entity<PasswordDialog>,
    password: Entity<InputState>,
}

impl DialogView for PasswordView {
    type Model = PasswordDialog;

    const WIDTH: Pixels = px(420.);

    fn new(model: Entity<PasswordDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let password =
            text_state(&model, |model| &model.password, |model, value| model.password = value, true, window, cx);
        Self { model, password }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("PasswordTitle").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.accept(cx).detach());
    }
}

impl Render for PasswordView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        dialog_body()
            .child(tr("PasswordPrompt"))
            .child(div().font_semibold().truncate().child(model.disk_name()))
            .child(password("password", tr("Password"), &self.password))
            .children(error_text(&model.error, cx))
            .when(model.is_opening, |body| body.child(Progress::new("opening").loading(true)))
            .child(accept_and_cancel(&self.model.clone(), None, Self::accept, cx))
    }
}

pub struct ErrorReportView {
    model: Entity<ErrorReportDialog>,
    comments: Entity<TextareaState>,
    details: Entity<TextareaState>,
}

impl DialogView for ErrorReportView {
    type Model = ErrorReportDialog;

    const WIDTH: Pixels = px(600.);

    fn new(model: Entity<ErrorReportDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        let comments = cx.new(|cx| TextareaState::new(window, cx).rows(3));
        let changed = model.clone();
        cx.subscribe(&comments, move |_, comments, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = comments.read(cx).value().to_string();
                changed.update(cx, |model, _| model.comments = value);
            }
        })
        .detach();
        let details = model.read(cx).report.details.clone();
        let details = cx.new(|cx| TextareaState::new(window, cx).rows(8).default_value(details));
        Self { model, comments, details }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("ErrorReport").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, ErrorReportDialog::save);
    }
}

impl Render for ErrorReportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let saved = model.saved_path.as_ref().map(|path| path.display().to_string());
        dialog_body()
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(
                        Icon::new(gpui_kit::assets::IconName::CircleX).flex_none().size_8().text_color(color_of(RED)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(tr("ErrorReportText"))
                            .child(div().font_semibold().child(model.report.message.clone())),
                    ),
            )
            .child(tr("ErrorReportComments"))
            .child(Textarea::new(&self.comments).aria_label(tr("ErrorReportComments")))
            .child(tr("ErrorReportDetails"))
            .child(
                div()
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(Textarea::new(&self.details).aria_label(tr("ErrorReportDetails")).readonly(true).text_xs()),
            )
            .child(tick("do-not-ask", tr("DoNotAskAgain"), model.do_not_ask_again, &self.model, |model, value| {
                model.do_not_ask_again = value;
            }))
            .when_some(saved, |body, path| {
                body.child(hint(tr("ErrorReportSaved"), cx)).child(Label::new(path).id("saved").selectable(true))
            })
            .children(error_text(&model.error, cx))
            .child(dialog_buttons(
                None,
                [accept_button(tr("SaveReport"), Self::accept, cx), close_button(tr("Close"), &self.model)],
            ))
    }
}
