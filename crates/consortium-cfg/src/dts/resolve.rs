// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! Resolves the effective nodes and properties of a preprocessed device tree.

use crate::dts::{Deletion, File, Node, Reference, TopLevelItem};

#[derive(Debug, Clone)]
pub struct ResolvedTree {
    root: Node,
}

impl ResolvedTree {
    pub fn new(file: &File) -> Self {
        let mut tree = Self { root: Node::root() };
        for item in &file.items {
            // Partial trees may refer to labels in another source.
            let _ = tree.apply(item);
        }
        tree
    }

    /// Complete board emission must never silently drop an unresolved overlay.
    pub(crate) fn complete(file: &File) -> Result<Self, &Reference> {
        let mut tree = Self { root: Node::root() };
        for item in &file.items {
            tree.apply(item)?;
        }
        Ok(tree)
    }

    pub(crate) fn apply<'a>(&mut self, item: &'a TopLevelItem) -> Result<(), &'a Reference> {
        let root = &mut self.root;
        match item {
            TopLevelItem::Root(node) if node.name == "/" => merge(root, node),
            TopLevelItem::Root(node) => merge_child(root, node),
            TopLevelItem::DeleteNode(reference) => remove_reference(root, reference),
            TopLevelItem::Overlay(overlay) => {
                let Some(path) = find_path(root, &overlay.target, "/") else {
                    return Err(&overlay.target);
                };
                for reference in overlay
                    .deletions
                    .iter()
                    .filter_map(|deletion| match deletion {
                        Deletion::Node(reference) => Some(reference),
                        _ => None,
                    })
                {
                    remove_reference(root, reference);
                }
                if let Some(node) = node_at_mut(root, &path) {
                    let mut patch = Node::root();
                    patch.labels.extend(overlay.label.iter().cloned());
                    patch.properties.clone_from(&overlay.properties);
                    patch.children.clone_from(&overlay.children);
                    patch.deletions.clone_from(&overlay.deletions);
                    merge(node, &patch);
                }
            }
            TopLevelItem::CppDirective(_) => {}
        }
        Ok(())
    }

    pub(crate) fn into_root(self) -> Node {
        self.root
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    pub fn path(&self, reference: &Reference) -> Option<String> {
        find_path(&self.root, reference, "/")
    }

    pub fn node(&self, reference: &Reference) -> Option<&Node> {
        let resolved;
        let path = match reference {
            Reference::Path(path) => path,
            Reference::Label(_) => {
                resolved = self.path(reference)?;
                &resolved
            }
        };
        let mut node = &self.root;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            node = node.children.iter().find(|node| full_name(node) == part)?;
        }
        Some(node)
    }
}

fn full_name(node: &Node) -> String {
    node.unit_address.as_ref().map_or_else(
        || node.name.clone(),
        |address| format!("{}@{address}", node.name),
    )
}

fn find_path(node: &Node, reference: &Reference, path: &str) -> Option<String> {
    let matches = match reference {
        Reference::Label(label) => node.labels.contains(label),
        Reference::Path(target) => target == path,
    };
    if matches {
        return Some(path.into());
    }
    node.children.iter().find_map(|child| {
        let child_path = format!("{}/{}", path.trim_end_matches('/'), full_name(child));
        find_path(child, reference, &child_path)
    })
}

fn node_at_mut<'a>(mut node: &'a mut Node, path: &str) -> Option<&'a mut Node> {
    for part in path.split('/').filter(|part| !part.is_empty()) {
        node = node
            .children
            .iter_mut()
            .find(|node| full_name(node) == part)?;
    }
    Some(node)
}

fn remove_reference(root: &mut Node, reference: &Reference) {
    if let Some(path) = find_path(root, reference, "/")
        && let Some((parent, child)) = path.rsplit_once('/')
        && !child.is_empty()
        && let Some(parent) = node_at_mut(root, parent)
    {
        parent.children.retain(|node| full_name(node) != child);
    }
}

fn merge(dst: &mut Node, src: &Node) {
    for label in &src.labels {
        if !dst.labels.contains(label) {
            dst.labels.push(label.clone());
        }
    }
    dst.omit_if_no_ref |= src.omit_if_no_ref;
    for deletion in &src.deletions {
        match deletion {
            Deletion::Property(name) => dst.properties.retain(|property| property.name != *name),
            Deletion::Child(name) => dst.children.retain(|node| full_name(node) != *name),
            Deletion::Node(reference) => remove_reference(dst, reference),
        }
    }
    for property in &src.properties {
        if let Some(previous) = dst
            .properties
            .iter_mut()
            .find(|previous| previous.name == property.name)
        {
            *previous = property.clone();
        } else {
            dst.properties.push(property.clone());
        }
    }
    for child in &src.children {
        merge_child(dst, child);
    }
}

fn merge_child(parent: &mut Node, child: &Node) {
    if let Some(previous) = parent
        .children
        .iter_mut()
        .find(|node| node.name == child.name && node.unit_address == child.unit_address)
    {
        merge(previous, child);
    } else {
        let mut resolved = Node::new(child.name.clone());
        resolved.unit_address.clone_from(&child.unit_address);
        merge(&mut resolved, child);
        parent.children.push(resolved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_overlay_target_is_only_allowed_in_partial_trees() {
        let file = crate::dts::parse_dts("&missing { enabled; }; / { present { }; };").unwrap();
        assert_eq!(
            ResolvedTree::complete(&file).unwrap_err(),
            &Reference::label("missing")
        );
        assert!(
            ResolvedTree::new(&file)
                .node(&Reference::path("/present"))
                .is_some()
        );
    }

    #[test]
    fn merges_board_edits_and_resolves_phandles() {
        let input = r#"/dts-v1/;
            / {
                bus: bus {
                    peripheral: device@100 { status = "okay"; };
                    dropped { };
                };
            };
            &bus { /delete-node/ dropped; };
            alias: &peripheral { status = "disabled"; };
            &{/bus/device@100} { /delete-property/ status; };
            / { consumer { link = <&alias>; }; };
        "#;
        let tree = ResolvedTree::new(&crate::dts::parse_dts(input).unwrap());
        let alias = Reference::label("alias");
        assert_eq!(tree.path(&alias).as_deref(), Some("/bus/device@100"));
        assert!(tree.node(&alias).unwrap().properties.is_empty());
        assert!(tree.node(&Reference::path("/bus/dropped")).is_none());
    }
}
