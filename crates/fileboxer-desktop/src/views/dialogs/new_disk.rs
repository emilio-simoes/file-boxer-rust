use fileboxer::{ClusterSize, Compression, Encryption};
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window,
    component::{Disableable as _, StyledExt as _, input::InputState, progress::Progress, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::DialogView;
use crate::{
    dialogs::{NewDiskDialog, NewDiskPage},
    formatting::size,
    texts::{tr, tr_with},
    views::fields::{
        ChoiceState, accept_button, choice, choice_state, close_button, dialog_body, dialog_buttons, error_text,
        heading, password, path_box, plain_button, row, text, text_state, tick,
    },
};

pub struct NewDiskView {
    model: Entity<NewDiskDialog>,
    page: NewDiskPage,
    focus: FocusHandle,
    location: Entity<InputState>,
    label: Entity<InputState>,
    owner: Entity<InputState>,
    encryption: ChoiceState<Encryption>,
    password: Entity<InputState>,
    confirmation: Entity<InputState>,
    compression: ChoiceState<Compression>,
    maximum_size: ChoiceState<Option<u64>>,
    custom_size: Entity<InputState>,
    cluster_size: ChoiceState<ClusterSize>,
}

impl DialogView for NewDiskView {
    type Model = NewDiskDialog;

    const WIDTH: Pixels = px(580.);

    fn new(model: Entity<NewDiskDialog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&model, window, |this, model, window, cx| {
            // What had the focus may not be in the next page, and the keys must still work.
            let page = model.read(cx).page;
            if std::mem::replace(&mut this.page, page) != page {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        let m = &model;
        let encryptions = [(Encryption::Aes256Gcm, "AES-256-GCM"), (Encryption::ChaCha20Poly1305, "ChaCha20-Poly1305")];
        let compressions = [(Compression::Zstandard, "Zstandard"), (Compression::Brotli, "Brotli")];
        let clusters = ClusterSize::ALL.into_iter().map(|value| {
            let bytes = size(value.bytes());
            let title = if value == ClusterSize::Default { tr_with("SizeDefault", &[&bytes]) } else { bytes };
            (value, title.into())
        });
        let sizes = NewDiskDialog::maximum_sizes().into_iter().map(|(value, title)| (value, title.into()));
        let (encryption, compression, maximum_size, cluster_size) = {
            let model = m.read(cx);
            (model.encryption, model.compression, model.maximum_size, model.cluster_size)
        };
        let custom_size =
            text_state(m, |model| &model.custom_size, |model, value| model.custom_size = value, false, window, cx);
        custom_size.update(cx, |input, cx| input.set_placeholder(tr("SizeExample"), window, cx));
        Self {
            page: m.read(cx).page,
            focus: cx.focus_handle(),
            location: text_state(m, |model| &model.location, |model, value| model.location = value, false, window, cx),
            label: text_state(m, |model| &model.label, |model, value| model.label = value, false, window, cx),
            owner: text_state(m, |model| &model.owner, |model, value| model.owner = value, false, window, cx),
            encryption: choice_state(
                m,
                encryptions.map(|(value, title)| (value, title.into())),
                &encryption,
                |model, value| model.encryption = value,
                window,
                cx,
            ),
            password: text_state(m, |model| &model.password, |model, value| model.password = value, true, window, cx),
            confirmation: text_state(
                m,
                |model| &model.confirmation,
                |model, value| model.confirmation = value,
                true,
                window,
                cx,
            ),
            compression: choice_state(
                m,
                compressions.map(|(value, title)| (value, title.into())),
                &compression,
                |model, value| model.compression = value,
                window,
                cx,
            ),
            maximum_size: choice_state(m, sizes, &maximum_size, |model, value| model.maximum_size = value, window, cx),
            custom_size,
            cluster_size: choice_state(
                m,
                clusters,
                &cluster_size,
                |model, value| model.cluster_size = value,
                window,
                cx,
            ),
            model,
        }
    }

    fn title(&self, _: &App) -> SharedString {
        tr("NewDiskTitle").into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.accept(cx).detach());
    }
}

impl NewDiskView {
    fn location_rows(&self, cx: &App) -> AnyElement {
        let browse = |model: &mut NewDiskDialog, cx: &mut Context<NewDiskDialog>| model.browse(cx).detach();
        let location = text("location", tr("Location"), &self.location);
        v_flex()
            .gap_2()
            .child(row(tr("Location"), path_box(location, &self.model, browse, self.model.read(cx).is_creating), cx))
            .child(row(tr("Label"), text("label", tr("Label"), &self.label), cx))
            .child(row(tr("Owner"), text("owner", tr("Owner"), &self.owner), cx))
            .into_any_element()
    }

    fn security_rows(&self, cx: &App) -> AnyElement {
        let is_encrypted = self.model.read(cx).is_encrypted;
        v_flex()
            .gap_2()
            .child(tick("encrypt", tr("Encrypt"), is_encrypted, &self.model, |model, value| model.is_encrypted = value))
            .child(row(
                tr("Algorithm"),
                choice("encryption", tr("Algorithm"), &self.encryption).disabled(!is_encrypted),
                cx,
            ))
            .child(row(
                tr("Password"),
                password("password", tr("Password"), &self.password).disabled(!is_encrypted),
                cx,
            ))
            .child(row(
                tr("ConfirmPassword"),
                password("confirmation", tr("ConfirmPassword"), &self.confirmation).disabled(!is_encrypted),
                cx,
            ))
            .into_any_element()
    }

    fn compression_rows(&self, cx: &App) -> AnyElement {
        let is_compressed = self.model.read(cx).is_compressed;
        v_flex()
            .gap_2()
            .child(tick("compress", tr("Compress"), is_compressed, &self.model, |model, value| {
                model.is_compressed = value
            }))
            .child(row(
                tr("Algorithm"),
                choice("compression", tr("Algorithm"), &self.compression).disabled(!is_compressed),
                cx,
            ))
            .into_any_element()
    }

    fn size_rows(&self, cx: &App) -> AnyElement {
        v_flex()
            .gap_2()
            .child(row(tr("MaximumSize"), choice("maximum-size", tr("MaximumSize"), &self.maximum_size), cx))
            .when(self.model.read(cx).maximum_size.is_none(), |rows| {
                rows.child(row(tr("CustomSize"), text("custom-size", tr("CustomSize"), &self.custom_size), cx))
            })
            .child(row(tr("ClusterSize"), choice("cluster-size", tr("ClusterSize"), &self.cluster_size), cx))
            .into_any_element()
    }

    fn wizard_page(&self, cx: &App) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let page = v_flex().min_h(px(250.)).gap_3();
        match model.page {
            NewDiskPage::Location => {
                page.child(heading(tr("LocationPage"))).child(tr("LocationPageText")).child(self.location_rows(cx))
            }
            NewDiskPage::Security => {
                page.child(heading(tr("SecurityPage"))).child(tr("SecurityPageText")).child(self.security_rows(cx))
            }
            NewDiskPage::Options => page
                .child(heading(tr("OptionsPage")))
                .child(tr("OptionsPageText"))
                .child(self.compression_rows(cx))
                .child(self.size_rows(cx)),
            NewDiskPage::Finished => page
                .child(heading(tr("FinishedPage")))
                .child(tr("FinishedPageText"))
                .child(div().font_semibold().child(model.location.clone())),
        }
    }
}

impl Render for NewDiskView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accept = accept_button(self.model.read(cx).accept_text(), Self::accept, cx);
        let model = self.model.read(cx);
        let is_advanced = model.is_advanced;
        let (left, right) = if model.page == NewDiskPage::Finished {
            (None, vec![accept])
        } else {
            let mode = if is_advanced { tr("WizardButton") } else { tr("AdvancedModeButton") };
            let mode = plain_button("mode", mode, &self.model, move |model, cx| model.set_advanced(!is_advanced, cx))
                .disabled(model.is_creating);
            let mut right = vec![accept, close_button(tr("Cancel"), &self.model)];
            if !is_advanced {
                let previous = plain_button("previous", tr("Previous"), &self.model, NewDiskDialog::go_back)
                    .min_w(px(80.))
                    .disabled(!model.can_go_back());
                right.insert(0, previous.into_any_element());
            }
            (Some(mode.into_any_element()), right)
        };
        dialog_body()
            .track_focus(&self.focus)
            .map(|body| {
                if is_advanced {
                    body.child(self.location_rows(cx))
                        .child(self.size_rows(cx))
                        .child(self.compression_rows(cx))
                        .child(self.security_rows(cx))
                } else {
                    body.child(self.wizard_page(cx))
                }
            })
            .children(error_text(&model.error, cx))
            .when(model.is_creating, |body| body.child(Progress::new("creating").loading(true)))
            .child(dialog_buttons(left, right))
    }
}
