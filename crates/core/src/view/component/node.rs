//! Layout nodes borrowed from a component's children.
//!
//! A component's [`Component::layout`](super::Component::layout) returns a
//! [`Node`] describing where its own children go. Nodes borrow the children,
//! so the layout pass can solve them without owning or copying the component
//! tree.

use taffy::Style;

use super::AnyComponent;

/// A node in a component's layout tree.
pub struct Node<'a>(Kind<'a>);

pub(super) enum Kind<'a> {
    Children,
    Group(Vec<Node<'a>>),
    Component(&'a dyn AnyComponent),
    Hidden(&'a dyn AnyComponent),
    Wrap {
        component: &'a dyn AnyComponent,
        content: Box<Node<'a>>,
    },
    Stack {
        style: Box<Style>,
        children: Vec<Node<'a>>,
    },
    Spacer {
        grow: f32,
    },
}

impl<'a> Node<'a> {
    /// Every declared child of the component, in declaration order, as direct
    /// children of the component's own taffy node.
    pub fn children() -> Self {
        Self(Kind::Children)
    }

    /// A transparent group whose nodes become direct children of the enclosing
    /// taffy node, with no taffy node of their own.
    pub fn group(nodes: impl IntoIterator<Item = Node<'a>>) -> Self {
        Self(Kind::Group(nodes.into_iter().collect()))
    }

    pub(super) fn stack(style: Style, children: impl IntoIterator<Item = Node<'a>>) -> Self {
        Self(Kind::Stack {
            style: Box::new(style),
            children: children.into_iter().collect(),
        })
    }

    pub(super) fn wrap(component: &'a dyn AnyComponent, content: impl Into<Node<'a>>) -> Self {
        Self(Kind::Wrap {
            component,
            content: Box::new(content.into()),
        })
    }

    pub(super) fn kind(&self) -> &Kind<'a> {
        &self.0
    }
}

/// Lists `component` as a child of its owner.
pub fn node<'a>(component: &'a dyn AnyComponent) -> Node<'a> {
    Node(Kind::Component(component))
}

/// Lists `component` as a child of its owner without building a taffy node.
/// The component is kept with an empty rectangle until a later layout shows it.
pub fn hidden<'a>(component: &'a dyn AnyComponent) -> Node<'a> {
    Node(Kind::Hidden(component))
}

/// Empty space that takes `grow` shares of the free space of its parent's main
/// axis.
pub fn spacer<'a>(grow: f32) -> Node<'a> {
    Node(Kind::Spacer { grow })
}
