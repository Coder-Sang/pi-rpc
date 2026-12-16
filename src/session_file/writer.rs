//! Incremental native-session output with compact branch metadata.
use super::{
    SessionHeader, SessionLimits, SessionUserContentBlock, editable, fields, file_images,
    validate_message,
};
use crate::{
    Error, Result, codec,
    protocol::{EntryData, SessionEntry},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io::Write,
};

/// Writes native-v3 JSONL without accumulating input entries or encoded records.
///
/// The writer retains IDs, ancestry and editability metadata, and unresolved
/// label targets, but not earlier message bodies. Callers can release each
/// entry after writing it. This is synchronous I/O; use a `BufWriter<File>`
/// when writing to a file.
///
/// Output is not transactional: an error or early drop can leave bytes in the
/// writer. Always stage output separately from the live session, call
/// [`Self::finish`], then sync and atomically publish the staged file yourself
/// if required. Dropping this value does not validate the final session or
/// authorize publishing it.
#[must_use = "call finish before publishing staged output"]
pub struct SessionFileWriter<W> {
    output: W,
    limits: SessionLimits,
    remaining: usize,
    forest: Forest,
    unresolved_labels: HashSet<String>,
    failure: Option<Error>,
}

impl<W: Write> SessionFileWriter<W> {
    /// Validates the header and emits the first LF-terminated record immediately.
    /// An error can leave partial output at the staging destination.
    pub fn new(mut output: W, header: &SessionHeader, limits: SessionLimits) -> Result<Self> {
        header.validate_fields()?;
        let header_bytes = record(&mut output, header, limits, limits.max_file_bytes)?;
        Ok(Self {
            output,
            limits,
            remaining: limits.max_file_bytes - header_bytes,
            forest: Forest::default(),
            unresolved_labels: HashSet::new(),
            failure: None,
        })
    }

    /// Validates and writes an entry. Parents and branch-relative targets must
    /// already be present, except self-referencing compactions. Labels may
    /// target later entries; such references are checked at finish.
    ///
    /// An error poisons this writer, even if that entry emitted no bytes.
    pub fn write_entry(&mut self, entry: &SessionEntry) -> Result<()> {
        self.append_guarded(|writer| writer.write_entry_inner(entry))
    }

    /// Writes a native user message with ordered text and/or image blocks.
    /// File ranges are read in bounded chunks, then encoded as ordinary inline
    /// Base64; no raw image or encoded body is accumulated. No file is opened
    /// by this method. The caller must keep each opened range stable and, on
    /// platforms without positional reads, avoid concurrent cursor access.
    ///
    /// Only native user history uses this API. For other roles or user-specific
    /// extension fields, use [`Self::write_entry`] with existing native values.
    /// As with `write_entry`, an error poisons the writer.
    pub fn write_user_message(
        &mut self,
        id: &str,
        parent_id: Option<&str>,
        timestamp: &str,
        timestamp_ms: u64,
        blocks: &[SessionUserContentBlock<'_>],
    ) -> Result<()> {
        self.append_guarded(|writer| {
            let parent = writer.validate_identity(id, parent_id, timestamp)?;
            for block in blocks {
                block.validate()?;
            }
            writer.remaining -= record_line(
                &mut writer.output,
                writer.limits,
                writer.remaining,
                |line| {
                    file_images::write_user_entry(
                        line,
                        id,
                        parent_id,
                        timestamp,
                        timestamp_ms,
                        blocks,
                    )
                },
            )?;
            writer.remember(id, parent, true);
            Ok(())
        })
    }

    fn append_guarded(&mut self, append: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = append(self);
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }

    fn validate_identity(
        &self,
        id: &str,
        parent_id: Option<&str>,
        timestamp: &str,
    ) -> Result<Option<usize>> {
        if self.forest.nodes.len() >= self.limits.max_entries {
            return Err(Error::Capacity("session entries"));
        }
        if id.is_empty() || timestamp.is_empty() || self.forest.ids.contains_key(id) {
            return Err(Error::Protocol(
                "invalid or duplicate session entry ID".into(),
            ));
        }
        parent_id
            .map(|id| {
                self.forest
                    .ids
                    .get(id)
                    .copied()
                    .ok_or_else(|| Error::Protocol("session parent must precede child".into()))
            })
            .transpose()
    }

    fn remember(&mut self, id: &str, parent: Option<usize>, editable: bool) {
        self.unresolved_labels.remove(id);
        self.forest.insert(id.to_owned(), parent, editable);
    }

    fn write_entry_inner(&mut self, entry: &SessionEntry) -> Result<()> {
        let parent =
            self.validate_identity(&entry.id, entry.parent_id.as_deref(), &entry.timestamp)?;
        fields::entry(&entry.data)?;
        if let EntryData::Message { message } = &entry.data {
            validate_message(message)?;
        }
        match &entry.data {
            EntryData::Compaction {
                first_kept_entry_id,
                ..
            } if first_kept_entry_id != &entry.id
                && self.forest.on_branch(first_kept_entry_id, parent).is_none() =>
            {
                return Err(Error::Protocol(
                    "compaction firstKeptEntryId is not on branch".into(),
                ));
            }
            EntryData::ContextEdit { target_id, .. } => {
                let target = self.forest.on_branch(target_id, parent).ok_or_else(|| {
                    Error::Protocol("context edit target is not on branch".into())
                })?;
                if !target.editable {
                    return Err(Error::Protocol(
                        "context edit target is not editable".into(),
                    ));
                }
            }
            _ => {}
        }
        // The bounded direct serializer also checks actual wire nesting, even
        // for values nested inside typed records or header/entry extensions.
        self.remaining -= record(&mut self.output, entry, self.limits, self.remaining)?;
        self.remember(&entry.id, parent, editable(&entry.data));
        if let EntryData::Label { target_id, .. } = &entry.data
            && !self.forest.ids.contains_key(target_id)
        {
            self.unresolved_labels.insert(target_id.clone());
        }
        Ok(())
    }

    /// Checks deferred references and flushes the output before returning it.
    /// A failed writer never returns its output as a completed session.
    ///
    /// Flush is not file syncing or atomic publication. Only publish a staged
    /// file after this succeeds and after any host-required durability checks.
    pub fn finish(mut self) -> Result<W> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if !self.unresolved_labels.is_empty() {
            return Err(Error::Protocol("label target missing".into()));
        }
        self.output
            .flush()
            .map_err(|error| Error::Transport(error.to_string()))?;
        Ok(self.output)
    }
}

fn record<W: Write>(
    output: &mut W,
    value: &impl Serialize,
    limits: SessionLimits,
    remaining: usize,
) -> Result<usize> {
    record_line(output, limits, remaining, |line| line.value(value))
}

fn record_line<W: Write>(
    output: &mut W,
    limits: SessionLimits,
    remaining: usize,
    write: impl FnOnce(&mut codec::JsonlOutput<'_, W>) -> Result<()>,
) -> Result<usize> {
    let body_budget = remaining
        .checked_sub(1)
        .ok_or(Error::Capacity("session file bytes"))?;
    let mut line = codec::JsonlOutput::new(output, limits.max_record_bytes.min(body_budget));
    write(&mut line)
        .and_then(|()| line.finish())
        .map_err(|error| {
            if error == Error::Capacity("record bytes") && body_budget < limits.max_record_bytes {
                Error::Capacity("session file bytes")
            } else {
                error
            }
        })
}

#[derive(Default)]
struct Forest {
    ids: HashMap<String, usize>,
    nodes: Vec<Node>,
}

struct Node {
    parent: usize,
    jump: usize,
    depth: usize,
    editable: bool,
}

impl Forest {
    fn insert(&mut self, id: String, parent: Option<usize>, editable: bool) {
        let i = self.nodes.len();
        let node = if let Some(parent) = parent {
            let p = &self.nodes[parent];
            let j = &self.nodes[p.jump];
            let jj = &self.nodes[j.jump];
            // Combine consecutive equal-length blocks into a longer jump.
            // One jump per node keeps the metadata linear in entry count.
            let jump = if p.depth - j.depth == j.depth - jj.depth {
                j.jump
            } else {
                parent
            };
            Node {
                parent,
                jump,
                depth: p.depth + 1,
                editable,
            }
        } else {
            Node {
                parent: i,
                jump: i,
                depth: 0,
                editable,
            }
        };
        self.nodes.push(node);
        self.ids.insert(id, i);
    }

    fn on_branch(&self, target: &str, leaf: Option<usize>) -> Option<&Node> {
        let &target = self.ids.get(target)?;
        let depth = self.nodes[target].depth;
        let mut cursor = leaf?;
        while self.nodes[cursor].depth > depth {
            let node = &self.nodes[cursor];
            if self.nodes[node.jump].depth >= depth {
                cursor = node.jump;
            } else {
                cursor = node.parent;
            }
        }
        (cursor == target).then_some(&self.nodes[target])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_jump_index_agrees_with_parent_walks() {
        let mut forest = Forest::default();
        let size = 1200;
        let parents: Vec<_> = (0..size)
            .map(|i| match i {
                0 | 200 | 500 => None,
                i if i < 200 => Some(i - 1),
                i if i < 500 => Some(200 + (i - 201) / 2),
                i => Some(500 + (i - 501) / 3),
            })
            .collect();
        for (i, parent) in parents.iter().copied().enumerate() {
            forest.insert(i.to_string(), parent, true);
        }
        let mut ancestors = HashSet::new();
        let ids: Vec<_> = (0..size).map(|i| i.to_string()).collect();
        for leaf in 0..size {
            ancestors.clear();
            let mut cursor = Some(leaf);
            while let Some(i) = cursor {
                ancestors.insert(i);
                cursor = parents[i];
            }
            for (i, id) in ids.iter().enumerate() {
                assert_eq!(
                    forest.on_branch(id, Some(leaf)).is_some(),
                    ancestors.contains(&i)
                );
            }
        }
    }
}
