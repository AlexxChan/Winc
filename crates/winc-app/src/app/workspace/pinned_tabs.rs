//! 固定标签及按标签栏顺序选择标签。

use winc_editor::DocumentId;

use crate::app::App;

impl App {
    pub(in crate::app) fn pin_tab(&mut self, index: usize, pinned: bool) {
        self.keep_tab(index);
        self.editor.set_tab_pinned(index, pinned);
        self.relayout();
        self.reveal_active();
        self.request_redraw();
    }

    pub(in crate::app) fn tab_drag_group(
        &self,
        id: DocumentId,
        mut selection: Vec<DocumentId>,
    ) -> Vec<DocumentId> {
        let count = self.editor.pinned_tab_count();
        if count > 0 {
            let pinned = |id| self.editor.index_of(id).is_some_and(|i| i < count);
            let retain_pinned = pinned(id);
            selection.retain(|&id| pinned(id) == retain_pinned);
        }
        selection
    }

    pub(in crate::app) fn select_numbered_tab(&mut self, index: usize) {
        if index < self.editor.tab_count() {
            self.activate_tab(index);
        }
    }
}
