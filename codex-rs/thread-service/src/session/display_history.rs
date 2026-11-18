//! Live display ownership. Checkpoint post responses borrow their identical
//! replacement sequence until a caller requests a complete owned snapshot.
use protocol::models::ResponseItem;
use protocol::protocol::RolloutItem;

#[derive(Default)]
pub(crate) struct DisplayRolloutItems {
    groups: Vec<Group>,
    capacity_sample_attempted: bool,
    #[cfg(test)]
    full_materializations: std::cell::Cell<usize>,
    #[cfg(test)]
    local_materializations: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::CompactedItem;

    fn assert_items(actual: &[RolloutItem], expected: &[RolloutItem]) {
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    fn response(text: &str) -> ResponseItem {
        ResponseItem::Message {
            id: Some("same-id".into()),
            role: "assistant".into(),
            content: vec![protocol::models::ContentItem::OutputText { text: text.into() }],
            phase: None,
        }
    }

    fn checkpoint(replacement: Option<Vec<ResponseItem>>) -> Vec<RolloutItem> {
        let mut items = vec![RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: replacement.clone(),
            visible_replacement_history_len: Some(0),
        })];
        items.extend(
            replacement
                .into_iter()
                .flatten()
                .map(RolloutItem::ResponseItem),
        );
        items
    }

    #[test]
    fn checkpoints_preserve_full_order_and_fields_without_retaining_post_copies() {
        let prefix = RolloutItem::ResponseItem(response("old prefix"));
        let mut display = DisplayRolloutItems::from(vec![prefix.clone()]);
        let mut expected = vec![prefix];
        for replacement in [
            None,
            Some(vec![]),
            Some(vec![response("one"), response("two")]),
        ] {
            let items = checkpoint(replacement);
            display.append_checkpoint(&items);
            expected.extend(items);
        }
        assert_eq!(display.materializations(), (0, 0));
        assert_eq!(display.len(), expected.len());
        assert_eq!(display.retained_items().count() + 2, expected.len());
        assert_items(&display.to_vec(), &expected);
        assert_eq!(display.materializations(), (1, 0));
    }

    #[test]
    fn mismatched_or_interleaved_checkpoint_falls_back_losslessly() {
        for mut items in [
            checkpoint(Some(vec![response("nested")])),
            checkpoint(Some(vec![response("nested"), response("second")])),
        ] {
            items[1] = RolloutItem::ResponseItem(response("different"));
            let mut display = DisplayRolloutItems::default();
            display.append_checkpoint(&items);
            assert_eq!(display.retained_items().count(), items.len());
            assert_items(&display.to_vec(), &items);
        }
        let mut items = checkpoint(Some(vec![response("nested")]));
        items.push(RolloutItem::ResponseItem(response("unexpected suffix")));
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&items);
        assert_eq!(display.retained_items().count(), items.len());
        assert_items(&display.to_vec(), &items);
    }

    #[test]
    fn insertion_expands_only_target_group_and_keeps_nested_responses_independent() {
        let first = checkpoint(Some(vec![response("first")]));
        let second = checkpoint(Some(vec![response("second")]));
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&first);
        display.append_checkpoint(&second);
        let inserted = RolloutItem::ResponseItem(response("inserted"));
        display.insert(1, inserted.clone());
        assert_eq!(display.materializations(), (0, 1));
        assert!(matches!(&display.groups[1], Group::Checkpoint { .. }));
        let Group::Items(items) = &mut display.groups[0] else {
            panic!("expanded group")
        };
        items[2] = RolloutItem::ResponseItem(response("changed independent post"));
        let RolloutItem::Compacted(compacted) = &items[0] else {
            panic!("compacted")
        };
        assert_eq!(compacted.replacement_history, Some(vec![response("first")]));
        let mut expected = first;
        expected.insert(1, inserted);
        expected[2] = RolloutItem::ResponseItem(response("changed independent post"));
        expected.extend(second);
        assert_items(&display.to_vec(), &expected);
    }
}

enum Group {
    Items(Vec<RolloutItem>),
    Checkpoint {
        compacted: RolloutItem,
        suffix: Vec<RolloutItem>,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum DisplayItemRef<'a> {
    Stored(&'a RolloutItem),
    PostResponse(&'a ResponseItem),
}

impl DisplayItemRef<'_> {
    fn owned(self) -> RolloutItem {
        match self {
            Self::Stored(item) => item.clone(),
            Self::PostResponse(item) => RolloutItem::ResponseItem(item.clone()),
        }
    }
}

impl Group {
    fn parts(&self) -> (&[RolloutItem], &[ResponseItem], &[RolloutItem]) {
        match self {
            Self::Items(items) => (items, &[], &[]),
            Self::Checkpoint { compacted, suffix } => {
                let RolloutItem::Compacted(item) = compacted else {
                    unreachable!()
                };
                (
                    std::slice::from_ref(compacted),
                    item.replacement_history
                        .as_deref()
                        .expect("validated checkpoint"),
                    suffix,
                )
            }
        }
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = DisplayItemRef<'_>> + Clone {
        let (head, post, suffix) = self.parts();
        head.iter()
            .map(DisplayItemRef::Stored)
            .chain(post.iter().map(DisplayItemRef::PostResponse))
            .chain(suffix.iter().map(DisplayItemRef::Stored))
    }

    fn len(&self) -> usize {
        let (head, post, suffix) = self.parts();
        head.len() + post.len() + suffix.len()
    }
}

impl From<Vec<RolloutItem>> for DisplayRolloutItems {
    fn from(items: Vec<RolloutItem>) -> Self {
        let mut result = Self::default();
        result.extend(items);
        result
    }
}

impl DisplayRolloutItems {
    pub(super) fn capacity_sample(&mut self) -> Option<super::payload_capacity_probe::Sample> {
        use super::payload_capacity_probe as probe;
        if !probe::claim(&mut self.capacity_sample_attempted, || !self.groups.is_empty(), false) {
            return None;
        }
        Some(self.measure_capacity())
    }

    pub(super) fn measure_capacity(&self) -> super::payload_capacity_probe::Sample {
        use super::payload_capacity_probe as probe;
        let mut sample = probe::Sample::new::<Group>(0, self.groups.capacity(), self.groups.len());
        for slot in 0..sample.roots_selected {
            let group = &self.groups[probe::index(self.groups.len(), sample.roots_selected, slot)];
            sample.root(|walker| match group {
                Group::Items(items) => walker.vector(items, |walker, item| walker.rollout(item)),
                Group::Checkpoint { compacted, suffix } => {
                    walker.rollout(compacted);
                    walker.vector(suffix, |walker, item| walker.rollout(item));
                }
            });
        }
        sample
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = DisplayItemRef<'_>> + Clone {
        self.groups.iter().flat_map(Group::iter)
    }

    /// These consumers intentionally inspect stored events/meta/markers only.
    pub(crate) fn stored_items(&self) -> impl DoubleEndedIterator<Item = &RolloutItem> + Clone {
        self.iter().filter_map(|item| match item {
            DisplayItemRef::Stored(item) => Some(item),
            DisplayItemRef::PostResponse(_) => None,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.groups.iter().map(Group::len).sum()
    }

    pub(crate) fn to_vec(&self) -> Vec<RolloutItem> {
        #[cfg(test)]
        self.full_materializations
            .set(self.full_materializations.get() + 1);
        self.iter().map(DisplayItemRef::owned).collect()
    }

    pub(crate) fn extend(&mut self, items: Vec<RolloutItem>) {
        if items.is_empty() {
            return;
        }
        if let Some(Group::Items(tail)) = self.groups.last_mut() {
            tail.extend(items);
        } else {
            self.groups.push(Group::Items(items));
        }
    }

    pub(crate) fn extend_from_slice(&mut self, items: &[RolloutItem]) {
        self.extend(items.to_vec());
    }

    pub(crate) fn append_checkpoint(&mut self, items: &[RolloutItem]) {
        let Some(RolloutItem::Compacted(compacted)) = items.first() else {
            self.extend_from_slice(items);
            return;
        };
        let Some(replacement) = compacted.replacement_history.as_ref() else {
            self.extend_from_slice(items);
            return;
        };
        let Some(post) = items.get(1..1 + replacement.len()) else {
            self.extend_from_slice(items);
            return;
        };
        let equal = post.iter().zip(replacement).all(|(post, replacement)| {
            matches!(post, RolloutItem::ResponseItem(item) if item == replacement)
        });
        let suffix = &items[1 + replacement.len()..];
        if !equal
            || suffix
                .iter()
                .any(|item| !matches!(item, RolloutItem::TurnContext(_) | RolloutItem::EventMsg(_)))
        {
            self.extend_from_slice(items);
            return;
        }
        self.groups.push(Group::Checkpoint {
            compacted: items[0].clone(),
            suffix: suffix.to_vec(),
        });
    }

    /// Retractions/canonicalization only mutate event records. Virtual responses
    /// are not event aliases and are never silently changed through this method.
    pub(crate) fn retain_events(&mut self, mut keep: impl FnMut(&RolloutItem) -> bool) {
        for group in &mut self.groups {
            let items = match group {
                Group::Items(items) => items,
                Group::Checkpoint { suffix, .. } => suffix,
            };
            items.retain(|item| !matches!(item, RolloutItem::EventMsg(_)) || keep(item));
        }
    }

    pub(crate) fn stored_at(&self, index: usize) -> Option<&RolloutItem> {
        match self.iter().nth(index)? {
            DisplayItemRef::Stored(item) => Some(item),
            DisplayItemRef::PostResponse(_) => None,
        }
    }

    pub(crate) fn insert(&mut self, mut index: usize, item: RolloutItem) {
        for group_index in 0..self.groups.len() {
            let len = self.groups[group_index].len();
            if index > len {
                index -= len;
                continue;
            }
            match &mut self.groups[group_index] {
                Group::Items(items) => items.insert(index, item),
                Group::Checkpoint { compacted, suffix } => {
                    let RolloutItem::Compacted(compact) = compacted else {
                        unreachable!()
                    };
                    let suffix_start = 1 + compact.replacement_history.as_ref().unwrap().len();
                    if index >= suffix_start {
                        suffix.insert(index - suffix_start, item);
                    } else if index == 0 {
                        self.groups.insert(group_index, Group::Items(vec![item]));
                    } else {
                        // Editing one formerly independent post response must not
                        // mutate its nested replacement. Only this group expands.
                        let mut expanded: Vec<_> = self.groups[group_index]
                            .iter()
                            .map(DisplayItemRef::owned)
                            .collect();
                        expanded.insert(index, item);
                        self.groups[group_index] = Group::Items(expanded);
                        #[cfg(test)]
                        {
                            self.local_materializations += 1;
                        }
                    }
                }
            }
            return;
        }
        self.extend(vec![item]);
    }

    #[cfg(test)]
    pub(crate) fn materializations(&self) -> (usize, usize) {
        (
            self.full_materializations.get(),
            self.local_materializations,
        )
    }

    #[cfg(test)]
    pub(crate) fn retained_items(&self) -> impl Iterator<Item = &RolloutItem> {
        self.groups.iter().flat_map(|group| {
            let (head, _, suffix) = group.parts();
            head.iter().chain(suffix)
        })
    }

    #[cfg(test)]
    pub(crate) fn container_capacity_bytes(&self) -> usize {
        self.groups.capacity() * std::mem::size_of::<Group>()
            + self
                .groups
                .iter()
                .map(|group| match group {
                    Group::Items(items) => items.capacity() * std::mem::size_of::<RolloutItem>(),
                    Group::Checkpoint { suffix, .. } => {
                        suffix.capacity() * std::mem::size_of::<RolloutItem>()
                    }
                })
                .sum::<usize>()
    }
}
