
# UI

New and touched UI is written as components. This page gives the vocabulary, how the pieces fit,
and two small examples. Signatures are in the
<a href="/api/cadmus_core/view/component/index.html">`view::component` rustdoc</a>.

## Terms

- **Legacy view**: anything still written against the old `View` trait, both screens and small
  widgets. The trait keeps the name `View` in code until the new top-level View type replaces the
  legacy trait. No new `impl View` is added, with the one exception described in
  [Migration](#migration).
- **View**: the top-level piece the user sees, such as the frontlight or the Reader. It is built
  from components and rebuilt from its state when external state changes. In code, a View is for
  now a component tree owned by a legacy view.
- **Component**: a reusable piece of a View, such as a button, label or slider. It owns its
  children as typed fields, declares their layout, keeps only interaction state, and reports
  outputs to its owner.
- **Output**: what a component reports to its owner, its `Component::Output`. A component that
  never reports uses `Infallible`.
- **Handler**: an async method on the owner named by `#[child(on = Self::handler)]`. It receives
  the whole owner, the child's output and the owner's context, and reports further with `ctx.emit`.
- **Layout node**: a `Node<'_>` returned by `layout()`. It borrows children with `node(&self.x)`
  or `hidden(&self.x)`, uses `spacer(grow)` for empty space, or comes from a `Stack` builder.
- **Stack**: a short-lived layout builder, `Stack::row([...])` or `Stack::column([...])`. It
  becomes a layout node with no rectangle, output or input of its own.
- **Frame**: a plain component that draws a border and, through `around(...)`, becomes the layout
  parent of sibling nodes. It reports no output.
- **Hidden child**: a child listed with `hidden(&self.x)`. It stays in the struct but gets an empty
  rectangle and is skipped by drawing, input, pointer capture and the laid-out hook until a later
  layout shows it.

## How it works

A View is a tree of components. Taffy lays the tree out, and only the layout pass writes each
component's rectangle into its `#[rect]` field, a `LaidOut`. `render` draws only the component's own
rectangle and never computes where something goes, so anything at a position is a child.

A component that changes its children asks for a new layout, as small as the change allows:

| Call                                 | Use it when                                               | What is laid out     |
| ------------------------------------ | --------------------------------------------------------- | -------------------- |
| `ctx.mark_contents_dirty()`          | Its children moved, its own size cannot change            | Its own subtree      |
| `ctx.mark_child_contents_dirty(&..)` | It changed one child, and that child's size cannot change | That child's subtree |
| `ctx.mark_layout_dirty()`            | Its own size can change, so its siblings may have to move | The whole tree       |

Prefer the first two, and always use them in a handler that runs for every finger motion. A slider
gets its size from its parent, so a drag lays out the 6 components of the slider and not the 42 of
the frontlight window: 0.55 ms instead of 1.74 ms per step on a Kobo Libra Colour. A `Counter` that
fits its label has to call `mark_layout_dirty`, because a longer number makes it wider. The emulator
and the tests compare each contents relayout with a full one and panic when they differ, so a wrong
choice shows up before it reaches a device.

A child reports an output with `ctx.emit`; only its owner's named handler receives it. A handler can
report further to its own owner with `ctx.emit`, any number of times. Outputs stay inside the
subsystem that owns them. Events are app-wide, such as gestures, device changes and requests to
open another screen; components never add event variants for private outputs. At the root, a legacy
view owning the adapter handles the outputs itself, or a mapper turns them into events.

Paint order is field declaration order and input is offered in reverse; `layout()` only places the
children and does not change either order. A component marked `#[component(interactive)]` repaints
without waiting. After 400 ms without input, the adapter flashes the touched regions twice, which
clears the ghosting. Use it only for a component that follows the finger, such as `Slider`. A
`Button` is not interactive: it repaints once when pressed and once when released, with no flash
afterwards. An owner that changes one child repaints only that child with
`ctx.request_child_paint(&self.child, mode)`.

`LegacyAdapter` is the bridge. It is a legacy view that owns the root component and its layout, and
it turns legacy calls into component calls. Its `dispatch` returns whether the event was handled and
the root's outputs.

## Building a component

A component owns its children as fields. `Counter` has a decrement `Button`, a `Label` and an
increment `Button`; `#[child(on = Self::on_decrement)]` names the method that receives that child's
output. The label has no `on` because `Label` never reports an output. Its style is a centred row
with a 16-pixel gap, and the default layout places the three fields in it.

A handler is an ordinary async method with this exact signature:

```rust,ignore
async fn on_increment(&mut self, _: Tapped, ctx: &mut Ctx<CountChanged>)
```

`&mut self` is the whole owner, the second argument is the child's `Output`, and `ctx` is the
owner's `Ctx<Self::Output>`. It returns nothing. The child's field type decides the arguments:

| Child field | Handler arguments                                              | What decides them                                                          |
| ----------- | -------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `T`         | `output: T::Output, ctx: &mut Ctx<Self::Output>`               | No index; `output` is the child's output and `ctx` is the owner's context. |
| `Option<T>` | `output: T::Output, ctx: &mut Ctx<Self::Output>`               | Same as `T`; the handler runs only when the child is present and reports.  |
| `Vec<T>`    | `index: usize, output: T::Output, ctx: &mut Ctx<Self::Output>` | `index` is the child's position in the field; the other two are as above.  |

A handler reports further with `ctx.emit(output)`, any number of times, and can also call
`ctx.request_paint`, `ctx.mark_contents_dirty` or `ctx.mark_layout_dirty`. It runs after the child's
borrow has ended, so it can change any field of the owner without `Rc` or `RefCell`. Give every
handler the `tracing::instrument` attribute shown in the example, so a trace shows which one ran.

The default `layout()` is `Node::children()`: every `#[child]` field in declaration order as a
direct child of the component. Override it only for nested stacks, a frame around siblings, a
different order, or hidden children. Then each child is named twice: once as a field and once as
`node(&self.x)` or `hidden(&self.x)` in `layout()`. The two can disagree. A declared child that is
missing or listed twice, a listed component that is not a direct child, and a frame declared after
its content are layout mistakes: they panic on the emulator and in tests, and are logged with
`tracing::error!` on the device, where a missing child is treated as hidden.

A `#[child]` without `on` must have `Output = Infallible`, as `Label`, `Icon` and `Frame` do.
`Infallible` is the standard library's enum without variants. No value of it can exist, so the
compiler knows that such a child never reports anything. A `Button` child without a handler does not
compile.

```rust
{{#include ../../../crates/core/tests/ui_examples.rs:31:137}}
```

The counter changes its count and label in place, marks the layout dirty because the label's width
changes, and emits `CountChanged`. It draws nothing itself, so it leaves the default `render` in
place. `#[component(output = CountChanged)]` with a `#[style]` field generates the `Component`
impl for a component that needs no custom `layout()`.

## Building a view

A View is a component tree owned by a legacy view until the new top-level View type replaces the
legacy trait, so a new screen still needs a thin `impl View`, see [Migration](#migration). This
sketch follows `FrontlightView` in `crates/core/src/view/frontlight/mod.rs`.
`Panel` is a component with typed fields: a `Frame`, a `TitleBar`, a `SliderWithButtons` and a
`Save` `Button`. The frame is declared first, because paint order is field order. Its `layout()`
overrides the default: a `Stack::column` of a spacer, `self.frame.around(...)` of the other three
children, and a second spacer. `PanelOutput` is the small set of outputs the view handles. The tree
is a pure function of `State`: `rebuild` replaces the `Panel` and lays it out again when external
state changes.

```rust
{{#include ../../../crates/core/tests/ui_examples.rs:141:394}}
```

`FrontlightView` owns `LegacyAdapter<Panel>` and applies each `PanelOutput` with `AppContext`:
`Close` sends an event, `Intensity` updates `self.state.intensity` and the device, and `Save` adds a
preset and rebuilds the `Panel` from `State`. `Panel::footprint()` returns the frame's laid-out
rectangle, so the window's footprint is the panel and not the display. `display_rect` returns the
whole display, the bounds the
tree is laid out in. The mapper is `|_| None` because this view handles every output itself. The
sketch keeps only the intensity in `State` and leaves out the warmth, menu, load and guess outputs,
the `RemovePreset` event and the tap outside the panel that closes the window. The real `handle_event`
in `frontlight/mod.rs` handles those.

Take every visible string from `fl!`, as the title and the button do here. When a size depends on a
string, measure the translated string and not the English one. See
[adding a UI string](translations/developers.md#adding-a-ui-string).

## Migration

Every new or touched view is written as a `Component`, and no new `impl View` is added. When a view
migrates, delete its `impl View` and its `#[expect(deprecated)] impl LegacyView` marker in the same
change.

There is one exception. Until the new top-level View type exists, a new screen may have a thin
`impl View` with an `#[expect(deprecated)] impl LegacyView` marker, when all it does is own a
`LegacyAdapter`, forward the legacy calls to it and handle its outputs. Layout and drawing stay in
components.

## Further reading

- <a href="/api/cadmus_core/view/component/trait.Component.html">`Component`</a>: outputs, events,
  refresh and the laid-out hook.
- <a href="/api/cadmus_core/view/component/index.html">`view::component`</a>: who writes a rectangle,
  and the stock components.
- <a href="/api/cadmus_core/view/component/struct.LegacyAdapter.html">`LegacyAdapter`</a>: the bridge
  and its flash sequence.
- [Event System](event-system.md): the app-wide events.
