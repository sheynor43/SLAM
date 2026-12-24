//! Settings dropdowns laid out on other threads on their way to the draw thread, and the
//! replaced ones back: the draw thread neither lays out nor frees them.

use slam_ui::widgets::DropdownView;

/// The draw thread's end: new dropdowns of one row in, replaced ones back to be freed.
pub struct DropdownViews {
    pub(crate) views: rtrb::Consumer<DropdownView>,
    pub(crate) old: rtrb::Producer<DropdownView>,
}

impl DropdownViews {
    /// The newest dropdown, if one arrived. Does not allocate.
    pub fn take(&mut self) -> Option<DropdownView> {
        let mut latest = None;
        while let Ok(view) = self.views.pop() {
            if let Some(older) = latest.replace(view) {
                self.give_back(older);
            }
        }
        latest
    }

    /// Hands a replaced dropdown to the thread that made it to free. With its ring full the
    /// view is freed here: more lists than the ring holds before that thread empties it.
    pub fn give_back(&mut self, view: DropdownView) {
        let _ = self.old.push(view);
    }
}
