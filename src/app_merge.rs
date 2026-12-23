// Included in app.rs: ordered merge is a normal draft mode, never a popup that bypasses the sidebar.

impl ConverterApp {
    /// Why the current draft cannot yet be sealed as an ordered merge. `None`
    /// means the normal Add to Queue action is ready. Merge uses the very same
    /// draft, sidebar parameters, per-file trim and subtitles as every other kind.
    fn merge_draft_problem(&self) -> Option<&'static str> {
        if !self.draft_merge {
            return None;
        }
        if self.queue.len() < 2 {
            return Some("merge_need_two_hint");
        }
        if self.queue.iter().any(|f| self.extras.get(&f.id).map(|e| !e.burn_in && !e.subtitles.is_empty()).unwrap_or(false)) {
            return Some("merge_soft_subs_short");
        }
        None
    }

    /// Move one draft row to a new index, keeping the row selection attached
    /// to the same source files. Only the order changes; trim, subtitle and
    /// other per-file extras are keyed by stable ids and follow the clip.
    fn move_draft_item(&mut self, id: ItemId, to: usize) {
        let Some(from) = self.queue.iter().position(|f| f.id == id) else { return };
        if self.queue.len() < 2 {
            return;
        }
        let to = to.min(self.queue.len() - 1);
        if from == to {
            return;
        }
        let focused_id = self.focus_idx.and_then(|i| self.queue.get(i)).map(|f| f.id);
        let anchor_id = self.anchor_idx.and_then(|i| self.queue.get(i)).map(|f| f.id);
        let selected_ids: Vec<ItemId> = self.selected.iter().filter_map(|i| self.queue.get(*i)).map(|f| f.id).collect();
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        let index_of = |items: &[FileItem], wanted: ItemId| items.iter().position(|f| f.id == wanted);
        self.selected = selected_ids.into_iter().filter_map(|id| index_of(&self.queue, id)).collect();
        self.focus_idx = focused_id.and_then(|id| index_of(&self.queue, id));
        self.anchor_idx = anchor_id.and_then(|id| index_of(&self.queue, id));
        self.preview_dirty = true;
        self.scroll_to_idx = Some(to);
    }

    }
