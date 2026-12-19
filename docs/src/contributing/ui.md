<!-- i18n:skip-start -->

# UI

New and touched UI is written as components. This page gives the vocabulary, how the pieces fit,
and two small examples. Signatures are in the
<a href="/api/cadmus_core/view/component/index.html">`view::component` rustdoc</a>.

## Terms

- **Legacy view**: anything still written against the old `View` trait, both screens and small
  widgets. The trait keeps the name `View` in code until the new top-level View type replaces the
  legacy trait, and no new `impl View` is added.
- **View**: the top-level piece the user sees, such as the frontlight or the Reader. It is built
  from components and rebuilt from its state when external state changes. In code, a View is for
  now a component tree owned by a legacy view.
- **Component**: a reusable piece of a View, such as a button, label or slider. It declares its
  layout, keeps only interaction state, and talks to its parent through messages.
- **Element**: a type-erased child of a reusable container such as `Stack`. It wraps a component
  that emits the container's message type, or a component of another message type together with a
  map function.

## How it works

A View is a tree of components. Taffy lays the tree out, and only the layout pass writes each
component's rectangle into its `#[rect]` field, a `LaidOut`. `render` draws only the component's own
rectangle and never computes where something goes, so anything at a position is a child. A component
that changes size or position calls `ctx.mark_layout_dirty()`, and the tree is laid out again.

Messages go up to the parent. A child emits one with `ctx.emit`, and only its parent's `update`
receives it. The default `update` forwards it further up. Events are app-wide, such as gestures,
device changes and requests to open another screen, and components never add event variants for
private messages. The two meet at the root, where a legacy adapter maps a message to an event, or the
legacy view that owns the adapter handles it.

A component marked `#[component(interactive)]` repaints without waiting, and the adapter flashes the
touched regions once input has been quiet for 400 ms, which clears the ghosting.

`LegacyAdapter` is the bridge. It is a legacy view that owns the root component and its layout, and
it turns legacy calls into component calls.

## Building a component

A counter is a `Stack::row()` of a `Button`, a `Label` and a second `Button`. The buttons are leaves
that are generic over the parent's message, so they emit `Message` straight to the counter's
`update`. The update changes the count, rebuilds the row, and marks the layout dirty because the
label's width changes.

```rust
{{#include ../../../crates/core/tests/ui_examples.rs:counter}}
```

The counter draws nothing itself, so it leaves the default `render` in place. A component with a
background fills its own rectangle there and leaves the children to the framework. `handle_event`
and `render` have defaults, and when an impl would only declare the message and a style field,
`#[component(message = M)]` with a `#[style]` field generates the whole impl.

## Building a view

A View is a component tree owned by a legacy view until the new top-level View type replaces the
legacy trait. This sketch follows `FrontlightView` in `crates/core/src/view/frontlight/mod.rs`. The
tree is a pure function of `State`: `build` makes the whole tree from it, and `rebuild` replaces the
tree and lays it out again when the state changes.

```rust
{{#include ../../../crates/core/tests/ui_examples.rs:view}}
```

`display_rect` returns the whole display, the bounds the tree is laid out in. `panel_rect` returns the
laid-out rectangle of the panel, found by its place in the tree, so the window's footprint is the
panel and not the display. The mapper is `|_| None` because this view handles every message itself.
The sketch keeps only the intensity in `State` and takes the levels from the settings, and it leaves
out the warmth, menu, load and guess messages, the `RemovePreset` event and the tap outside the panel
that closes the window. The real `handle_event` in `frontlight/mod.rs` handles those.

## Migration

Every new or touched view is written as a `Component`, and no new `impl View` is added. When a view
migrates, delete its `impl View` and its `#[expect(deprecated)] impl LegacyView` marker in the same
change.

## Further reading

- <a href="/api/cadmus_core/view/component/trait.Component.html">`Component`</a>: messages, events,
  refresh and the laid-out hook.
- <a href="/api/cadmus_core/view/component/index.html">`view::component`</a>: who writes a rectangle,
  and the stock components such as `Stack`, `Frame`, `Button`, `Slider` and `Paged`.
- <a href="/api/cadmus_core/view/component/struct.LegacyAdapter.html">`LegacyAdapter`</a>: the bridge
  and its flash sequence.
- [Event System](event-system.md): the app-wide events.

<!-- i18n:skip-end -->
