use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, SharedString, Styled as _, Window,
    component::{
        Disableable as _,
        input::InputState,
        tab::{Tab, TabBar},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::DialogView;
use crate::{
    dialogs::OptionsDialog,
    texts::{Language, tr},
    views::fields::{
        ChoiceState, accept_and_cancel, choice, choice_state, dialog_body, error_text, hint, path_box, plain_button,
        row, text, text_state, tick,
    },
};

pub struct OptionsView {
    model: Entity<OptionsDialog>,
    page: usize,
    language: ChoiceState<Option<Language>>,
    log_folder: Entity<InputState>,
}

impl DialogView for OptionsView {
    type Model = OptionsDialog;

    const WIDTH: Pixels = px(600.);

    fn new(model: Entity<OptionsDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let languages = [(None, tr("SystemLanguage").into())]
            .into_iter()
            .chain(Language::ALL.into_iter().map(|language| (Some(language), language.name().into())));
        let current = model.read(cx).settings.language;
        let language =
            choice_state(&model, languages, &current, |model, value| model.settings.language = value, window, cx);
        let shown = language.clone();
        // The original preferences can be restored while the dialog is open.
        cx.observe_in(&model, window, move |_, model, window, cx| {
            let wanted = model.read(cx).settings.language;
            if shown.read(cx).selected_value() != Some(&wanted) {
                shown.update(cx, |state, cx| state.set_selected_value(&wanted, window, cx));
            }
        })
        .detach();
        let log_folder =
            text_state(&model, |model| &model.log_folder, |model, value| model.log_folder = value, false, window, cx);
        Self { model, page: 0, language, log_folder }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("Options").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.accept(cx).detach());
    }
}

impl OptionsView {
    fn general(&self, cx: &App) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let settings = &model.settings;
        v_flex()
            .gap_3()
            .child(row(tr("Language"), choice("language", tr("Language"), &self.language), cx))
            .child(tick("show-hidden", tr("OptionShowHidden"), settings.show_hidden, &self.model, |model, value| {
                model.settings.show_hidden = value;
            }))
            .child(tick(
                "double-click",
                tr("OptionDoubleClick"),
                settings.double_click_shows_properties,
                &self.model,
                |model, value| model.settings.double_click_shows_properties = value,
            ))
            .child(tick("debug-mode", tr("OptionDebugMode"), settings.debug_mode, &self.model, |model, value| {
                model.settings.debug_mode = value;
            }))
            .child(
                div().pl_6().child(
                    tick("save-log", tr("OptionSaveLog"), settings.save_log_on_exit, &self.model, |model, value| {
                        model.settings.save_log_on_exit = value;
                    })
                    .disabled(!settings.debug_mode),
                ),
            )
            .child(row(
                tr("LogFolder"),
                path_box(
                    text("log-folder", tr("LogFolder"), &self.log_folder),
                    &self.model,
                    |model, cx| model.browse(cx).detach(),
                    false,
                ),
                cx,
            ))
    }

    fn advanced(&self, cx: &App) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        v_flex()
            .items_start()
            .gap_3()
            .child(tick(
                "advanced",
                tr("OptionAdvancedMode"),
                model.settings.advanced_mode,
                &self.model,
                |model, value| {
                    model.settings.advanced_mode = value;
                },
            ))
            .when(model.can_associate(), |page| {
                page.child(tick(
                    "association",
                    tr("OptionAssociation"),
                    model.is_associated,
                    &self.model,
                    |model, value| {
                        model.is_associated = value;
                    },
                ))
            })
            .child(plain_button("restore-defaults", tr("RestoreDefaults"), &self.model, |model, cx| {
                model.restore_defaults(cx).detach();
            }))
    }

    fn others(&self, cx: &App) -> impl IntoElement + use<> {
        let is_checked = self.model.read(cx).settings.offer_error_reports;
        v_flex()
            .gap_3()
            .child(tick("error-reports", tr("OptionErrorReports"), is_checked, &self.model, |model, value| {
                model.settings.offer_error_reports = value;
            }))
            .child(hint(tr("OptionErrorReportsHint"), cx))
    }
}

impl Render for OptionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            0 => self.general(cx).into_any_element(),
            1 => self.advanced(cx).into_any_element(),
            _ => self.others(cx).into_any_element(),
        };
        dialog_body()
            .child(
                TabBar::new("pages")
                    .underline()
                    .selected_index(self.page)
                    .on_click(cx.listener(|this, page, _, cx| {
                        this.page = *page;
                        cx.notify();
                    }))
                    .children(["General", "Advanced", "Others"].map(|key| Tab::new().label(tr(key)))),
            )
            .child(div().pt_2().min_h(px(230.)).child(page))
            .children(error_text(&self.model.read(cx).error, cx))
            .child(accept_and_cancel(&self.model.clone(), None, Self::accept, cx))
    }
}
