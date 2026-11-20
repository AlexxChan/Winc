//! 各窗格以标签栏开头的一段记录固定标签，无需为文档额外分配状态。

use super::PaneId;
use crate::Editor;

impl Editor {
    /// 前台窗格中排在标签栏最前面的固定标签个数。
    pub fn pinned_tab_count(&self) -> usize {
        self.panes.pinned
    }

    /// 窗格 `pane` 的固定标签个数；窗格不存在时返回零。
    pub fn pane_pinned_tab_count(&self, pane: PaneId) -> usize {
        if pane == self.panes.focused {
            self.pinned_tab_count()
        } else {
            self.panes.other(pane).map_or(0, |p| p.pinned)
        }
    }

    /// 固定或取消固定前台窗格的标签，放在相应分组的边界；越界时忽略。
    pub fn set_tab_pinned(&mut self, index: usize, pinned: bool) {
        let count = self.panes.pinned;
        if index >= self.tab_count() || (index < count) == pinned {
            return;
        }
        let boundary = if pinned { count } else { count - 1 };
        self.reorder_document(index, boundary);
        self.panes.pinned = if pinned { count + 1 } else { boundary };
    }

    pub(crate) fn remove_pinned_slot(&mut self, index: usize) {
        if index < self.panes.pinned {
            self.panes.pinned -= 1;
        }
    }
}
