use super::*;

impl Operator {
    /// The exact selected record paired with the binding of the snapshot that
    /// sourced it. A held exact inspect snapshot outranks list/queue pages for
    /// the same id, so Detail never acts on a superseded page row.
    /// Picks or unpicks a suggestion for the batch.
    pub fn toggle_batch(&mut self, id: i64) {
        match self.batch.binary_search(&id) {
            Ok(i) => {
                self.batch.remove(i);
            }
            Err(i) if self.batch.len() < precept_core::operator::MAX_BATCH => {
                self.batch.insert(i, id)
            }
            Err(_) => {}
        }
        self.review = None;
    }
    /// The picked suggestions as the current list shows them (the queue on
    /// To review, else the scope's records), with that list's binding.
    pub fn batch_records(&self) -> (Vec<&PreferenceRecord>, Option<&Binding>) {
        let (records, binding) = match (&self.queue, &self.page) {
            (Some(q), _) if self.mode == ReviewMode::Inbox => (&q.records, Some(&q.binding)),
            (_, Some(p)) => (&p.records, Some(&p.binding)),
            _ => return (Vec::new(), None),
        };
        (
            records
                .iter()
                .filter(|r| r.status == "suggested" && self.batch.binary_search(&r.id).is_ok())
                .collect(),
            binding,
        )
    }
    pub(super) fn selected(&self) -> Option<(&PreferenceRecord, &Binding)> {
        let id = self.selected_id?;
        if let Some(i) = &self.inspect
            && i.record.id == id
        {
            return Some((&i.record, &i.binding));
        }
        if let Some(p) = &self.page
            && let Some(r) = p.records.iter().find(|r| r.id == id)
        {
            return Some((r, &p.binding));
        }
        if let Some(q) = &self.queue
            && let Some(r) = q.records.iter().find(|r| r.id == id)
        {
            return Some((r, &q.binding));
        }
        self.agent_confirmed.as_ref().and_then(|p| {
            p.records
                .iter()
                .find(|r| r.id == id)
                .map(|r| (r, &p.binding))
        })
    }
    pub fn record(&self) -> Option<&PreferenceRecord> {
        self.selected().map(|(r, _)| r)
    }
    /// Delete is armed only against one exact id+revision+digest with the id
    /// retyped verbatim; any drift disarms instead of widening the permission.
    pub(super) fn delete_armed_for(&self, r: &PreferenceRecord) -> bool {
        self.delete_arm.as_ref().is_some_and(|a| {
            a.retype == r.id.to_string()
                && a.id == r.id
                && a.revision == r.revision
                && a.proposal_digest == r.proposal_digest
        })
    }
    pub(super) fn clear_review_snapshots(&mut self) {
        self.queue = None;
        self.agent_confirmed = None;
        self.inspect = None;
        self.inspection = None;
        self.queue_after_id = 0;
        self.queue_watermark = 0;
        self.inspect_revision = 0;
        self.digest_expanded = false;
        self.delete_arm = None;
    }
    pub fn invalidate(&mut self) {
        self.serial += 1;
        self.follow = None;
        self.follow_up = None;
        self.review = None;
        self.export = None;
        self.export_busy = false;
        self.info = None;
        self.page = None;
        self.selected_id = None;
        self.busy = false;
        self.receipt = None;
        self.error = None;
        self.clear_review_snapshots();
        self.review_tab = ReviewTab::Queue;
        // An uncertain operation is retained for identification, never rebound.
    }
}
