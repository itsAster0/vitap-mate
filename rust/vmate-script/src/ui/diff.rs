use std::collections::BTreeMap;

use mlua::{Error, Result};
use vmate_domain::ui_ir::{UiFrame, UiNode, UiOp, validate_frame};

#[derive(Default)]
struct Tree<'a> {
    nodes: BTreeMap<u32, &'a UiNode>,
    children: BTreeMap<u32, &'a [u32]>,
}

impl<'a> Tree<'a> {
    fn apply(&mut self, frame: &'a UiFrame) {
        for op in &frame.ops {
            match op {
                UiOp::Put { id, node } => {
                    self.nodes.insert(*id, node);
                }
                UiOp::Children { id, ids } => {
                    self.children.insert(*id, ids);
                }
                UiOp::Remove { id } => {
                    self.nodes.remove(id);
                    self.children.remove(id);
                }
            }
        }
    }

    fn children(&self, id: u32) -> &[u32] {
        self.children.get(&id).copied().unwrap_or_default()
    }
}

/// Compare validated full trees. A Put leaves existing edges intact, so
/// dropping the last child needs an explicit empty Children operation.
pub fn diff_frames(prev: &UiFrame, next: &UiFrame, mount_id: u64, rev: u32) -> UiFrame {
    let mut before = Tree::default();
    before.apply(prev);
    let mut after = Tree::default();
    after.apply(next);
    let mut ops = Vec::new();
    for (&id, &node) in &after.nodes {
        if before.nodes.get(&id).copied() != Some(node) {
            ops.push(UiOp::Put {
                id,
                node: node.clone(),
            });
        }
        if before.children(id) != after.children(id) {
            ops.push(UiOp::Children {
                id,
                ids: after.children(id).to_vec(),
            });
        }
    }
    for &id in before.nodes.keys() {
        if !after.nodes.contains_key(&id) {
            ops.push(UiOp::Remove { id });
        }
    }
    UiFrame {
        mount_id,
        rev,
        base_rev: prev.rev,
        root: next.root,
        page_statuses: next.page_statuses.clone(),
        ops,
    }
}

/// Reference patch consumer. A stale patch requires a full resync.
pub fn apply_frame(state: &UiFrame, patch: &UiFrame) -> Result<UiFrame> {
    validate_frame(patch).map_err(Error::external)?;
    if patch.base_rev == 0 {
        return Ok(patch.clone());
    }
    if state.base_rev != 0 || state.rev != patch.base_rev || state.mount_id != patch.mount_id {
        return Err(Error::runtime("stale UI patch"));
    }
    let mut tree = Tree::default();
    tree.apply(state);
    tree.apply(patch);
    let mut ops = Vec::new();
    for (id, node) in tree.nodes {
        ops.push(UiOp::Put {
            id,
            node: node.clone(),
        });
    }
    for (id, ids) in tree.children {
        if !ids.is_empty() {
            ops.push(UiOp::Children {
                id,
                ids: ids.to_vec(),
            });
        }
    }
    let frame = UiFrame {
        mount_id: patch.mount_id,
        root: patch.root,
        page_statuses: patch.page_statuses.clone(),
        rev: patch.rev,
        base_rev: 0,
        ops,
    };
    validate_frame(&frame).map_err(Error::external)?;
    Ok(frame)
}
