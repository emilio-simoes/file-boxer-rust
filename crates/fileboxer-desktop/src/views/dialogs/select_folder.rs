use gpui_kit::{
    App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    Render, ScrollStrategy, SharedString, Styled as _, UniformListScrollHandle, Window,
    component::{ActiveTheme as _, StyledExt as _, scroll::ScrollableElement as _},
    div, px, uniform_list,
};

use super::DialogView;
use crate::{
    dialogs::SelectFolderDialog,
    entries::TreeStep,
    texts::tr,
    views::{
        fields::{accept_and_cancel, dialog_body, error_text, plain_button},
        tree,
    },
};

pub struct SelectFolderView {
    model: Entity<SelectFolderDialog>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl DialogView for SelectFolderView {
    type Model = SelectFolderDialog;

    const WIDTH: Pixels = px(480.);

    fn new(model: Entity<SelectFolderDialog>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |this, _, cx| {
            this.reveal(cx);
            cx.notify();
        })
        .detach();
        let this = Self { model, focus: cx.focus_handle(), scroll: UniformListScrollHandle::new() };
        this.reveal(cx);
        this
    }

    fn first_focus(&self) -> Option<&FocusHandle> {
        Some(&self.focus)
    }

    fn title(&self, cx: &App) -> SharedString {
        self.model.read(cx).title.clone().into()
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, SelectFolderDialog::accept);
    }
}

impl SelectFolderView {
    fn reveal(&self, cx: &App) {
        let model = self.model.read(cx);
        if let Some(position) = model.tree.position(&model.selected) {
            self.scroll.scroll_to_item(position, ScrollStrategy::Nearest);
        }
    }

    fn press(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if let Some(step) = model.tree.step(&model.selected, &event.keystroke.key) {
            cx.stop_propagation();
            self.model.update(cx, |model, cx| match step {
                TreeStep::Select(path) => model.select(path, cx),
                TreeStep::Expand(path, is_expanded) => model.set_expanded(&path, is_expanded, cx),
            });
        }
    }
}

impl Render for SelectFolderView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let rows = {
            let model = self.model.clone();
            uniform_list("folders", self.model.read(cx).tree.rows().len(), move |range, _, cx| {
                let dialog = model.read(cx);
                range
                    .map(|position| {
                        let item = &dialog.tree.rows()[position];
                        let (toggled, selected) = (model.clone(), model.clone());
                        tree::folder_row(
                            item,
                            &dialog.disk_name,
                            item.path == dialog.selected,
                            move |path, is_expanded, _, cx| {
                                toggled.update(cx, |model, cx| model.set_expanded(path, is_expanded, cx));
                            },
                            move |path, _, cx| selected.update(cx, |model, cx| model.select(path.clone(), cx)),
                            cx,
                        )
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .size_full()
        };
        let create = plain_button("create-folder", tr("CreateFolder"), &self.model, |model, cx| {
            model.create_folder(cx).detach();
        });
        dialog_body()
            .child(
                div()
                    .id("tree")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::press))
                    .h(px(300.))
                    .p_1()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .child(rows)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(div().font_semibold().truncate().child(model.selected.to_string()))
            .children(error_text(&model.error, cx))
            .child(accept_and_cancel(&self.model.clone(), Some(create.into_any_element()), Self::accept, cx))
    }
}
